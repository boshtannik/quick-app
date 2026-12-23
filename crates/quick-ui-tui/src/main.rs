//! Launch the example template through the server-rendered ANSI terminal bridge.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use quick_ui_bridge::{parse_size, TuiOptions};

const DEFAULT_LISTEN: &str = "127.0.0.1:7001";
const DEFAULT_SIZE: &str = "80x24";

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

#[derive(Debug, Clone, PartialEq, Eq)]
struct Config {
    listen: String,
    raw: bool,
    size: (usize, usize),
}

fn parse_args(args: &[String]) -> Result<Option<Config>, String> {
    let mut listen = DEFAULT_LISTEN.to_string();
    let mut raw = false;
    let mut size = parse_size(DEFAULT_SIZE)?;
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "help" | "--help" | "-h" => return Ok(None),
            "--raw" => {
                raw = true;
                index += 1;
            }
            "--listen" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("--listen expects HOST:PORT".to_string());
                };
                listen = value.clone();
                index += 2;
            }
            "--size" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("--size expects COLSxROWS".to_string());
                };
                size = parse_size(value)?;
                index += 2;
            }
            other => {
                if let Some(value) = other.strip_prefix("--listen=") {
                    listen = value.to_string();
                    index += 1;
                } else if let Some(value) = other.strip_prefix("--size=") {
                    size = parse_size(value)?;
                    index += 1;
                } else {
                    return Err(format!(
                        "unknown argument {other:?}; use 'quick-ui-tui [--listen HOST:PORT] [--raw] [--size COLSxROWS]'"
                    ));
                }
            }
        }
    }
    Ok(Some(Config { listen, raw, size }))
}

fn help() {
    println!(
        "usage: quick-ui-tui [--listen HOST:PORT] [--raw] [--size COLSxROWS]\n\n\
 Serve the Qui example template as server-rendered ANSI over TCP.\n\
 Telnet clients connect with: telnet 127.0.0.1 7001\n\
 Raw nc/socat clients: use --raw and put the terminal in raw mode.\n\n\
 --listen HOST:PORT   bind address (default {DEFAULT_LISTEN})\n\
 --raw                raw TCP bytes instead of telnet negotiation\n\
 --size COLSxROWS     initial terminal size (default {DEFAULT_SIZE})"
    );
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(config) = parse_args(&args)? else {
        help();
        return Ok(());
    };
    let root = project_root();
    let main_ui = root.join("ui/screens/main.qui");
    let program =
        quick_ui_compiler::compile_file_with_version(&main_ui, &app_version(&root)).map_err(
            |diagnostics| {
                let mut message = format!("{}: declaration errors:", main_ui.display());
                for diagnostic in diagnostics {
                    message.push_str(&format!("\n  {diagnostic}"));
                }
                message
            },
        )?;
    let options = TuiOptions {
        raw: config.raw,
        width: config.size.0,
        height: config.size.1,
    };
    quick_ui_bridge::serve_tui(program, &config.listen, options)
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
    fn parses_defaults_and_overrides() {
        let defaults = parse_args(&[]).unwrap().unwrap();
        assert_eq!(
            defaults,
            Config {
                listen: DEFAULT_LISTEN.to_string(),
                raw: false,
                size: (80, 24),
            }
        );
        let custom = parse_args(&[
            "--listen".into(),
            "0.0.0.0:9000".into(),
            "--raw".into(),
            "--size=100x30".into(),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(
            custom,
            Config {
                listen: "0.0.0.0:9000".to_string(),
                raw: true,
                size: (100, 30),
            }
        );
        assert_eq!(parse_args(&["--help".into()]).unwrap(), None);
        assert!(parse_args(&["--nope".into()]).is_err());
        assert!(parse_args(&["--size".into(), "1x1".into()]).is_err());
    }
}
