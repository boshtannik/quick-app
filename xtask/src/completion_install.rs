//! Installs/removes generated shell completion scripts.
//!
//! Each shell gets a generated snapshot script under
//! `$XDG_DATA_HOME/quick-ui/completions/do.<shell>` and a marker-delimited
//! `source ...` block in its rc/config file (`~/.bashrc`, `~/.zshrc`, or
//! `~/.config/fish/config.fish`). All operations are idempotent.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::cli;

pub const START_MARKER: &str = "# >>> quick-ui do completion >>>";
pub const END_MARKER: &str = "# <<< quick-ui do completion <<<";

fn home_dir() -> Result<PathBuf, String> {
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set; cannot locate shell configuration".to_string())
}

fn xdg_dir(variable: &str, fallback: impl FnOnce(&Path) -> PathBuf) -> Result<PathBuf, String> {
    if let Some(value) = env::var_os(variable).filter(|value| !value.is_empty()) {
        Ok(PathBuf::from(value))
    } else {
        Ok(fallback(&home_dir()?))
    }
}

fn script_path(shell: &str) -> Result<PathBuf, String> {
    let data = xdg_dir("XDG_DATA_HOME", |home| home.join(".local/share"))?;
    Ok(data.join("quick-ui/completions").join(format!("do.{shell}")))
}

fn config_path(shell: &str) -> Result<PathBuf, String> {
    match shell {
        "bash" => Ok(home_dir()?.join(".bashrc")),
        "zsh" => {
            let dir = env::var_os("ZDOTDIR")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .unwrap_or(home_dir()?);
            Ok(dir.join(".zshrc"))
        }
        "fish" => {
            let config = xdg_dir("XDG_CONFIG_HOME", |home| home.join(".config"))?;
            Ok(config.join("fish/config.fish"))
        }
        other => Err(format!("unsupported shell {other:?}")),
    }
}

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn block_for(script: &Path) -> String {
    format!(
        "{START_MARKER}\nsource {}\n{END_MARKER}",
        shell_quote(&script.to_string_lossy())
    )
}

fn remove_block(content: &str) -> Option<String> {
    let start = content.find(START_MARKER)?;
    let after_start = start + START_MARKER.len();
    let rel_end = content[after_start..].find(END_MARKER)?;
    let end = after_start + rel_end + END_MARKER.len();
    let mut end_with_newline = end;
    if content[end_with_newline..].starts_with('\n') {
        end_with_newline += 1;
    }
    let mut out = String::with_capacity(content.len());
    out.push_str(&content[..start]);
    out.push_str(&content[end_with_newline..]);
    Some(out)
}

fn upsert_block(content: &str, block: &str) -> String {
    if let Some(start) = content.find(START_MARKER) {
        let after_start = start + START_MARKER.len();
        if let Some(rel_end) = content[after_start..].find(END_MARKER) {
            let end = after_start + rel_end + END_MARKER.len();
            let mut out = String::with_capacity(content.len());
            out.push_str(&content[..start]);
            out.push_str(block);
            out.push_str(&content[end..]);
            return out;
        }
    }
    let mut out = content.to_string();
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        if !out.ends_with("\n\n") {
            out.push('\n');
        }
    }
    out.push_str(block);
    out.push('\n');
    out
}

fn read_optional(path: &Path) -> Result<String, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("read {}: {error}", path.display())),
    }
}

fn write_ensuring_parent(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    fs::write(path, content).map_err(|error| format!("write {}: {error}", path.display()))
}

pub fn enable(shell: &str) -> Result<String, String> {
    if !cli::SHELLS.contains(&shell) {
        return Err(format!("unsupported shell {shell:?}"));
    }
    let content = crate::completion::render(shell)?;
    let script = script_path(shell)?;
    let rc = config_path(shell)?;
    let block = block_for(&script);
    let old_script = read_optional(&script)?;
    let old_rc = read_optional(&rc)?;
    let updated_rc = upsert_block(&old_rc, &block);
    let script_changed = old_script != content;
    let rc_changed = updated_rc != old_rc;
    if script_changed {
        write_ensuring_parent(&script, &content)?;
    }
    if rc_changed {
        write_ensuring_parent(&rc, &updated_rc)?;
    }
    if !script_changed && !rc_changed {
        Ok(format!(
            "{shell} completion already enabled: {}\nstart a new shell or run: source {}",
            script.display(),
            shell_quote(&rc.to_string_lossy())
        ))
    } else {
        Ok(format!(
            "{shell} completion enabled: {}\nstart a new shell or run: source {}",
            script.display(),
            shell_quote(&rc.to_string_lossy())
        ))
    }
}

pub fn disable(shell: &str) -> Result<String, String> {
    if !cli::SHELLS.contains(&shell) {
        return Err(format!("unsupported shell {shell:?}"));
    }
    let script = script_path(shell)?;
    let rc = config_path(shell)?;
    let old_rc = read_optional(&rc)?;
    let mut changed = false;
    if let Some(updated) = remove_block(&old_rc) {
        if updated != old_rc {
            write_ensuring_parent(&rc, &updated)?;
            changed = true;
        }
    }
    match fs::remove_file(&script) {
        Ok(()) => {
            changed = true;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("remove {}: {error}", script.display())),
    }
    if changed {
        Ok(format!(
            "{shell} completion removed ({} and {})",
            script.display(),
            rc.display()
        ))
    } else {
        Ok(format!(
            "{shell} completion is not enabled (nothing at {} or {})",
            script.display(),
            rc.display()
        ))
    }
}

pub fn status(shell: &str) -> Result<String, String> {
    if !cli::SHELLS.contains(&shell) {
        return Err(format!("unsupported shell {shell:?}"));
    }
    let script = script_path(shell)?;
    let rc = config_path(shell)?;
    let expected_script = crate::completion::render(shell)?;
    let old_script = read_optional(&script)?;
    let old_rc = read_optional(&rc)?;
    let script_ok = old_script == expected_script;
    let block_ok = old_rc.contains(&block_for(&script));
    if script_ok && block_ok {
        Ok(format!(
            "{shell} completion: enabled ({}, sourced from {})",
            script.display(),
            rc.display()
        ))
    } else if script.exists() || old_rc.contains(START_MARKER) {
        Ok(format!(
            "{shell} completion: outdated; run 'do completion {shell} enable'"
        ))
    } else {
        Ok(format!(
            "{shell} completion: disabled (run 'do completion {shell} enable')"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_upsert_is_idempotent_and_updates_in_place() {
        let block = block_for(Path::new("/data/quick-ui/completions/do.bash"));
        let first = upsert_block("alias ll='ls -l'\n", &block);
        assert!(first.starts_with("alias ll='ls -l'\n\n"));
        assert!(first.contains("source '/data/quick-ui/completions/do.bash'"));
        assert_eq!(upsert_block(&first, &block), first);

        let updated_block = block_for(Path::new("/new/completions/do.bash"));
        let updated = upsert_block(&first, &updated_block);
        assert!(updated.contains("/new/completions/do.bash"));
        assert!(!updated.contains("/data/quick-ui/completions/do.bash"));
        assert_eq!(updated.matches(START_MARKER).count(), 1);
        assert!(updated.starts_with("alias ll='ls -l'"));
    }

    #[test]
    fn remove_block_restores_surrounding_text() {
        let block = block_for(Path::new("/data/quick-ui/completions/do.zsh"));
        let original = "before\n\n";
        let with_block = upsert_block(original, &block);
        assert_eq!(remove_block(&with_block).as_deref(), Some(original));
        assert_eq!(remove_block("plain\n"), None);
    }

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("/a/b"), "'/a/b'");
        assert_eq!(shell_quote("/a'b"), "'/a'\\''b'");
    }
}
