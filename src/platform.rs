//! Locate the application's UI data and choose its desktop/Sailfish preset.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use quick_ui_renderer::NativeOptions;

const DESKTOP_WIDTH: u32 = 480;
const DESKTOP_HEIGHT: u32 = 800;
const DESKTOP_SCALE: u32 = 1;
const SAILFISH_WIDTH: u32 = 720;
const SAILFISH_HEIGHT: u32 = 1280;
const SAILFISH_SCALE: u32 = 3;

fn has_ui(root: &Path) -> bool {
    root.join("ui/screens/main.qui").is_file() && root.join("template.toml").is_file()
}

/// Find the project data directory in development or installed layouts.
pub fn project_root() -> Result<PathBuf, String> {
    if let Ok(root) = env::var("QUICK_UI_ROOT") {
        let path = PathBuf::from(root);
        if has_ui(&path) {
            return Ok(path);
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(bin_dir) = exe.parent() {
            let candidate = bin_dir.join("../share").join(env!("CARGO_PKG_NAME"));
            if has_ui(&candidate) {
                return Ok(candidate.canonicalize().unwrap_or(candidate));
            }
        }
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if has_ui(&dev) {
        return Ok(dev.canonicalize().unwrap_or(dev));
    }
    if let Ok(cwd) = env::current_dir() {
        if has_ui(&cwd) {
            return Ok(cwd.canonicalize().unwrap_or(cwd));
        }
    }
    Err(format!(
        "cannot find ui/screens/main.qui and template.toml; set QUICK_UI_ROOT"
    ))
}

fn manifest_string(root: &Path, key: &str) -> Option<String> {
    let text = fs::read_to_string(root.join("template.toml")).ok()?;
    let mut in_app = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_app = line == "[app]";
            continue;
        }
        if !in_app || line.starts_with('#') {
            continue;
        }
        let (name, value) = line.split_once('=')?;
        if name.trim() == key {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

pub fn app_version(root: &Path) -> Result<String, String> {
    manifest_string(root, "version")
        .or_else(|| Some(env!("CARGO_PKG_VERSION").to_string()))
        .ok_or_else(|| "template.toml has no version".to_string())
}

pub fn native_options(root: &Path) -> Result<NativeOptions, String> {
    let title = manifest_string(root, "name").unwrap_or_else(|| env!("CARGO_PKG_NAME").to_string());
    let (width, height, scale) = if cfg!(target_arch = "aarch64") {
        (SAILFISH_WIDTH, SAILFISH_HEIGHT, SAILFISH_SCALE)
    } else {
        (DESKTOP_WIDTH, DESKTOP_HEIGHT, DESKTOP_SCALE)
    };
    Ok(NativeOptions {
        title,
        width,
        height,
        scale,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_manifest_fields() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(manifest_string(&root, "id").as_deref(), Some("quick-ui"));
        assert!(!app_version(&root).unwrap().is_empty());
    }
}
