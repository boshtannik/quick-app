//! Run an example mesh node: the HTML frontend plus peer-to-peer app-core sync.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use quick_app_core::Architecture;

const DEFAULT_LISTEN: &str = "127.0.0.1:8080";
const DEFAULT_NODE_ID: &str = "node";
const DEFAULT_SYNC_MS: u64 = 1000;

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
    id: String,
    listen: String,
    peers: Vec<String>,
    sync: Duration,
}

fn parse_args(args: &[String]) -> Result<Option<Config>, String> {
    let mut config = Config {
        id: DEFAULT_NODE_ID.to_string(),
        listen: DEFAULT_LISTEN.to_string(),
        peers: Vec::new(),
        sync: Duration::from_millis(DEFAULT_SYNC_MS),
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "help" | "--help" | "-h" => return Ok(None),
            "--id" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("--id expects a node id".to_string());
                };
                config.id = value.clone();
                index += 2;
            }
            "--listen" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("--listen expects HOST:PORT".to_string());
                };
                config.listen = value.clone();
                index += 2;
            }
            "--peer" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("--peer expects URL or HOST:PORT".to_string());
                };
                config.peers.push(value.clone());
                index += 2;
            }
            "--sync-ms" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("--sync-ms expects milliseconds".to_string());
                };
                config.sync = parse_sync(value)?;
                index += 2;
            }
            other => {
                if let Some(value) = other.strip_prefix("--id=") {
                    config.id = value.to_string();
                    index += 1;
                } else if let Some(value) = other.strip_prefix("--listen=") {
                    config.listen = value.to_string();
                    index += 1;
                } else if let Some(value) = other.strip_prefix("--peer=") {
                    config.peers.push(value.to_string());
                    index += 1;
                } else if let Some(value) = other.strip_prefix("--sync-ms=") {
                    config.sync = parse_sync(value)?;
                    index += 1;
                } else {
                    return Err(format!(
                        "unknown argument {other:?}; use 'quick-ui-mesh [--id ID] [--listen HOST:PORT] [--peer URL]... [--sync-ms MS]'"
                    ));
                }
            }
        }
    }
    if config.id.trim().is_empty() {
        return Err("node id must not be empty".to_string());
    }
    Ok(Some(config))
}

fn parse_sync(value: &str) -> Result<Duration, String> {
    let milliseconds: u64 = value
        .parse()
        .map_err(|_| format!("invalid sync interval {value:?}"))?;
    if milliseconds == 0 {
        return Err("--sync-ms must be greater than zero".to_string());
    }
    Ok(Duration::from_millis(milliseconds))
}

fn help() {
    println!(
        "usage: quick-ui-mesh [--id ID] [--listen HOST:PORT] [--peer URL]... [--sync-ms MS]\n\n\
 Run the Quick App example in {architecture} mode: an HTML frontend node that\n\
 synchronizes replicated app-core state with peer nodes.\n\n\
 --id ID             node id used to break conflicting writes (default {DEFAULT_NODE_ID})\n\
 --listen HOST:PORT  bind address for the HTML frontend (default {DEFAULT_LISTEN})\n\
 --peer URL          peer HTML bridge URL or HOST:PORT (repeatable)\n\
 --sync-ms MS        peer pull interval in milliseconds (default {DEFAULT_SYNC_MS})",
        architecture = Architecture::Mesh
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
    let program = quick_ui_compiler::compile_file_with_version(&main_ui, &app_version(&root))
        .map_err(|diagnostics| {
            let mut message = format!("{}: declaration errors:", main_ui.display());
            for diagnostic in diagnostics {
                message.push_str(&format!("\n  {diagnostic}"));
            }
            message
        })?;
    let session = quick_ui_bridge::Session::new_for_node(program, config.id.clone());
    println!(
        "mesh node {id}: http://{listen}{}",
        if config.peers.is_empty() {
            String::new()
        } else {
            format!("  peers: {}", config.peers.join(", "))
        },
        id = config.id,
        listen = config.listen
    );
    quick_ui_bridge::serve_mesh_on(session, &config.listen, config.peers, config.sync)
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
    fn parses_defaults_and_mesh_peers() {
        let defaults = parse_args(&[]).unwrap().unwrap();
        assert_eq!(defaults.id, DEFAULT_NODE_ID);
        assert_eq!(defaults.listen, DEFAULT_LISTEN);
        assert!(defaults.peers.is_empty());
        assert_eq!(defaults.sync, Duration::from_millis(DEFAULT_SYNC_MS));

        let custom = parse_args(&[
            "--id=node-a".into(),
            "--listen".into(),
            "0.0.0.0:9000".into(),
            "--peer".into(),
            "http://127.0.0.1:9001".into(),
            "--peer=127.0.0.1:9002".into(),
            "--sync-ms=250".into(),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(custom.id, "node-a");
        assert_eq!(custom.listen, "0.0.0.0:9000");
        assert_eq!(
            custom.peers,
            vec![
                "http://127.0.0.1:9001".to_string(),
                "127.0.0.1:9002".to_string()
            ]
        );
        assert_eq!(custom.sync, Duration::from_millis(250));
        assert_eq!(parse_args(&["--help".into()]).unwrap(), None);
        assert!(parse_args(&["--sync-ms".into(), "0".into()]).is_err());
        assert!(parse_args(&["--nope".into()]).is_err());
    }
}
