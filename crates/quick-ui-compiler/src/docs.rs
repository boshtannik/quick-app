//! Human-readable reference generated from the Rust component definitions in
//! `components.rs` (doc comments and field types). Nothing here duplicates the
//! component parameter docs; `metadata` extracts them from the source.

use crate::metadata::{components, ComponentSpec, FieldSpec, TypeKind};

const STRUCTURE: &[(&str, &str)] = &[
    ("include <path>", "Top-level include merges menus from another `.qui` file; indented include inside a menu inserts a reusable item fragment. Paths are relative to the including file; cycles are rejected."),
    ("root <menu>", "Selects the starting menu. If omitted, `main` is used, or the first menu if there is only one."),
    ("menu <name>", "Starts a menu block. Following item lines belong to it until another top-level `menu`/`root` or top-level `include`."),
    ("$version", "Anywhere in a string, replaced at build time with the application/RPM version (`CARGO_PKG_VERSION`)."),
];

fn syntax_value(field: &FieldSpec) -> String {
    let value = match (field.name.as_str(), field.kind) {
        ("options", TypeKind::Options) => "\"A,B,C\"",
        ("to", TypeKind::MenuName) => "<menu>",
        (_, TypeKind::Float) => "<number>",
        (_, TypeKind::PositiveInt) => "<positive int>",
        (_, TypeKind::Bool) => "true|false",
        (_, TypeKind::InputStyle) => "underlined|bordered|none",
        (_, TypeKind::Index) => "<index>",
        (_, TypeKind::IndexList) => "\"0,2\"",
        (_, TypeKind::TimeOfDay) => "\"HH:MM\"",
        (_, TypeKind::DateIso) => "\"YYYY-MM-DD\"",
        (_, TypeKind::ColorHex) => "\"#RRGGBB\"",
        (_, TypeKind::UnitText) => "\"%\"",
        (_, TypeKind::DigitText) => "\"0\"",
        (_, TypeKind::Text) => "\"...\"",
        (_, TypeKind::Identifier) => "<id>",
        (_, TypeKind::Options) => "\"A,B\"",
        (_, TypeKind::MenuName) => "<menu>",
    };
    value.to_string()
}

fn field_syntax(field: &FieldSpec) -> String {
    if field.name == "id" {
        return "<id>".to_string();
    }
    if field.name == "label" {
        return "\"label\"".to_string();
    }
    if field.name == "text" {
        return "\"text\"".to_string();
    }
    let value = syntax_value(field);
    if field.optional {
        format!("[{name}={value}]", name = field.name)
    } else {
        format!("{name}={value}", name = field.name)
    }
}

fn component_syntax(spec: &ComponentSpec) -> String {
    let mut parts = vec![spec.keyword.clone()];
    for field in &spec.fields {
        parts.push(field_syntax(field));
    }
    parts.join(" ")
}

fn escape_markdown_table(text: &str) -> String {
    text.replace('|', "\\|")
}

fn field_table_row(field: &FieldSpec) -> String {
    format!(
        "| `{}` | {} | {} |\n",
        field.name,
        field.kind.display_name(),
        escape_markdown_table(&field.description)
    )
}

fn rust_access(spec: &ComponentSpec) -> Vec<String> {
    let id = "<id>";
    match spec.keyword.as_str() {
        "title" | "label" => vec!["Non-interactive text; not exposed as a Rust value.".to_string()],
        "action" => {
            let mut lines = vec![
                format!("Callback: `on_{id}_triggered(|| ...)` / `callback {id}_triggered()`."),
                "Activated by swiping right or pressing Right Arrow; emits the good sound.".to_string(),
            ];
            if spec.field("to").is_some() {
                lines.push("With `to=`, submenu navigation is handled by `menu-requested` in the template; `<id>_triggered` still fires.".to_string());
            }
            lines
        }
        "toggle" => vec![
            format!("Property: `{id}_checked: bool` (`set_{id}_checked` / `get_{id}_checked`)."),
            format!("Callback: `on_{id}_toggled(bool)`."),
        ],
        "slider" => vec![
            format!("Property: `{id}_value: float` (`set_{id}_value` / `get_{id}_value`)."),
            format!("Callback: `on_{id}_changed(float)`."),
            "Edit view shows only the active slider; swipe up increases, down decreases; reversing drag works without lifting.".to_string(),
        ],
        "progress" => vec![
            format!("Property: `{id}_value: float` (`set_{id}_value` / `get_{id}_value`)."),
            "Display-only: no callback; update from Rust or smart-home logic whenever needed.".to_string(),
        ],
        "input" | "textarea" | "number" => {
            let mut lines = vec![
                format!("Property: `{id}_text: string` (`set_{id}_text` / `get_{id}_text`)."),
                format!("Callback: `on_{id}_edited(string)` fired for user edits."),
                "Focusing places the cursor at the end of existing text.".to_string(),
            ];
            if spec.field("max-length").is_some() {
                lines.push("`max-length` truncation is enforced by the generated Rust hook.".to_string());
            }
            if spec.keyword == "number" {
                lines.push("Numeric input requests the Sailfish numeric keyboard via Maliit hints/contentType.".to_string());
            }
            if spec.keyword == "textarea" {
                lines.push("Wraps words; multi-line editing.".to_string());
            }
            lines
        }
        "choice" => vec![
            format!("Property: `{id}_value: int` (`set_{id}_value` / `get_{id}_value`)."),
            format!("Callback: `on_{id}_changed(int)`."),
            format!("Generated enum type (PascalCase of id) with `as_value()`, `from_value(int)`, `label()`, `INITIAL`; helpers `set_{id}_choice(Enum)` and `{id}_choice() -> Option<Enum>`."),
            "Row shows the current option text on the right before the dot.".to_string(),
        ],
        "multi" => vec![
            format!("Properties: `{id}_0_checked`, `{id}_1_checked`, ...: bool."),
            format!("Callback: `on_{id}_changed()` (no arguments)."),
            format!("Generated struct (PascalCase of id) with bool fields, `OPTION_LABELS`, `from_flags([bool; N])`, `flags()`; helpers `set_{id}_flags(Struct)` and `{id}_flags() -> Struct`."),
            "Row shows `<selected>/<total>` on the right before the dot.".to_string(),
        ],
        "time" => vec![
            format!("Properties: `{id}_hour: int`, `{id}_minute: int`."),
            format!("Callback: `on_{id}_changed(int hour, int minute)`."),
            format!("Generated `TimeValue {{ hour, minute }}`; helpers `set_{id}_time(TimeValue)` and `{id}_time() -> TimeValue`."),
            "Row shows HH:MM on the right before the dot.".to_string(),
        ],
        "date" => vec![
            format!("Properties: `{id}_year`, `{id}_month`, `{id}_day`: int."),
            format!("Callback: `on_{id}_changed(int year, int month, int day)`."),
            format!("Generated `DateValue {{ year, month, day }}`; helpers `set_{id}_date(DateValue)` and `{id}_date() -> DateValue`."),
            "Row shows YYYY-MM-DD on the right before the dot.".to_string(),
        ],
        "color" => vec![
            format!("Properties: `{id}_red`, `{id}_green`, `{id}_blue`: int (0..255)."),
            format!("Callback: `on_{id}_changed(int red, int green, int blue)`."),
            format!("Generated `ColorValue {{ red, green, blue }}`; helpers `set_{id}_color(ColorValue)` and `{id}_color() -> ColorValue`."),
            "Row shows the current color as a larger swatch dot at the right.".to_string(),
        ],
        _ => Vec::new(),
    }
}

fn markdown_table_row(field: &FieldSpec) -> String {
    field_table_row(field)
}

/// Render the Markdown reference for all `.qui` components.
pub fn render_markdown_documentation() -> String {
    let mut out = String::new();
    out.push_str("# Quick UI `.qui` Component Reference\n\n");
    out.push_str("Quick UI is a swipe-first, monochrome menu framework for Sailfish OS and PC. ");
    out.push_str("UI screens are written in `.qui` files using plain lines with no curly braces. ");
    out.push_str("The compiler validates declarations at build time and generates typed Rust bindings.\n\n");

    out.push_str("## Components\n\n");
    out.push_str("| Component | Description |\n|---|---|\n");
    for spec in components() {
        out.push_str(&format!(
            "| `{}` | {} |\n",
            spec.keyword,
            escape_markdown_table(&spec.summary)
        ));
    }
    out.push('\n');

    out.push_str("## Language structure and common conventions\n\n");
    for (syntax, description) in STRUCTURE {
        out.push_str(&format!("- `{syntax}` — {description}\n"));
    }
    out.push_str("- Every component starts with a mandatory `<id>` (unique ASCII identifier). ");
    out.push_str("It generates the Rust property and callback names (`<id>_...`).\n");
    out.push_str("- Optional boolean properties are written `true`/`false`; string values are quoted with `\"...\"`.\n");
    out.push_str("- PC keyboard: Up/Down or k/j select, Right/Enter or l good/activate, Left/Esc/Backspace or h bad/cancel (vim keys); Esc leaves text editing.\n");
    out.push_str("- `invert-on-selected` (alias `invert_on_selected`) applies to `input`, `textarea`, and `number`.\n");
    out.push_str("- Input `style` decoration is visible only while the field is selected.\n\n");

    out.push_str("## Component details\n\n");
    for spec in components() {
        out.push_str(&format!("### Component `{}`\n\n{}\n\n", spec.keyword, spec.summary));
        if spec.accelerated_adjustment {
            out.push_str("Rapid repeated adjustments accelerate; pausing briefly returns to calm 1× precision.\n\n");
        }
        if let Some(navigation) = spec.field_navigation {
            out.push_str(&format!(
                "Right/Good cycles through the {} fields (wrapping from the last field to the first); Left/Bad closes the picker from any field.\n\n",
                navigation.field_count
            ));
        }
        out.push_str(&format!("**Syntax**\n\n```text\n{}\n```\n\n", component_syntax(spec)));
        out.push_str("**Mandatory parameters**\n\n");
        out.push_str("| Parameter | Type | Description |\n|---|---|---|\n");
        for field in spec.mandatory_fields() {
            out.push_str(&markdown_table_row(field));
        }
        out.push('\n');
        out.push_str("**Optional parameters**\n\n");
        let optional: Vec<&FieldSpec> = spec.optional_fields().collect();
        if optional.is_empty() {
            out.push_str("None.\n\n");
        } else {
            out.push_str("| Parameter | Type | Description |\n|---|---|---|\n");
            for field in optional {
                out.push_str(&markdown_table_row(field));
            }
            out.push('\n');
        }
        out.push_str("**Generated Rust access**\n\n");
        for line in rust_access(spec) {
            out.push_str(&format!("- {line}\n"));
        }
        out.push('\n');
    }

    out.push_str("## Example screen\n\n");
    out.push_str("```text\n");
    out.push_str("# ui/screens/main.qui\ninclude ../menus/about.qui\n\nroot main\n\nmenu main\n");
    out.push_str("  title heading \"Quick UI\"\n");
    out.push_str("  label hint \"Swipe up/down to select · right to activate · left to cancel\"\n");
    out.push_str("  toggle invert \"Invert colors\" value=false\n");
    out.push_str("  slider volume \"Volume\" min=0 max=100 step=5 value=30\n");
    out.push_str("  input name \"Name\" placeholder=\"Type your name\" max-length=24 style=none invert-on-selected=true\n");
    out.push_str("  time alarm \"Alarm\" value=\"07:30\"\n");
    out.push_str("  date birthday \"Birthday\" value=\"1990-06-15\"\n");
    out.push_str("  color accent \"Accent color\" value=\"#3a7bd5\"\n");
    out.push_str("  action about \"About\" to=about\n");
    out.push_str("  action quit \"Quit\"\n");
    out.push_str("```\n");
    out
}

const ANSI_RESET: &str = "\x1b[0m";
const ANSI_BOLD: &str = "\x1b[1m";
const ANSI_CYAN: &str = "\x1b[36m";
const ANSI_GREEN: &str = "\x1b[32m";
const ANSI_YELLOW: &str = "\x1b[33m";
const ANSI_UNDERLINE: &str = "\x1b[4m";
const TERMINAL_WIDTH: usize = 88;

fn style_inline(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut code = false;
    let mut bold = false;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '`' {
            code = !code;
            out.push_str(if code { ANSI_CYAN } else { ANSI_RESET });
            i += 1;
            continue;
        }
        if ch == '*' && chars.get(i + 1) == Some(&'*') {
            bold = !bold;
            out.push_str(if bold { ANSI_BOLD } else { ANSI_RESET });
            i += 2;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    if code || bold {
        out.push_str(ANSI_RESET);
    }
    out
}

fn write_wrapped(out: &mut String, text: &str, indent: &str, bullet: bool) {
    let first_prefix = if bullet { "  • ".to_string() } else { indent.to_string() };
    let continuation_prefix = if bullet { "    ".to_string() } else { indent.to_string() };
    let width = TERMINAL_WIDTH.saturating_sub(first_prefix.len()).max(20);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let visible_len = current.chars().filter(|c| *c != '`' && *c != '*').count();
        let word_len = word.chars().filter(|c| *c != '`' && *c != '*').count();
        if !current.is_empty() && visible_len + 1 + word_len > width {
            lines.push(current);
            current = String::new();
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    for (index, line) in lines.iter().enumerate() {
        if index == 0 {
            out.push_str(&first_prefix);
        } else {
            out.push('\n');
            out.push_str(&continuation_prefix);
        }
        out.push_str(&style_inline(line));
    }
    out.push('\n');
}

/// Render the component reference as ANSI-styled text for terminal display.
pub fn render_terminal_documentation() -> String {
    let mut out = String::new();
    out.push_str(&format!("\n{ANSI_BOLD}{ANSI_CYAN}Quick UI .qui Component Reference{ANSI_RESET}\n\n"));
    write_wrapped(
        &mut out,
        "Quick UI is a swipe-first, monochrome menu framework for Sailfish OS and PC. UI screens are written in .qui files using plain lines with no curly braces. The compiler validates declarations at build time and generates typed Rust bindings.",
        "",
        false,
    );
    out.push('\n');
    out.push_str(&format!("{ANSI_BOLD}{ANSI_GREEN}Components{ANSI_RESET}\n\n"));
    for spec in components() {
        let line = format!("**{}** — {}", spec.keyword, spec.summary);
        write_wrapped(&mut out, &line, "", true);
    }
    out.push('\n');
    out.push_str(&format!("{ANSI_BOLD}{ANSI_GREEN}Language structure and common conventions{ANSI_RESET}\n\n"));
    for (syntax, description) in STRUCTURE {
        let line = format!("`{}` — {}", syntax, description);
        write_wrapped(&mut out, &line, "", true);
    }
    for line in [
        "Every component starts with a mandatory <id> (unique ASCII identifier). It generates the Rust property and callback names (<id>_...).",
        "Optional boolean properties are written true/false; string values are quoted with \"...\".",
        "PC keyboard: Up/Down or k/j select, Right/Enter or l good/activate, Left/Esc/Backspace or h bad/cancel (vim keys); Esc leaves text editing.",
        "invert-on-selected (alias invert_on_selected) applies to input, textarea, and number.",
        "Input style decoration is visible only while the field is selected.",
    ] {
        write_wrapped(&mut out, line, "", true);
    }
    out.push('\n');
    out.push_str(&format!("{ANSI_BOLD}{ANSI_GREEN}Component details{ANSI_RESET}\n"));
    for spec in components() {
        out.push('\n');
        out.push_str(&format!(
            "{ANSI_BOLD}{ANSI_UNDERLINE}{ANSI_YELLOW}Component {}{ANSI_RESET}\n\n",
            spec.keyword
        ));
        write_wrapped(&mut out, &spec.summary, "  ", false);
        if spec.accelerated_adjustment {
            write_wrapped(&mut out, "Rapid repeated adjustments accelerate; pausing briefly returns to calm 1x precision.", "  ", false);
        }
        if let Some(navigation) = spec.field_navigation {
            let line = format!(
                "Right/Good cycles through the {} fields (wrapping from the last field to the first); Left/Bad closes the picker from any field.",
                navigation.field_count
            );
            write_wrapped(&mut out, &line, "  ", false);
        }
        out.push('\n');
        out.push_str(&format!("{ANSI_BOLD}Syntax{ANSI_RESET}\n"));
        out.push_str(&format!("  {ANSI_CYAN}{}{ANSI_RESET}\n\n", component_syntax(spec)));
        out.push_str(&format!("{ANSI_BOLD}Mandatory parameters{ANSI_RESET}\n"));
        for field in spec.mandatory_fields() {
            let line = format!("**{}** ({}) — {}", field.name, field.kind.display_name(), field.description);
            write_wrapped(&mut out, &line, "", true);
        }
        out.push_str(&format!("{ANSI_BOLD}Optional parameters{ANSI_RESET}\n"));
        let mut any_optional = false;
        for field in spec.optional_fields() {
            any_optional = true;
            let line = format!("**{}** ({}) — {}", field.name, field.kind.display_name(), field.description);
            write_wrapped(&mut out, &line, "", true);
        }
        if !any_optional {
            out.push_str("  None.\n");
        }
        out.push_str(&format!("{ANSI_BOLD}Rust access{ANSI_RESET}\n"));
        for line in rust_access(spec) {
            write_wrapped(&mut out, &line, "", true);
        }
    }
    out.push('\n');
    out.push_str(&format!("{ANSI_BOLD}{ANSI_GREEN}Example screen{ANSI_RESET}\n\n"));
    out.push_str(ANSI_CYAN);
    out.push_str("# ui/screens/main.qui\ninclude ../menus/about.qui\n\nroot main\n\nmenu main\n");
    out.push_str("  title heading \"Quick UI\"\n");
    out.push_str("  label hint \"Swipe up/down to select · right to activate · left to cancel\"\n");
    out.push_str("  toggle invert \"Invert colors\" value=false\n");
    out.push_str("  slider volume \"Volume\" min=0 max=100 step=5 value=30\n");
    out.push_str("  input name \"Name\" placeholder=\"Type your name\" max-length=24 style=none invert-on-selected=true\n");
    out.push_str("  time alarm \"Alarm\" value=\"07:30\"\n");
    out.push_str("  date birthday \"Birthday\" value=\"1990-06-15\"\n");
    out.push_str("  color accent \"Accent color\" value=\"#3a7bd5\"\n");
    out.push_str("  action about \"About\" to=about\n");
    out.push_str("  action quit \"Quit\"\n");
    out.push_str(ANSI_RESET);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_documented_components() {
        let markdown = render_markdown_documentation();
        assert!(markdown.starts_with("# Quick UI"));
        assert!(markdown.contains("## Components"));
        assert!(markdown.contains("## Component details"));
        for spec in components() {
            assert!(markdown.contains(&format!("### Component `{}`", spec.keyword)), "missing {}", spec.keyword);
            for field in &spec.fields {
                assert!(markdown.contains(&format!("| `{}` |", field.name)), "missing field {}", field.name);
            }
        }
        assert!(markdown.contains("| `invert-on-selected` |"));
    }

    #[test]
    fn renders_ansi_terminal_docs() {
        let text = render_terminal_documentation();
        assert!(text.contains("Quick UI .qui Component Reference"));
        assert!(text.contains(ANSI_BOLD));
        assert!(text.contains("slider"));
        assert!(text.contains("Component slider"));
        assert!(!text.contains("### Component"));
    }
}
