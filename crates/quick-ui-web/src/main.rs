//! Launch the example template through the HTML client bridge.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DEFAULT_PORT: u16 = 8080;

fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn app_version(root: &Path) -> String {
    fs::read_to_string(root.join("template.toml"))
        .ok()
        .and_then(|text| {
            let mut in_app = false;
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with('[') {
                    in_app = line == "[app]";
                    continue;
                }
                if !in_app {
                    continue;
                }
                if let Some((key, value)) = line.split_once('=') {
                    if key.trim() == "version" {
                        return Some(value.trim().trim_matches('"').to_string());
                    }
                }
            }
            None
        })
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

fn parse_args(args: &[String]) -> Result<Option<u16>, String> {
    let mut port = DEFAULT_PORT;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "--port" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("--port expects a port number".to_string());
                };
                port = value
                    .parse()
                    .map_err(|_| format!("invalid port {value:?}"))?;
                index += 2;
            }
            "help" | "--help" | "-h" => return Ok(None),
            other => {
                if let Some(value) = other.strip_prefix("--port=") {
                    port = value
                        .parse()
                        .map_err(|_| format!("invalid port {value:?}"))?;
                    index += 1;
                } else {
                    return Err(format!(
                        "unknown argument {other:?}; use 'quick-ui-web [--port PORT]'"
                    ));
                }
            }
        }
    }
    Ok(Some(port))
}

fn help() {
    println!(
        "usage: quick-ui-web [--port PORT]\n\n\
 Serve the Qui example template through the HTML client bridge.\n\
 Open the printed http://127.0.0.1:PORT URL in a browser.\n\n\
 --port PORT   HTTP port to bind on 127.0.0.1 (default 8080)"
    );
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(port) = parse_args(&args)? else {
        help();
        return Ok(());
    };
    let root = project_root();
    let main_ui = root.join("ui/screens/main.qui");
    let program = quick_ui_compiler::compile_file_with_version(&main_ui, &app_version(&root))
        .map_err(|diagnostics| {
            let mut message = format!("{}: declaration errors:", main_ui.display());
            for diagnostic in diagnostics {
                message.push_str(&format!("\n  {diagnostic}"));
            }
            message
        })?;
    let session = quick_ui_bridge::Session::new(program);
    quick_ui_bridge::serve(session, port)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_and_explicit_ports() {
        assert_eq!(parse_args(&[]).unwrap(), Some(DEFAULT_PORT));
        assert_eq!(
            parse_args(&["--port".into(), "9090".into()]).unwrap(),
            Some(9090)
        );
        assert_eq!(parse_args(&["--port=9000".into()]).unwrap(), Some(9000));
        assert_eq!(parse_args(&["--help".into()]).unwrap(), None);
        assert!(parse_args(&["nope".into()]).is_err());
    }
}
