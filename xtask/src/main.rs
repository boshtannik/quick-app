use std::env;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use quick_app_core::Architecture;

mod cli;
mod completion;
mod completion_install;

const DEFAULT_LOGIN: &str = "defaultuser@172.28.172.1";
const ICON_SIZES: [&str; 4] = ["86x86", "108x108", "128x128", "172x172"];

struct Manifest {
    id: String,
    name: String,
    summary: String,
    version: String,
    license: String,
    architecture: Architecture,
    target: String,
    linker: String,
    sysroot: String,
    bin: String,
    desktop_backend: String,
    login: String,
    install_dir: String,
}

impl Manifest {
    fn load() -> Result<Self, String> {
        let path = project_root().join("template.toml");
        let text =
            fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let get = |section: &str, key: &str, default: &str| {
            field(&text, section, key).unwrap_or_else(|| default.to_string())
        };
        Ok(Self {
            id: get("app", "id", "quick-ui"),
            name: get("app", "name", "Qui example"),
            summary: get(
                "app",
                "summary",
                "Swipe-only monochrome declarative menu template for Sailfish OS",
            ),
            version: get("app", "version", "0.1.0"),
            license: get("app", "license", "MIT"),
            architecture: Architecture::parse(&get("app", "architecture", "monolith"))
                .ok_or_else(|| "invalid app.architecture; use monolith, client-server, or mesh".to_string())?,
            target: get("build", "target", "aarch64-unknown-linux-gnu"),
            linker: get("build", "linker", "aarch64-linux-gnu-gcc"),
            sysroot: get("build", "sysroot", "sysroot"),
            bin: get("build", "bin", "quick-ui"),
            desktop_backend: get("desktop", "backend", "sdl2"),
            login: get("device", "login", DEFAULT_LOGIN),
            install_dir: get("device", "install_dir", "/home/defaultuser/w/{{app.id}}"),
        })
    }
}

fn project_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask must live inside the template")
        .to_path_buf()
}

fn target_dir() -> PathBuf {
    env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| project_root().join("target"))
}

fn field(text: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line == format!("[{section}]");
            continue;
        }
        if !in_section || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                let mut v = v.trim();
                if v.starts_with('"') && v.ends_with('"') && v.len() >= 2 {
                    v = &v[1..v.len() - 1];
                }
                return Some(v.to_string());
            }
        }
    }
    None
}

fn option(args: &[String], names: &[&str]) -> Option<String> {
    for (i, arg) in args.iter().enumerate() {
        if names.contains(&arg.as_str()) {
            return args.get(i + 1).cloned();
        }
        for name in names {
            if let Some(value) = arg.strip_prefix(&format!("{name}=")) {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn option_spec(args: &[String], spec: &cli::OptionSpec) -> Option<String> {
    let names = spec.names();
    option(args, &names)
}

fn print_stdout(text: &str) -> Result<(), String> {
    match io::stdout().write_all(text.as_bytes()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(format!("write stdout: {error}")),
    }
}

fn prompt(label: &str, hidden: bool, default: Option<&str>) -> String {
    if hidden {
        let _ = Command::new("stty").arg("-echo").status();
    }
    print!("{label}");
    if let Some(d) = default {
        print!(" [{d}]");
    }
    print!(": ");
    let _ = io::stdout().flush();

    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
    if hidden {
        let _ = Command::new("stty").arg("echo").status();
        println!();
    }
    let value = line.trim();
    if value.is_empty() {
        default.unwrap_or("").to_string()
    } else {
        value.to_string()
    }
}

fn run(mut cmd: Command, display: &str, dry: bool) -> Result<(), String> {
    println!("$ {display}");
    if dry {
        return Ok(());
    }
    let status = cmd.status().map_err(|e| format!("{display}: {e}"))?;
    if !status.success() {
        return Err(format!("command failed: {display} ({status})"));
    }
    Ok(())
}

fn cargo(root: &Path, args: &[&str], m: Option<&Manifest>, dry: bool) -> Result<(), String> {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root);
    cmd.args(args);
    if let Some(m) = m {
        let sysroot = root.join(&m.sysroot).join("usr/lib64");
        if !dry && !sysroot.exists() {
            return Err(format!("missing sysroot lib dir: {}", sysroot.display()));
        }
        let old = env::var("RUSTFLAGS").unwrap_or_default();
        cmd.env("CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER", &m.linker);
        cmd.env(
            "RUSTFLAGS",
            format!("{} -L native={}", old, sysroot.display()).trim(),
        );
    }
    run(cmd, &format!("cargo {}", args.join(" ")), dry)
}

fn scp_command(login: &str, password: Option<&str>, local: &Path, remote_dir: &str) -> Command {
    let mut cmd = if let Some(pass) = password {
        let mut cmd = Command::new("sshpass");
        cmd.args(["-p", pass]);
        cmd.arg("scp");
        cmd
    } else {
        Command::new("scp")
    };
    cmd.args(["-o", "StrictHostKeyChecking=no", "-o", "ConnectTimeout=10"])
        .arg(local)
        .arg(format!("{login}:{remote_dir}"));
    cmd
}

fn credentials(args: &[String], m: &Manifest) -> Result<(String, Option<String>), String> {
    let login = option_spec(args, &cli::SSHLOGIN)
        .unwrap_or_else(|| prompt("SSH login", false, Some(&m.login)));
    if !login.contains('@') {
        return Err(format!("sshlogin must be user@host, got {login:?}"));
    }

    let password = if let Some(pass) = option_spec(args, &cli::SSHPASS) {
        eprintln!("warning: a password on the command line is visible to other local users");
        Some(pass)
    } else {
        let pass = prompt("SSH password (empty for key auth)", true, None);
        if pass.is_empty() {
            None
        } else {
            Some(pass)
        }
    };
    Ok((login, password))
}

fn rpm_deploy(args: &[String], m: &Manifest, rpm_path: &Path, dry: bool) -> Result<(), String> {
    let (login, password) = credentials(args, m)?;
    let pass = password.as_deref();
    let remote_tmp = "/tmp";
    let name = rpm_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("bad rpm filename")?;

    let scp = scp_command(&login, pass, rpm_path, &format!("{remote_tmp}/"));
    let shown = if pass.is_some() {
        format!(
            "sshpass -p **** scp {} {login}:{remote_tmp}/",
            rpm_path.display()
        )
    } else {
        format!("scp {} {login}:{remote_tmp}/", rpm_path.display())
    };
    run(scp, &shown, dry)?;

    // Install RPM on device (explicit system package install requested by user).
    // devel-su reads password from stdin on Sailfish.
    let install = if let Some(pass) = pass {
        let escaped = pass.replace('\'', "'\\''");
        format!(
            "set -e; RPM={remote_tmp}/{name}; printf '%s\\n' '{escaped}' | devel-su rpm -Uvh --replacepkgs \"$RPM\"; rm -f \"$RPM\"; echo INSTALLED; rpm -q {id}",
            name = name,
            id = m.id,
            escaped = escaped,
        )
    } else {
        format!(
            "set -e; RPM={remote_tmp}/{name}; devel-su rpm -Uvh --replacepkgs \"$RPM\"; rm -f \"$RPM\"; echo INSTALLED; rpm -q {id}",
            name = name,
            id = m.id,
        )
    };

    let mut cmd = if let Some(pass) = pass {
        let mut cmd = Command::new("sshpass");
        cmd.args(["-p", pass, "ssh"]);
        cmd
    } else {
        Command::new("ssh")
    };
    cmd.args([
        "-o",
        "StrictHostKeyChecking=no",
        "-o",
        "ConnectTimeout=10",
        &login,
        &install,
    ]);
    let shown = format!("ssh {login} 'devel-su rpm -Uvh --replacepkgs {remote_tmp}/{name}'");
    run(cmd, &shown, dry)?;
    if dry {
        println!("dry-run: would install {} on {}", name, login);
    } else {
        println!("installed: {} on {}", name, login);
    }
    Ok(())
}

fn documentation_help() -> Result<(), String> {
    print_stdout(&cli::render_documentation_help())
}

fn rpm_help() -> Result<(), String> {
    print_stdout(&cli::render_rpm_help())
}

fn completion_help() -> Result<(), String> {
    print_stdout(&cli::render_completion_help())
}

fn dispatch_completion(args: &[String]) -> Result<(), String> {
    let Some(first) = args.first() else {
        return completion_help();
    };
    if matches!(first.as_str(), "help" | "--help" | "-h") {
        return completion_help();
    }
    let shell = first.as_str();
    if !cli::SHELLS.contains(&shell) {
        return Err(format!(
            "unsupported shell {shell:?}; use {}",
            cli::SHELLS.join(", ")
        ));
    }
    if let Some(extra) = args.get(2) {
        return Err(format!(
            "unexpected argument {extra:?} for completion; use 'do completion help'"
        ));
    }
    match args.get(1).map(String::as_str) {
        None => print_stdout(&completion::render(shell)?),
        Some("enable") => {
            let message = completion_install::enable(shell)?;
            print_stdout(&format!("{message}\n"))
        }
        Some("disable") => {
            let message = completion_install::disable(shell)?;
            print_stdout(&format!("{message}\n"))
        }
        Some("status") => {
            let message = completion_install::status(shell)?;
            print_stdout(&format!("{message}\n"))
        }
        Some(other) => Err(format!(
            "unknown completion action {other:?}; use enable, disable, or status"
        )),
    }
}

fn documentation_show(args: &[String]) -> Result<(), String> {
    if let Some(extra) = args.first() {
        return Err(format!(
            "unexpected argument {extra:?} for 'documentation show'; try 'do documentation help'"
        ));
    }
    let docs = quick_ui_compiler::render_markdown_documentation();
    if !io::stdout().is_terminal() {
        return print_stdout(&docs);
    }
    let terminal_docs = quick_ui_compiler::render_terminal_documentation();
    let path = target_dir().join("qui-documentation.ansi");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    fs::write(&path, terminal_docs.as_bytes()).map_err(|e| format!("write {}: {e}", path.display()))?;
    match Command::new("less").arg("-R").arg(&path).status() {
        Ok(_) => Ok(()),
        Err(_) => print_stdout(&terminal_docs),
    }
}

fn documentation_file(args: &[String]) -> Result<(), String> {
    let mut target: Option<PathBuf> = None;
    for arg in args {
        if arg.starts_with('-') {
            return Err(format!(
                "unknown option {arg:?} for 'documentation file'; try 'do documentation help'"
            ));
        }
        if target.is_some() {
            return Err(format!(
                "unexpected argument {arg:?} for 'documentation file'; try 'do documentation help'"
            ));
        }
        target = Some(PathBuf::from(arg));
    }
    let path = target.unwrap_or_else(|| project_root().join(cli::DEFAULT_DOCUMENTATION_FILE));
    let docs = quick_ui_compiler::render_markdown_documentation();
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    fs::write(&path, docs).map_err(|e| format!("write {}: {e}", path.display()))?;
    println!("{}", path.display());
    Ok(())
}

fn dispatch_documentation(args: &[String]) -> Result<(), String> {
    let Some(sub) = args.first() else {
        return documentation_help();
    };
    let subrest = &args[1..];
    match sub.as_str() {
        "show" => documentation_show(subrest),
        "file" => documentation_file(subrest),
        "help" | "--help" | "-h" => documentation_help(),
        other => Err(format!(
            "unknown documentation subcommand {other:?}; use 'do documentation help'"
        )),
    }
}

fn default_desktop(m: &Manifest, bin: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment={}\nExec=/usr/bin/{bin}\nIcon={}\nX-Nemo-Single-Instance=no\n",
        m.name, m.summary, m.id
    )
}

fn rpm_build(args: &[String], m: &Manifest, dry: bool) -> Result<PathBuf, String> {
    let bin = option_spec(args, &cli::BIN).unwrap_or_else(|| m.bin.clone());
    cargo(
        &project_root(),
        &["build", "--release", "--target", &m.target, "--bin", &bin],
        Some(m),
        dry,
    )?;
    let local = target_dir().join(&m.target).join("release").join(&bin);
    if !dry && !local.exists() {
        return Err(format!("built binary not found: {}", local.display()));
    }

    let rpm_root = {
        let r = target_dir().join("rpm");
        if r.is_absolute() {
            r
        } else {
            project_root().join(r)
        }
    };
    let stage = rpm_root
        .join("BUILDROOT")
        .join(format!("{}-{}-1", m.id, m.version));
    let spec_dir = rpm_root.join("SPECS");
    let rpm_dir = rpm_root.join("RPMS/aarch64");
    let mut dirs = vec![
        stage.join("usr/bin"),
        stage.join("usr/share/applications"),
        stage.join("usr/share").join(&m.id),
        spec_dir.clone(),
        rpm_dir.clone(),
    ];
    for size in ICON_SIZES {
        dirs.push(stage.join("usr/share/icons/hicolor").join(size).join("apps"));
    }
    for dir in dirs {
        if !dry {
            fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        }
    }

    let desktop_src = project_root().join(format!("{}.desktop", m.id));
    let desktop = fs::read_to_string(&desktop_src)
        .unwrap_or_else(|_| default_desktop(m, &bin))
        .lines()
        .map(|line| {
            if line.starts_with("Exec=") {
                format!("Exec=/usr/bin/{bin}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let desktop_path = stage
        .join("usr/share/applications")
        .join(format!("{}.desktop", m.id));
    let spec_path = spec_dir.join(format!("{}.spec", m.id));

    let icon_root = project_root().join("assets/icons/hicolor");
    let mut icon_install = String::new();
    let mut icon_files = String::new();
    for size in ICON_SIZES {
        let relative = format!("usr/share/icons/hicolor/{size}/apps/{}.png", m.id);
        let source = icon_root.join(size).join("apps").join(format!("{}.png", m.id));
        if !source.exists() {
            return Err(format!("icon not found: {}", source.display()));
        }
        if !dry {
            fs::copy(&source, stage.join(&relative))
                .map_err(|e| format!("stage icon {}: {e}", source.display()))?;
        }
        icon_install.push_str(&format!(
            "install -D -m 0644 %{{_stage}}/{relative} %{{buildroot}}/{relative}\n"
        ));
        icon_files.push_str(&format!("/{relative}\n"));
    }

    let stage_abs = if stage.is_absolute() {
        stage.clone()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(&stage)
    };
    let spec = format!(
        "%global debug_package %{{nil}}\n%global __strip /bin/true\n%define _build_id_links none\n%define _stage {stage}\n\nName: {id}\nVersion: {version}\nRelease: 1\nSummary: {summary}\nLicense: {license}\nExclusiveArch: aarch64\n\n%description\n{summary}\n\n%prep\n\n%build\n\n%install\nmkdir -p %{{buildroot}}/usr/bin\nmkdir -p %{{buildroot}}/usr/share/applications\nmkdir -p %{{buildroot}}/usr/share/{id}\ninstall -m 0755 %{{_stage}}/usr/bin/{bin} %{{buildroot}}/usr/bin/{bin}\ninstall -m 0644 %{{_stage}}/usr/share/applications/{id}.desktop %{{buildroot}}/usr/share/applications/{id}.desktop\ncp -a %{{_stage}}/usr/share/{id}/. %{{buildroot}}/usr/share/{id}/\n{icon_install}\n%files\n/usr/bin/{bin}\n/usr/share/applications/{id}.desktop\n/usr/share/{id}\n{icon_files}",
        stage = stage_abs.display(),
        id = m.id,
        version = m.version,
        summary = m.summary,
        license = m.license,
        bin = bin,
        icon_install = icon_install,
        icon_files = icon_files,
    );

    if !dry {
        fs::copy(&local, stage.join("usr/bin").join(&bin))
            .map_err(|e| format!("stage binary: {e}"))?;
        let share = stage.join("usr/share").join(&m.id);
        copy_template_tree(&project_root().join("ui"), &share.join("ui"))?;
        fs::copy(project_root().join("template.toml"), share.join("template.toml"))
            .map_err(|e| format!("stage template.toml: {e}"))?;
        fs::write(&desktop_path, desktop).map_err(|e| format!("write desktop: {e}"))?;
        fs::write(&spec_path, spec).map_err(|e| format!("write spec: {e}"))?;
        let check = Command::new("rpmbuild")
            .arg("--version")
            .output()
            .map_err(|e| format!("rpmbuild is required: {e}"))?;
        if !check.status.success() {
            return Err(
                "rpmbuild is required (install rpm tooling; no Sailfish SDK needed)".into(),
            );
        }
    }

    let mut cmd = Command::new("rpmbuild");
    cmd.arg("--target")
        .arg("aarch64")
        .arg("--define")
        .arg(format!("_topdir {}", rpm_root.display()))
        .arg("-ba")
        .arg(&spec_path);
    run(
        cmd,
        &format!(
            "rpmbuild --target aarch64 --define '_topdir {}' -ba {}",
            rpm_root.display(),
            spec_path.display()
        ),
        dry,
    )?;
    let out = rpm_dir.join(format!("{}-{}-1.aarch64.rpm", m.id, m.version));
    println!("rpm output: {}", out.display());
    Ok(out)
}


fn toml_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn render_manifest(
    m: &Manifest,
    id: &str,
    name: &str,
    summary: &str,
    architecture: Architecture,
    bin: &str,
) -> String {
    format!(
        "# Single source of truth for `do` commands.\n\n\
[app]\n\
id = \"{id}\"\n\
name = \"{name}\"\n\
summary = \"{summary}\"\n\
version = \"{version}\"\n\
license = \"{license}\"\n\
architecture = \"{architecture}\"\n\n\
[build]\n\
target = \"{target}\"\n\
linker = \"{linker}\"\n\
sysroot = \"{sysroot}\"\n\
bin = \"{bin}\"\n\
desktop_backend = \"{desktop_backend}\"\n\n\
[device]\n\
login = \"{login}\"\n\
install_dir = \"{install_dir}\"\n\n\
[desktop]\n\
backend = \"{desktop_backend}\"\n",
        id = toml_escape(id),
        name = toml_escape(name),
        summary = toml_escape(summary),
        version = toml_escape(&m.version),
        license = toml_escape(&m.license),
        architecture = architecture,
        target = toml_escape(&m.target),
        linker = toml_escape(&m.linker),
        sysroot = toml_escape(&m.sysroot),
        bin = toml_escape(bin),
        desktop_backend = toml_escape(&m.desktop_backend),
        login = toml_escape(&m.login),
        install_dir = toml_escape(&m.install_dir),
    )
}

fn update_cargo_manifest(text: &str, package_name: &str, bin_name: &str) -> String {
    let mut section = String::new();
    let mut out = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed.to_string();
            out.push_str(line);
        } else if section == "[package]" && trimmed.starts_with("name =") {
            out.push_str(&format!("name = \"{package_name}\""));
        } else if section == "[[bin]]" && trimmed.starts_with("name =") {
            out.push_str(&format!("name = \"{bin_name}\""));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn validate_app_id(id: &str) -> Result<(), String> {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return Err("app id must not be empty".to_string());
    };
    if !first.is_ascii_alphabetic()
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(format!(
            "invalid app id {id:?}; use ASCII letters, digits, '-' or '_' and start with a letter"
        ));
    }
    Ok(())
}

fn copy_template_tree(src: &Path, dst: &Path) -> Result<(), String> {
    const SKIP: &[&str] = &[".git", "target", ".target-xtask", "Cargo.lock"];
    fs::create_dir_all(dst).map_err(|e| format!("create {}: {e}", dst.display()))?;
    let entries = fs::read_dir(src).map_err(|e| format!("read {}: {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read {}: {e}", src.display()))?;
        let name = entry.file_name();
        if SKIP.iter().any(|skip| *skip == name.to_string_lossy()) {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let file_type = entry
            .file_type()
            .map_err(|e| format!("stat {}: {e}", from.display()))?;
        if file_type.is_dir() {
            copy_template_tree(&from, &to)?;
        } else if file_type.is_symlink() {
            let target = fs::read_link(&from).map_err(|e| format!("read link {}: {e}", from.display()))?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, &to)
                .map_err(|e| format!("link {}: {e}", to.display()))?;
            #[cfg(not(unix))]
            return Err(format!("cannot copy symlink {} on this platform", from.display()));
        } else if file_type.is_file() {
            fs::copy(&from, &to)
                .map_err(|e| format!("copy {} to {}: {e}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

fn rename_template_icons(root: &Path, old_id: &str, new_id: &str) -> Result<(), String> {
    if old_id == new_id {
        return Ok(());
    }
    let icon_root = root.join("assets/icons");
    for name in [
        format!("{old_id}.svg"),
        format!("{old_id}.bmp"),
    ] {
        let from = icon_root.join(&name);
        if from.exists() {
            let to = icon_root.join(name.replacen(old_id, new_id, 1));
            fs::rename(&from, &to)
                .map_err(|e| format!("rename {}: {e}", from.display()))?;
        }
    }
    for size in ICON_SIZES {
        let dir = icon_root.join("hicolor").join(size).join("apps");
        let from = dir.join(format!("{old_id}.png"));
        if from.exists() {
            let to = dir.join(format!("{new_id}.png"));
            fs::rename(&from, &to)
                .map_err(|e| format!("rename {}: {e}", from.display()))?;
        }
    }
    let sdl = root.join("crates/quick-ui-renderer/src/sdl.rs");
    if let Ok(text) = fs::read_to_string(&sdl) {
        let old_marker = format!("assets/icons/{old_id}.bmp");
        if text.contains(&old_marker) {
            fs::write(&sdl, text.replace(&old_marker, &format!("assets/icons/{new_id}.bmp")))
                .map_err(|e| format!("update {}: {e}", sdl.display()))?;
        }
    }
    Ok(())
}

fn new_positional(args: &[String]) -> Result<String, String> {
    let value_options = [&cli::ID, &cli::NAME, &cli::SUMMARY, &cli::ARCH];
    let mut positionals = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        if arg == "--" {
            positionals.extend(args[index + 1..].iter().cloned());
            break;
        }
        if arg.starts_with('-') {
            let name = arg.split('=').next().unwrap_or(arg);
            if name == cli::DRY_RUN.long {
                index += 1;
                continue;
            }
            let known = value_options
                .iter()
                .any(|spec| spec.names().iter().any(|candidate| *candidate == name));
            if !known {
                return Err(format!("unknown option {name:?} for 'do new'"));
            }
            if !arg.contains('=') {
                if index + 1 >= args.len() {
                    return Err(format!("option {name:?} expects a value"));
                }
                index += 2;
            } else {
                index += 1;
            }
        } else {
            positionals.push(arg.to_string());
            index += 1;
        }
    }
    match positionals.len() {
        0 => Err("usage: do new <dir> [--arch monolith|client-server|mesh] [--id ID] [--name TITLE]".to_string()),
        1 => Ok(positionals.remove(0)),
        _ => Err(format!("unexpected extra argument {:?}", positionals[1])),
    }
}

fn new_project(args: &[String], m: &Manifest, dry: bool) -> Result<(), String> {
    let target_arg = new_positional(args)?;
    let target_path = PathBuf::from(&target_arg);
    let target = if target_path.is_absolute() {
        target_path
    } else {
        env::current_dir()
            .map_err(|e| format!("current directory: {e}"))?
            .join(target_path)
    };
    if target.exists() {
        return Err(format!("target already exists: {}", target.display()));
    }
    let id = match option_spec(args, &cli::ID) {
        Some(id) => id,
        None => target
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| "cannot derive app id from target path; pass --id ID".to_string())?
            .to_ascii_lowercase(),
    };
    validate_app_id(&id)?;
    let name = option_spec(args, &cli::NAME).unwrap_or_else(|| id.clone());
    let summary = option_spec(args, &cli::SUMMARY)
        .unwrap_or_else(|| format!("{name} — built with Quick App"));
    let architecture_name = option_spec(args, &cli::ARCH)
        .unwrap_or_else(|| m.architecture.to_string());
    let architecture = Architecture::parse(&architecture_name).ok_or_else(|| {
        format!("unknown architecture {architecture_name:?}; use monolith, client-server, or mesh")
    })?;
    let bin = id.clone();
    if dry {
        println!(
            "would create {} at {} (architecture: {}, bin: {})",
            id,
            target.display(),
            architecture,
            bin
        );
        return Ok(());
    }

    let source = project_root();
    copy_template_tree(&source, &target)?;
    let manifest = render_manifest(m, &id, &name, &summary, architecture, &bin);
    fs::write(target.join("template.toml"), manifest)
        .map_err(|e| format!("write template.toml: {e}"))?;
    let cargo_path = target.join("Cargo.toml");
    let cargo = fs::read_to_string(&cargo_path)
        .map_err(|e| format!("read {}: {e}", cargo_path.display()))?;
    fs::write(&cargo_path, update_cargo_manifest(&cargo, &id, &bin))
        .map_err(|e| format!("write {}: {e}", cargo_path.display()))?;
    rename_template_icons(&target, &m.id, &id)?;

    let old_desktop = target.join(format!("{}.desktop", m.id));
    let desktop = target.join(format!("{id}.desktop"));
    fs::write(
        &desktop,
        format!(
            "[Desktop Entry]\nType=Application\nName={name}\nComment={summary}\nExec=/usr/bin/{bin}\nIcon={id}\nX-Nemo-Single-Instance=no\n"
        ),
    )
    .map_err(|e| format!("write {}: {e}", desktop.display()))?;
    if old_desktop != desktop && old_desktop.exists() {
        let _ = fs::remove_file(old_desktop);
    }

    println!("Created Quick App project `{id}` at {}", target.display());
    println!("Architecture: {architecture} — {}", architecture.summary());
    println!("Next:");
    println!("  cd {}", target.display());
    println!("  ./do check");
    match architecture {
        Architecture::Monolith => println!("  ./do dev"),
        Architecture::ClientServer => println!("  ./do web      # or ./do tui"),
        Architecture::Mesh => {
            println!("  ./do mesh --id node-a --listen 127.0.0.1:8080 --peer http://127.0.0.1:8081")
        }
    }
    Ok(())
}

fn help() -> Result<(), String> {
    print_stdout(&cli::render_help())
}

fn main_run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((first, rest)) = args.split_first() else {
        return help();
    };
    if first == "help"
        || first == "--help"
        || first == "-h"
        || has(rest, "--help")
        || has(rest, "-h")
    {
        return help();
    }
    let cmd = first.as_str();
    let m = Manifest::load()?;
    let dry = has(rest, cli::DRY_RUN.long);
    match cmd {
        "mesh" => {
            let mut run_args = vec![
                "run".to_string(),
                "--package".to_string(),
                "quick-ui-mesh".to_string(),
                "--bin".to_string(),
                "quick-ui-mesh".to_string(),
                "--".to_string(),
            ];
            run_args.extend(rest.iter().cloned());
            let refs: Vec<&str> = run_args.iter().map(String::as_str).collect();
            cargo(&project_root(), &refs, None, dry)
        }
        "new" => new_project(rest, &m, dry),
        "check" => {
            cargo(
                &project_root(),
                &[
                    "test",
                    "-p",
                    "quick-app-core",
                    "-p",
                    "quick-ui-platform",
                    "-p",
                    "quick-ui-compiler",
                ],
                None,
                dry,
            )?;
            cargo(
                &project_root(),
                &[
                    "test",
                    "-p",
                    "quick-ui-bridge",
                    "-p",
                    "quick-ui-web",
                    "-p",
                    "quick-ui-tui",
                    "-p",
                    "quick-ui-renderer",
                    "-p",
                    "quick-ui-mesh",
                    "-p",
                    "xtask",
                ],
                None,
                dry,
            )?;
            cargo(
                &project_root(),
                &["check", "--workspace", "--all-targets"],
                None,
                dry,
            )
        }
        "web" => {
            let port = option_spec(rest, &cli::PORT).unwrap_or_else(|| "8080".to_string());
            let port = port.as_str();
            cargo(
                &project_root(),
                &[
                    "run", "--package", "quick-ui-web", "--bin", "quick-ui-web", "--",
                    "--port", port,
                ],
                None,
                dry,
            )
        }
        "tui" => {
            let listen =
                option_spec(rest, &cli::LISTEN).unwrap_or_else(|| "127.0.0.1:7001".to_string());
            let size =
                option_spec(rest, &cli::SIZE).unwrap_or_else(|| "80x24".to_string());
            let raw = has(rest, cli::RAW.long);
            let mut args = vec![
                "run",
                "--package",
                "quick-ui-tui",
                "--bin",
                "quick-ui-tui",
                "--",
                "--listen",
                listen.as_str(),
                "--size",
                size.as_str(),
            ];
            if raw {
                args.push("--raw");
            }
            cargo(&project_root(), &args, None, dry)
        }
        "documentation" => dispatch_documentation(rest),
        "completion" => dispatch_completion(rest),
        "dev" => {
            let backend = option_spec(rest, &cli::BACKEND).unwrap_or_else(|| m.desktop_backend.clone());
            let bin = option_spec(rest, &cli::BIN).unwrap_or_else(|| m.bin.clone());
            match backend.as_str() {
                "sdl2" | "sdl" | "native" => {
                    cargo(&project_root(), &["run", "--bin", &bin], None, dry)
                }
                other => Err(format!("backend {other:?} is not supported; use sdl2")),
            }
        }
        "rpm" => {
            let Some(sub) = rest.first() else {
                return rpm_help();
            };
            let subrest = &rest[1..];
            match sub.as_str() {
                "build" => {
                    rpm_build(subrest, &m, dry)?;
                    Ok(())
                }
                "deploy" => {
                    let rpm_path = rpm_build(subrest, &m, dry)?;
                    rpm_deploy(subrest, &m, &rpm_path, dry)
                }
                "help" | "--help" | "-h" => rpm_help(),
                other => Err(format!(
                    "unknown rpm subcommand {other:?}; use 'do rpm help'"
                )),
            }
        }
        other => Err(format!("unknown command {other:?}; try 'do help'")),
    }
}

fn main() -> ExitCode {
    match main_run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn updates_root_cargo_manifest_package_and_bin_names() {
        let text = "[package]\nname = \"quick-ui\"\nversion = \"0.5.0\"\n\n[[bin]]\nname = \"quick-ui\"\npath = \"src/main.rs\"\n";
        let updated = update_cargo_manifest(text, "harbour-demo", "harbour-demo");
        assert!(updated.contains("[package]\nname = \"harbour-demo\"\n"));
        assert!(updated.contains("[[bin]]\nname = \"harbour-demo\"\n"));
    }

    #[test]
    fn validates_app_ids_and_positional_target() {
        assert!(validate_app_id("harbour-demo").is_ok());
        assert!(validate_app_id("my_app2").is_ok());
        assert!(validate_app_id("").is_err());
        assert!(validate_app_id("-bad").is_err());
        assert!(validate_app_id("bad name").is_err());

        let args = vec![
            "out-dir".to_string(),
            "--arch".to_string(),
            "mesh".to_string(),
            "--name=My App".to_string(),
        ];
        assert_eq!(new_positional(&args).unwrap(), "out-dir");
        assert!(new_positional(&["--id".into(), "x".into()]).is_err());
    }

    #[test]
    fn scaffolds_selected_architecture_project() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "quick-app-new-test-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let m = Manifest::load().unwrap();
        let args = vec![
            base.to_string_lossy().to_string(),
            "--id".to_string(),
            "harbour-coretest".to_string(),
            "--name".to_string(),
            "Core Test".to_string(),
            "--arch".to_string(),
            "mesh".to_string(),
        ];
        new_project(&args, &m, false).unwrap();

        let manifest = fs::read_to_string(base.join("template.toml")).unwrap();
        assert!(manifest.contains("id = \"harbour-coretest\""));
        assert!(manifest.contains("architecture = \"mesh\""));
        let cargo = fs::read_to_string(base.join("Cargo.toml")).unwrap();
        assert!(cargo.contains("[package]\nname = \"harbour-coretest\""));
        assert!(cargo.contains("[[bin]]\nname = \"harbour-coretest\""));
        assert!(base.join("harbour-coretest.desktop").exists());
        assert!(base.join("assets/icons/harbour-coretest.svg").exists());
        assert!(base
            .join("assets/icons/hicolor/172x172/apps/harbour-coretest.png")
            .exists());
        assert!(!base.join("quick-ui.desktop").exists());
        let _ = fs::remove_dir_all(&base);
    }
}
