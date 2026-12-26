//! Experimental SDL2-native native frontend (no Slint).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use quick_ui_renderer::{run_native, NativeOptions};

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

fn main() -> ExitCode {
    let root = project_root();
    let main_ui = root.join("ui/screens/main.qui");
    let program = match quick_ui_compiler::compile_file_with_version(&main_ui, &app_version(&root)) {
        Ok(program) => program,
        Err(diagnostics) => {
            let mut message = format!("{}: declaration errors:", main_ui.display());
            for diagnostic in diagnostics {
                message.push_str(&format!("\n  {diagnostic}"));
            }
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    let title = fs::read_to_string(root.join("template.toml"))
        .ok()
        .and_then(|text| {
            let mut in_app = false;
            let mut name = None;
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
                    if key.trim() == "name" {
                        name = Some(value.trim().trim_matches('"').to_string());
                    }
                }
            }
            name
        })
        .unwrap_or_else(|| "Quick App".to_string());
    let (width, height) = if cfg!(target_arch = "aarch64") {
        (720, 1280)
    } else {
        (480, 800)
    };
    let options = NativeOptions {
        title,
        width,
        height,
        max_fps: Some(30),
    };
    match run_native(program, options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
