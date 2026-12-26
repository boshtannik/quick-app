//! Single declarative definition of the `do` command-line interface.
//!
//! Help text and shell completion scripts (bash/zsh/fish) are generated from
//! this tree, so adding or changing commands/options/subcommands does not
//! require editing separate completion files.

pub const SHELLS: &[&str] = &["bash", "zsh", "fish"];
pub const DEFAULT_DOCUMENTATION_FILE: &str = "target/qui-documentation.md";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueSpec {
    Choices(&'static [&'static str]),
    File,
    Text,
}

#[derive(Clone, Copy, Debug)]
pub struct OptionSpec {
    pub long: &'static str,
    pub short: Option<&'static str>,
    pub aliases: &'static [&'static str],
    pub value: Option<ValueSpec>,
    pub value_name: &'static str,
    pub help: &'static str,
}

impl OptionSpec {
    /// All accepted spellings: short first when present, then long, then aliases.
    pub fn names(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if let Some(short) = self.short {
            names.push(short);
        }
        names.push(self.long);
        names.extend_from_slice(self.aliases);
        names
    }

    pub fn label(&self) -> String {
        let mut names = Vec::new();
        if let Some(short) = self.short {
            names.push(short.to_string());
        }
        names.push(self.long.to_string());
        let mut label = names.join(", ");
        if !self.value_name.is_empty() {
            label.push(' ');
            label.push_str(self.value_name);
        }
        label
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ArgumentSpec {
    pub name: &'static str,
    pub value: ValueSpec,
    pub help: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct CommandSpec {
    pub name: &'static str,
    pub usage: &'static str,
    pub help: &'static str,
    pub options: &'static [OptionSpec],
    pub arguments: &'static [ArgumentSpec],
    pub subcommands: &'static [CommandSpec],
    pub notes: &'static str,
    pub help_hidden: bool,
}

#[derive(Clone, Copy)]
pub struct HelpOptionGroup {
    pub label: &'static str,
    pub options: &'static [OptionSpec],
}

pub const DRY_RUN: OptionSpec = OptionSpec {
    long: "--dry-run",
    short: None,
    aliases: &[],
    value: None,
    value_name: "",
    help: "print commands without running them",
};

pub const BACKEND: OptionSpec = OptionSpec {
    long: "--backend",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Choices(&["sdl2", "sdl", "native"])),
    value_name: "NAME",
    help: "desktop backend (sdl2 default)",
};

pub const BIN: OptionSpec = OptionSpec {
    long: "--bin",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "NAME",
    help: "override binary name (default quick-ui)",
};

pub const PORT: OptionSpec = OptionSpec {
    long: "--port",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "PORT",
    help: "HTTP port for the HTML client bridge (default 8080)",
};

pub const LISTEN: OptionSpec = OptionSpec {
    long: "--listen",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "ADDR",
    help: "TCP address for the ANSI terminal bridge (default 127.0.0.1:7001)",
};

pub const MESH_LISTEN: OptionSpec = OptionSpec {
    long: "--listen",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "ADDR",
    help: "TCP address for the mesh node HTML bridge (default 127.0.0.1:8080)",
};

pub const RAW: OptionSpec = OptionSpec {
    long: "--raw",
    short: None,
    aliases: &[],
    value: None,
    value_name: "",
    help: "use raw TCP bytes instead of telnet negotiation (for nc/socat)",
};

pub const SIZE: OptionSpec = OptionSpec {
    long: "--size",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "COLSxROWS",
    help: "initial terminal size for the ANSI bridge (default 80x24)",
};
pub const ARCH: OptionSpec = OptionSpec {
    long: "--arch",
    short: None,
    aliases: &["--architecture"],
    value: Some(ValueSpec::Choices(&["monolith", "client-server", "mesh"])),
    value_name: "NAME",
    help: "template architecture: monolith, client-server, or mesh (default monolith)",
};

pub const ID: OptionSpec = OptionSpec {
    long: "--id",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "ID",
    help: "app id for `new` or node id for `mesh`",
};

pub const NAME: OptionSpec = OptionSpec {
    long: "--name",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "TITLE",
    help: "display name for the new project",
};

pub const SUMMARY: OptionSpec = OptionSpec {
    long: "--summary",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "TEXT",
    help: "summary for the new project",
};

pub const PEER: OptionSpec = OptionSpec {
    long: "--peer",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "URL",
    help: "mesh peer URL or HOST:PORT (repeatable)",
};

pub const SYNC_MS: OptionSpec = OptionSpec {
    long: "--sync-ms",
    short: None,
    aliases: &[],
    value: Some(ValueSpec::Text),
    value_name: "MS",
    help: "mesh peer pull interval in milliseconds (default 1000)",
};

pub const SSHLOGIN: OptionSpec = OptionSpec {
    long: "--sshlogin",
    short: None,
    aliases: &["--ssh-login"],
    value: Some(ValueSpec::Text),
    value_name: "user@host",
    help: "skip interactive login prompt",
};

pub const SSHPASS: OptionSpec = OptionSpec {
    long: "--sshpass",
    short: None,
    aliases: &["--ssh-password", "--shhpass"],
    value: Some(ValueSpec::Text),
    value_name: "PASS",
    help: "skip interactive password prompt (aliases: --ssh-password, --shhpass)",
};

const ROOT_HELP_GROUPS: &[HelpOptionGroup] = &[
    HelpOptionGroup {
        label: "dev options",
        options: &[BACKEND],
    },
    HelpOptionGroup {
        label: "web options",
        options: &[PORT],
    },
    HelpOptionGroup {
        label: "tui options",
        options: &[LISTEN, RAW, SIZE],
    },
    HelpOptionGroup {
        label: "mesh options",
        options: &[ID, MESH_LISTEN, PEER, SYNC_MS],
    },
    HelpOptionGroup {
        label: "new options",
        options: &[ID, NAME, SUMMARY, ARCH],
    },
    HelpOptionGroup {
        label: "rpm deploy options",
        options: &[SSHLOGIN, SSHPASS, BIN],
    },
    HelpOptionGroup {
        label: "check/dev/rpm options",
        options: &[DRY_RUN],
    },
];

const RPM_HELP_GROUPS: &[HelpOptionGroup] = &[
    HelpOptionGroup {
        label: "rpm deploy options",
        options: &[SSHLOGIN, SSHPASS, BIN],
    },
    HelpOptionGroup {
        label: "rpm build/deploy options",
        options: &[DRY_RUN],
    },
];

const SHELL_ARGUMENT: ArgumentSpec = ArgumentSpec {
    name: "shell",
    value: ValueSpec::Choices(SHELLS),
    help: "which shell to print (bash, zsh, or fish)",
};

const FILE_ARGUMENT: ArgumentSpec = ArgumentSpec {
    name: "file",
    value: ValueSpec::File,
    help: "Markdown output path (default target/qui-documentation.md)",
};

const TARGET_ARGUMENT: ArgumentSpec = ArgumentSpec {
    name: "dir",
    value: ValueSpec::Text,
    help: "directory for the new project",
};

const COMPLETION_ACTION_ARGUMENT: ArgumentSpec = ArgumentSpec {
    name: "action",
    value: ValueSpec::Choices(&["enable", "disable", "status"]),
    help: "enable/disable/status checks shell config; omit to print the script",
};

const MESH: CommandSpec = CommandSpec {
    name: "mesh",
    usage: " [--id ID] [--listen ADDR] [--peer URL] [--sync-ms MS]",
    help: "run a mesh node with HTML frontend and peer state sync",
    options: &[ID, MESH_LISTEN, PEER, SYNC_MS],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const NEW: CommandSpec = CommandSpec {
    name: "new",
    usage: " <dir>",
    help: "create a new Quick App project from this template",
    options: &[ID, NAME, SUMMARY, ARCH, DRY_RUN],
    arguments: &[TARGET_ARGUMENT],
    subcommands: &[],
    notes: "Architecture profiles: monolith, client-server, mesh.",
    help_hidden: false,
};

const CHECK: CommandSpec = CommandSpec {
    name: "check",
    usage: "",
    help: "backend/compiler tests and workspace static checks",
    options: &[DRY_RUN],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const DEV: CommandSpec = CommandSpec {
    name: "dev",
    usage: " [--backend NAME]",
    help: "build + run the app on PC (sdl2 default)",
    options: &[BACKEND, BIN, DRY_RUN],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const WEB: CommandSpec = CommandSpec {
    name: "web",
    usage: " [--port PORT]",
    help: "serve the example template through the HTML client bridge",
    options: &[PORT],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const TUI: CommandSpec = CommandSpec {
    name: "tui",
    usage: " [--listen ADDR]",
    help: "serve the example template as server-rendered ANSI (telnet/raw TCP)",
    options: &[LISTEN, RAW, SIZE],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const SDL2: CommandSpec = CommandSpec {
    name: "sdl2",
    usage: "",
    help: "run experimental SDL2-native renderer (no Slint)",
    options: &[DRY_RUN],
    arguments: &[],
    subcommands: &[],
    notes: "Scaffold for the Slint-free SDL2 renderer; still uses the shared UiState/Session model.",
    help_hidden: false,
};

const DOCUMENTATION_SHOW: CommandSpec = CommandSpec {
    name: "show",
    usage: "",
    help: "show the .qui component reference (ANSI pager on a terminal; Markdown when piped)",
    options: &[],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const DOCUMENTATION_FILE: CommandSpec = CommandSpec {
    name: "file",
    usage: " [FILE]",
    help: "write the Markdown .qui component reference to FILE (default target/qui-documentation.md)",
    options: &[],
    arguments: &[FILE_ARGUMENT],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const DOCUMENTATION_HELP: CommandSpec = CommandSpec {
    name: "help",
    usage: "",
    help: "show documentation help",
    options: &[],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: true,
};

const DOCUMENTATION: CommandSpec = CommandSpec {
    name: "documentation",
    usage: "",
    help: ".qui component reference",
    options: &[],
    arguments: &[],
    subcommands: &[
        DOCUMENTATION_SHOW,
        DOCUMENTATION_FILE,
        DOCUMENTATION_HELP,
    ],
    notes: "`show` pages ANSI-formatted docs with less -R on a terminal; pipes/non-terminals get Markdown.\n`file` writes Markdown (default target/qui-documentation.md) and prints the path.",
    help_hidden: false,
};

const RPM_BUILD: CommandSpec = CommandSpec {
    name: "build",
    usage: " [--bin NAME]",
    help: "build aarch64 RPM (no official SDK)",
    options: &[BIN, DRY_RUN],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const RPM_DEPLOY: CommandSpec = CommandSpec {
    name: "deploy",
    usage: " [opts]",
    help: "build RPM, copy to phone, install via devel-su/rpm",
    options: &[SSHLOGIN, SSHPASS, BIN, DRY_RUN],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const RPM_HELP: CommandSpec = CommandSpec {
    name: "help",
    usage: "",
    help: "show rpm help",
    options: &[],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: true,
};

const RPM: CommandSpec = CommandSpec {
    name: "rpm",
    usage: "",
    help: "build or deploy an aarch64 RPM",
    options: &[],
    arguments: &[],
    subcommands: &[RPM_BUILD, RPM_DEPLOY, RPM_HELP],
    notes: "Without --sshlogin/--sshpass, deploy prompts for both. Empty password means SSH key auth.",
    help_hidden: false,
};

const COMPLETION: CommandSpec = CommandSpec {
    name: "completion",
    usage: " [bash|zsh|fish] [action]",
    help: "print or enable shell completion for bash, zsh, or fish",
    options: &[],
    arguments: &[SHELL_ARGUMENT, COMPLETION_ACTION_ARGUMENT],
    subcommands: &[],
    notes: "",
    help_hidden: false,
};

const HELP: CommandSpec = CommandSpec {
    name: "help",
    usage: "",
    help: "show help",
    options: &[],
    arguments: &[],
    subcommands: &[],
    notes: "",
    help_hidden: true,
};

pub const ROOT: CommandSpec = CommandSpec {
    name: "do",
    usage: "",
    help: "Quick UI project tool",
    options: &[],
    arguments: &[],
    subcommands: &[CHECK, DEV, SDL2, WEB, TUI, MESH, NEW, DOCUMENTATION, RPM, COMPLETION, HELP],
    notes: "Architecture profiles: monolith (native app), client-server (web/TUI server), mesh (peer-synced nodes).\nWithout --sshlogin/--sshpass, deploy prompts for both. Empty password means SSH key auth.\nThe RPM is installed with devel-su on the phone (system package install).",
    help_hidden: false,
};

#[derive(Debug)]
pub struct Context {
    /// Space-separated path from the root, e.g. `documentation show`; empty for root.
    pub path: String,
    pub command: &'static CommandSpec,
}

impl Context {
    pub fn depth(&self) -> usize {
        if self.path.is_empty() {
            0
        } else {
            self.path.split(' ').count()
        }
    }

    pub fn parent_path(&self) -> &str {
        match self.path.rsplit_once(' ') {
            Some((parent, _)) => parent,
            None => "",
        }
    }

    pub fn name(&self) -> &str {
        match self.path.rsplit_once(' ') {
            Some((_, name)) => name,
            None => &self.path,
        }
    }
}

fn collect_contexts(command: &'static CommandSpec, path: &str, out: &mut Vec<Context>) {
    out.push(Context {
        path: path.to_string(),
        command,
    });
    for sub in command.subcommands {
        let next = if path.is_empty() {
            sub.name.to_string()
        } else {
            format!("{path} {}", sub.name)
        };
        collect_contexts(sub, &next, out);
    }
}

pub fn contexts() -> Vec<Context> {
    let mut out = Vec::new();
    collect_contexts(&ROOT, "", &mut out);
    out
}

fn collect_help_commands(
    command: &'static CommandSpec,
    prefix: &str,
    out: &mut Vec<(String, &'static str)>,
) {
    for sub in command.subcommands {
        if sub.help_hidden {
            continue;
        }
        if sub.subcommands.is_empty() {
            let label = if prefix.is_empty() {
                format!("{}{}", sub.name, sub.usage)
            } else {
                format!("{prefix} {}{}", sub.name, sub.usage)
            };
            out.push((label, sub.help));
        } else {
            let next_prefix = if prefix.is_empty() {
                sub.name.to_string()
            } else {
                format!("{prefix} {}", sub.name)
            };
            collect_help_commands(sub, &next_prefix, out);
        }
    }
}

fn render_help_option_groups(out: &mut String, groups: &[HelpOptionGroup]) {
    let max_label = groups
        .iter()
        .flat_map(|group| group.options.iter().map(|option| option.label().len()))
        .max()
        .unwrap_or(0)
        .max(24);
    for group in groups {
        out.push_str(&format!("{}:\n", group.label));
        for option in group.options {
            let label = option.label();
            let padding = max_label.saturating_sub(label.len()) + 2;
            out.push_str(&format!(
                "  {label}{:padding$}{}\n",
                "",
                option.help,
                padding = padding
            ));
        }
        out.push('\n');
    }
}

pub fn render_help() -> String {
    render_help_for(&ROOT, "do", ROOT_HELP_GROUPS)
}

pub fn render_documentation_help() -> String {
    render_help_for(&DOCUMENTATION, "do documentation", &[])
}

pub fn render_rpm_help() -> String {
    render_help_for(&RPM, "do rpm", RPM_HELP_GROUPS)
}

pub fn render_completion_help() -> String {
    let mut out = String::new();
    out.push_str("usage: do completion <shell> [action]\n\nshells:\n");
    for shell in SHELLS {
        out.push_str(&format!("  {shell:<27}{}\n", shell_description(shell)));
    }
    out.push_str("\nactions:\n");
    out.push_str("  (none)                      print the completion script to stdout\n");
    out.push_str("  enable                      write completion script and source it from shell rc/config\n");
    out.push_str("  disable                     remove installed completion and source line\n");
    out.push_str("  status                      report whether completion is installed/current\n");
    out.push_str("\nQuick manual activation:\n");
    out.push_str("  Bash:  eval \"$(./do completion bash)\"    (NOT \"| source\" — that is fish syntax)\n");
    out.push_str("  Zsh:   eval \"$(./do completion zsh)\"\n");
    out.push_str("  Fish:  ./do completion fish | source\n");
    out
}

fn shell_description(shell: &str) -> &'static str {
    match shell {
        "bash" => "print bash completion script",
        "zsh" => "print zsh completion script",
        "fish" => "print fish completion script",
        _ => "print completion script",
    }
}

fn render_help_for(
    command: &'static CommandSpec,
    usage_path: &str,
    groups: &[HelpOptionGroup],
) -> String {
    let mut out = String::new();
    out.push_str(&format!("usage: {usage_path} <command> [options]\n\n"));
    out.push_str("commands:\n");
    let mut entries = Vec::new();
    collect_help_commands(command, "", &mut entries);
    let max_width = entries
        .iter()
        .map(|(label, _)| label.len())
        .max()
        .unwrap_or(0)
        .max(28);
    for (label, help) in entries {
        let padding = max_width.saturating_sub(label.len()) + 2;
        out.push_str(&format!(
            "  {label}{:padding$}{help}\n",
            "",
            padding = padding
        ));
    }
    out.push('\n');
    render_help_option_groups(&mut out, groups);
    if !command.notes.is_empty() {
        out.push_str(command.notes);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_help_lists_commands_and_options_concisely() {
        let help = render_help();
        assert!(help.contains("documentation show"));
        assert!(help.contains("documentation file [FILE]"));
        assert!(help.contains("rpm build [--bin NAME]"));
        assert!(help.contains("completion [bash|zsh|fish]"));
        assert!(help.contains("rpm deploy options:"));
        assert!(help.contains("check/dev/rpm options:"));
        assert!(!help.contains("qui documentation"));
        for context in contexts().into_iter().skip(1) {
            if context.command.help_hidden {
                continue;
            }
            for option in context.command.options {
                assert!(
                    help.contains(&option.label()),
                    "help missing option {} for {}",
                    option.label(),
                    context.path
                );
            }
        }
    }

    #[test]
    fn documentation_help_describes_show_and_file() {
        let help = render_documentation_help();
        assert!(help.starts_with("usage: do documentation <command> [options]"));
        assert!(help.contains("show"));
        assert!(help.contains("file [FILE]"));
        assert!(help.contains("less -R"));
        assert!(help.contains("target/qui-documentation.md"));
    }

    #[test]
    fn rpm_and_completion_have_section_help() {
        let rpm = render_rpm_help();
        assert!(rpm.starts_with("usage: do rpm <command> [options]"));
        assert!(rpm.contains("build [--bin NAME]"));
        assert!(rpm.contains("deploy [opts]"));
        let completion = render_completion_help();
        assert!(completion.starts_with("usage: do completion <shell>"));
        for shell in SHELLS {
            assert!(completion.contains(shell));
        }
    }

    #[test]
    fn contexts_contain_nested_commands() {
        let paths: Vec<String> = contexts().into_iter().map(|c| c.path).collect();
        assert!(paths.contains(&"documentation show".to_string()));
        assert!(paths.contains(&"documentation file".to_string()));
        assert!(paths.contains(&"rpm deploy".to_string()));
    }
}
