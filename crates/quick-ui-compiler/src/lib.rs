//! Parser and validator for Quick UI's line-based declarative menu language.
//!
//! `.qui` files contain plain lines, no curly braces:
//!
//! ```text
//! include parts/controls.qui
//! root main
//! menu main
//!   header title "Quick UI"
//!   toggle invert "Invert colors" value=false
//!   slider volume "Volume" min=0 max=100 step=5 value=50
//!   input name "Name" placeholder="Type here"
//!   action quit "Quit"
//! ```

pub mod component_types;
pub mod components;
mod metadata;
pub mod docs;
pub use docs::{render_markdown_documentation, render_terminal_documentation};

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

const DEFAULT_SLIDER_MIN: f64 = 0.0;
const DEFAULT_SLIDER_MAX: f64 = 100.0;
const DEFAULT_SLIDER_STEP: f64 = 1.0;
const DEFAULT_NUMBER_VALUE: &str = "0";
const DEFAULT_INPUT_MAX_LENGTH: i32 = 128;
const DEFAULT_DATE_VALUE: &str = "2000-01-01";
const DEFAULT_COLOR_VALUE: &str = "#000000";
const MIN_YEAR: i32 = 1900;
const MAX_YEAR: i32 = 2100;

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub path: PathBuf,
    pub line: usize,
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "{}:{}: {}", self.path.display(), self.line, self.message)
        } else {
            write!(f, "{}: {}", self.path.display(), self.message)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub root_menu: String,
    pub menus: Vec<Menu>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub name: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub kind: ItemKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ItemKind {
    Header { text: String },
    Label { text: String },
    Action { label: String, submenu: Option<String> },
    Toggle { label: String, checked: bool },
    Slider { label: String, minimum: f64, maximum: f64, step: f64, value: f64 },
    Input { label: String, placeholder: String, value: String, multiline: bool, style: InputStyle, max_length: i32, invert_on_selected: bool },
    Number { label: String, value: String, max_length: i32, style: InputStyle, invert_on_selected: bool },
    Choice { label: String, options: Vec<String>, value: i32 },
    Multi { label: String, options: Vec<String>, mask: i32 },
    Progress { label: String, minimum: f64, maximum: f64, value: f64, unit: String },
    Time { label: String, hour: i32, minute: i32 },
    Date { label: String, year: i32, month: i32, day: i32 },
    Color { label: String, red: i32, green: i32, blue: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputStyle {
    Underlined,
    Bordered,
    None,
}

impl InputStyle {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "underlined" => Some(Self::Underlined),
            "bordered" => Some(Self::Bordered),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

impl ItemKind {
    pub fn is_selectable(&self) -> bool {
        !matches!(self, ItemKind::Header { .. } | ItemKind::Label { .. } | ItemKind::Progress { .. })
    }

    /// Number of navigable fields for picker components that implement
    /// [`component_types::FieldNavigation`].
    pub fn picker_field_count(&self) -> Option<i32> {
        let keyword = match self {
            ItemKind::Time { .. } => "time",
            ItemKind::Date { .. } => "date",
            ItemKind::Color { .. } => "color",
            _ => return None,
        };
        metadata::component(keyword)
            .and_then(|spec| spec.field_navigation)
            .map(|navigation| navigation.field_count)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Str(String),
    Eq,
}

struct Compiler {
    diagnostics: Vec<Diagnostic>,
    root_menu: Option<(String, PathBuf, usize)>,
    menus: Vec<Menu>,
    menu_by_name: HashMap<String, usize>,
    seen_ids: HashMap<String, (PathBuf, usize)>,
    include_stack: Vec<PathBuf>,
    version: String,
}

impl Compiler {
    fn new(version: String) -> Self {
        Self {
            diagnostics: Vec::new(),
            root_menu: None,
            menus: Vec::new(),
            menu_by_name: HashMap::new(),
            seen_ids: HashMap::new(),
            include_stack: Vec::new(),
            version,
        }
    }

    fn substitute_version(&self, value: &str) -> String {
        value.replace("$version", &self.version)
    }

    fn error(&mut self, path: &Path, line: usize, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            path: path.to_path_buf(),
            line,
            message: message.into(),
        });
    }

    fn parse_top_file(&mut self, path: &Path) {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if self.include_stack.contains(&canonical) {
            self.error(path, 0, "include cycle detected");
            return;
        }
        self.include_stack.push(canonical);
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) => {
                self.error(path, 0, format!("cannot read file: {err}"));
                self.include_stack.pop();
                return;
            }
        };
        let mut current_menu: Option<usize> = None;
        for (line_index, raw_line) in text.lines().enumerate() {
            let line_number = line_index + 1;
            let tokens = match tokenize(raw_line) {
                Ok(tokens) => tokens,
                Err(message) => {
                    self.error(path, line_number, message);
                    continue;
                }
            };
            if tokens.is_empty() {
                continue;
            }
            let indented = raw_line.starts_with([' ', '\t']);
            let Some(command) = tokens.first().and_then(token_word) else {
                self.error(path, line_number, "expected a command name");
                continue;
            };
            match command {
                "include" => {
                    let Some(include_path) = parse_include_path(&tokens, path, line_number, &mut self.diagnostics) else {
                        continue;
                    };
                    if indented {
                        if let Some(menu_index) = current_menu {
                            let items = self.parse_fragment(&include_path);
                            self.menus[menu_index].items.extend(items);
                        } else {
                            self.error(path, line_number, "indented include must be inside a menu");
                        }
                    } else {
                        self.parse_top_file(&include_path);
                        current_menu = None;
                    }
                }
                "root" => {
                    current_menu = None;
                    if indented {
                        self.error(path, line_number, "root must start at column 0");
                        continue;
                    }
                    match tokens.as_slice() {
                        [_, name] => {
                            if let Some(name) = token_word(name) {
                                if !is_identifier(name) {
                                    self.error(path, line_number, format!("invalid menu name `{name}`"));
                                } else if let Some((existing, _, _)) = &self.root_menu {
                                    if existing != name {
                                        self.error(path, line_number, format!("conflicting root menu `{name}` (already `{existing}`)"));
                                    }
                                } else {
                                    self.root_menu = Some((name.to_string(), path.to_path_buf(), line_number));
                                }
                            } else {
                                self.error(path, line_number, "root expects a menu name");
                            }
                        }
                        _ => self.error(path, line_number, "usage: root <menu>"),
                    }
                }
                "menu" => {
                    current_menu = None;
                    if indented {
                        self.error(path, line_number, "menu must start at column 0");
                        continue;
                    }
                    match tokens.as_slice() {
                        [_, name] => {
                            if let Some(name) = token_word(name) {
                                if !is_identifier(name) {
                                    self.error(path, line_number, format!("invalid menu name `{name}`"));
                                } else if self.menu_by_name.contains_key(name) {
                                    self.error(path, line_number, format!("duplicate menu `{name}`"));
                                } else {
                                    let index = self.menus.len();
                                    self.menus.push(Menu { name: name.to_string(), items: Vec::new() });
                                    self.menu_by_name.insert(name.to_string(), index);
                                    current_menu = Some(index);
                                }
                            } else {
                                self.error(path, line_number, "menu expects a name");
                            }
                        }
                        _ => self.error(path, line_number, "usage: menu <name>"),
                    }
                }
                _ => {
                    if let Some(menu_index) = current_menu {
                        if let Some(item) = self.parse_item(&tokens, path, line_number) {
                            self.menus[menu_index].items.push(item);
                        }
                    } else {
                        self.error(path, line_number, format!("unknown command `{command}` outside a menu"));
                    }
                }
            }
        }
        self.include_stack.pop();
    }

    fn parse_fragment(&mut self, path: &Path) -> Vec<Item> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if self.include_stack.contains(&canonical) {
            self.error(path, 0, "include cycle detected");
            return Vec::new();
        }
        self.include_stack.push(canonical);
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) => {
                self.error(path, 0, format!("cannot read file: {err}"));
                self.include_stack.pop();
                return Vec::new();
            }
        };
        let mut items = Vec::new();
        for (line_index, raw_line) in text.lines().enumerate() {
            let line_number = line_index + 1;
            let tokens = match tokenize(raw_line) {
                Ok(tokens) => tokens,
                Err(message) => {
                    self.error(path, line_number, message);
                    continue;
                }
            };
            if tokens.is_empty() {
                continue;
            }
            let Some(command) = tokens.first().and_then(token_word) else {
                self.error(path, line_number, "expected an item or include");
                continue;
            };
            match command {
                "include" => {
                    if let Some(include_path) = parse_include_path(&tokens, path, line_number, &mut self.diagnostics) {
                        items.extend(self.parse_fragment(&include_path));
                    }
                }
                "menu" | "root" => {
                    self.error(path, line_number, format!("`{command}` is not allowed in an item fragment"));
                }
                _ => {
                    if let Some(item) = self.parse_item(&tokens, path, line_number) {
                        items.push(item);
                    }
                }
            }
        }
        self.include_stack.pop();
        items
    }

    fn parse_item(&mut self, tokens: &[Tok], path: &Path, line: usize) -> Option<Item> {
        let command = tokens.first().and_then(token_word)?;
        let Some(id) = tokens.get(1).and_then(token_word) else {
            self.error(path, line, format!("`{command}` expects an item id"));
            return None;
        };
        if !is_identifier(id) {
            self.error(path, line, format!("invalid item id `{id}`"));
            return None;
        }
        if let Some((prev_path, prev_line)) = self.seen_ids.get(id) {
            self.error(
                path,
                line,
                format!("duplicate item id `{id}` (first defined at {}:{prev_line})", prev_path.display()),
            );
            return None;
        }
        let Some(text_token) = tokens.get(2).and_then(token_text) else {
            self.error(path, line, format!("`{command}` expects a label string after `{id}`"));
            return None;
        };
        let text = self.substitute_version(text_token);
        let mut props = HashMap::new();
        let mut index = 3;
        while index < tokens.len() {
            let Some(key) = token_word(&tokens[index]) else {
                self.error(path, line, format!("expected property name, got {}", token_display(&tokens[index])));
                return None;
            };
            if !is_property_name(key) {
                self.error(path, line, format!("invalid property name `{key}`"));
                return None;
            }
            let key = if key == "invert_on_selected" { "invert-on-selected" } else { key };
            if index + 2 >= tokens.len() || !matches!(tokens[index + 1], Tok::Eq) {
                self.error(path, line, format!("expected `{key}=<value>`"));
                return None;
            }
            let Some(value) = token_text(&tokens[index + 2]) else {
                self.error(path, line, format!("expected a value after `{key}=`"));
                return None;
            };
            if props.insert(key.to_string(), self.substitute_version(value)).is_some() {
                self.error(path, line, format!("duplicate property `{key}`"));
                return None;
            }
            index += 3;
        }

        let spec_keyword = if command == "header" { "title" } else { command };
        let Some(spec) = metadata::component(spec_keyword) else {
            self.error(path, line, format!("unknown item type `{command}`"));
            return None;
        };
        let allowed = spec.allowed_properties();
        for key in props.keys() {
            if !allowed.contains(&key.as_str()) {
                self.error(path, line, format!("unknown property `{key}` for `{command}`"));
                return None;
            }
        }
        for field in spec.mandatory_fields() {
            if field.name != "id"
                && field.name != "label"
                && field.name != "text"
                && !props.contains_key(&field.name)
            {
                self.error(path, line, format!("missing mandatory property `{}` for `{command}`", field.name));
                return None;
            }
        }

        let kind = match command {
            "header" | "title" => ItemKind::Header { text: text.clone() },
            "label" => ItemKind::Label { text: text.clone() },
            "action" => {
                let submenu = props.get("to").cloned();
                if let Some(target) = &submenu {
                    if !is_identifier(target) {
                        self.error(path, line, format!("invalid submenu target `{target}`"));
                        return None;
                    }
                }
                ItemKind::Action { label: text.clone(), submenu }
            }
            "toggle" => {
                let checked = match props.get("value") {
                    None => false,
                    Some(value) => match parse_bool(value) {
                        Some(checked) => checked,
                        None => {
                            self.error(path, line, "toggle value must be true or false");
                            return None;
                        }
                    },
                };
                ItemKind::Toggle { label: text.clone(), checked }
            }
            "slider" => {
                let mut parse_f64 = |key: &str, default: Option<f64>| -> Option<f64> {
                    match props.get(key) {
                        Some(value) => match value.parse::<f64>() {
                            Ok(number) if number.is_finite() => Some(number),
                            _ => {
                                self.error(path, line, format!("slider `{key}` must be a finite number"));
                                None
                            }
                        },
                        None => default,
                    }
                };
                let minimum = parse_f64("min", Some(DEFAULT_SLIDER_MIN));
                let maximum = parse_f64("max", Some(DEFAULT_SLIDER_MAX));
                let step = parse_f64("step", Some(DEFAULT_SLIDER_STEP));
                let value = parse_f64("value", minimum);
                let (Some(minimum), Some(maximum), Some(step), Some(value)) = (minimum, maximum, step, value) else {
                    return None;
                };
                if minimum >= maximum {
                    self.error(path, line, "slider min must be smaller than max");
                    return None;
                }
                if step <= 0.0 {
                    self.error(path, line, "slider step must be positive");
                    return None;
                }
                if value < minimum || value > maximum {
                    self.error(path, line, "slider value must be between min and max");
                    return None;
                }
                ItemKind::Slider { label: text.clone(), minimum, maximum, step, value }
            }
            "input" | "textarea" => {
                let style = match props.get("style") {
                    None => InputStyle::Underlined,
                    Some(value) => match InputStyle::parse(value) {
                        Some(style) => style,
                        None => {
                            self.error(path, line, "input style must be underlined, bordered, or none");
                            return None;
                        }
                    },
                };
                let Some(max_length) = parse_max_length(props.get("max-length")) else {
                    self.error(path, line, "max-length must be a positive integer");
                    return None;
                };
                let value = props.get("value").cloned().unwrap_or_default();
                if value.chars().count() > max_length as usize {
                    self.error(path, line, "input value is longer than max-length");
                    return None;
                }
                let invert_on_selected = match props.get("invert-on-selected") {
                    None => false,
                    Some(value) => match parse_bool(value) {
                        Some(value) => value,
                        None => {
                            self.error(path, line, "invert-on-selected must be true or false");
                            return None;
                        }
                    },
                };
                ItemKind::Input {
                    label: text.clone(),
                    placeholder: props.get("placeholder").cloned().unwrap_or_default(),
                    value,
                    multiline: command == "textarea",
                    style,
                    max_length,
                    invert_on_selected,
                }
            }
            "number" => {
                let Some(max_length) = parse_max_length(props.get("max-length")) else {
                    self.error(path, line, "max-length must be a positive integer");
                    return None;
                };
                let value = props.get("value").cloned().unwrap_or_else(|| DEFAULT_NUMBER_VALUE.to_string());
                if !value.chars().all(|ch| ch.is_ascii_digit()) {
                    self.error(path, line, "number value must contain only digits");
                    return None;
                }
                if value.chars().count() > max_length as usize {
                    self.error(path, line, "number value is longer than max-length");
                    return None;
                }
                let style = match props.get("style") {
                    None => InputStyle::Underlined,
                    Some(value) => match InputStyle::parse(value) {
                        Some(style) => style,
                        None => {
                            self.error(path, line, "input style must be underlined, bordered, or none");
                            return None;
                        }
                    },
                };
                let invert_on_selected = match props.get("invert-on-selected") {
                    None => false,
                    Some(value) => match parse_bool(value) {
                        Some(value) => value,
                        None => {
                            self.error(path, line, "invert-on-selected must be true or false");
                            return None;
                        }
                    },
                };
                ItemKind::Number { label: text.clone(), value, max_length, style, invert_on_selected }
            }
            "choice" | "multi" => {
                let Some(raw_options) = props.get("options") else {
                    self.error(path, line, format!("`{command}` requires options=\"A,B,C\""));
                    return None;
                };
                let options: Vec<String> = raw_options.split(',').map(|option| option.trim().to_string()).collect();
                if options.is_empty() || options.iter().any(|option| option.is_empty()) {
                    self.error(path, line, "options must be a comma-separated list of non-empty labels");
                    return None;
                }
                let mut unique = std::collections::HashSet::new();
                if options.iter().any(|option| !unique.insert(option)) {
                    self.error(path, line, "options must not contain duplicate labels");
                    return None;
                }
                if command == "choice" {
                    let value = match props.get("value") {
                        None => 0,
                        Some(raw) => match raw.parse::<i32>() {
                            Ok(value) if value >= 0 && (value as usize) < options.len() => value,
                            _ => {
                                self.error(path, line, "choice value must be an option index");
                                return None;
                            }
                        },
                    };
                    ItemKind::Choice { label: text.clone(), options, value }
                } else {
                    let mut mask: i32 = 0;
                    if let Some(raw) = props.get("value") {
                        for part in raw.split(',').map(str::trim).filter(|part| !part.is_empty()) {
                            match part.parse::<usize>() {
                                Ok(index) if index < options.len() => {
                                    mask |= 1_i32 << index;
                                }
                                _ => {
                                    self.error(path, line, "multi value must be a list of option indices");
                                    return None;
                                }
                            }
                        }
                    }
                    ItemKind::Multi { label: text.clone(), options, mask }
                }
            }
            "progress" => {
                let parse_f64 = |key: &str, default: f64| -> Option<f64> {
                    match props.get(key) {
                        None => Some(default),
                        Some(raw) => match raw.parse::<f64>() {
                            Ok(value) if value.is_finite() => Some(value),
                            _ => None,
                        },
                    }
                };
                let Some(minimum) = parse_f64("min", DEFAULT_SLIDER_MIN) else {
                    self.error(path, line, "progress `min` must be a finite number");
                    return None;
                };
                let Some(maximum) = parse_f64("max", DEFAULT_SLIDER_MAX) else {
                    self.error(path, line, "progress `max` must be a finite number");
                    return None;
                };
                let Some(value) = parse_f64("value", minimum) else {
                    self.error(path, line, "progress `value` must be a finite number");
                    return None;
                };
                if minimum >= maximum {
                    self.error(path, line, "progress min must be smaller than max");
                    return None;
                }
                if value < minimum || value > maximum {
                    self.error(path, line, "progress value must be between min and max");
                    return None;
                }
                ItemKind::Progress {
                    label: text.clone(),
                    minimum,
                    maximum,
                    value,
                    unit: props.get("unit").cloned().unwrap_or_default(),
                }
            }
            "time" => {
                let raw = props.get("value").map(String::as_str).unwrap_or("00:00");
                let Some((hour, minute)) = parse_time_value(raw) else {
                    self.error(path, line, "time value must be HH:MM (00:00..23:59)");
                    return None;
                };
                ItemKind::Time { label: text.clone(), hour, minute }
            }
            "date" => {
                let raw = props.get("value").map(String::as_str).unwrap_or(DEFAULT_DATE_VALUE);
                let Some((year, month, day)) = parse_date_value(raw) else {
                    self.error(path, line, "date value must be YYYY-MM-DD (1900..2100)");
                    return None;
                };
                ItemKind::Date { label: text.clone(), year, month, day }
            }
            "color" => {
                let raw = props.get("value").map(String::as_str).unwrap_or(DEFAULT_COLOR_VALUE);
                let Some((red, green, blue)) = parse_color_value(raw) else {
                    self.error(path, line, "color value must be #RRGGBB");
                    return None;
                };
                ItemKind::Color { label: text.clone(), red, green, blue }
            }
            _ => {
                self.error(path, line, format!("unknown item type `{command}`"));
                return None;
            }
        };
        self.seen_ids.insert(id.to_string(), (path.to_path_buf(), line));
        Some(Item { id: id.to_string(), kind })
    }
}

fn parse_include_path(tokens: &[Tok], current_file: &Path, line: usize, diagnostics: &mut Vec<Diagnostic>) -> Option<PathBuf> {
    let path = match tokens {
        [_, token] => token_text(token).map(|s| s.to_string()),
        _ => None,
    };
    let Some(path) = path else {
        diagnostics.push(Diagnostic {
            path: current_file.to_path_buf(),
            line,
            message: "usage: include <path>".to_string(),
        });
        return None;
    };
    let path = PathBuf::from(path);
    if path.is_absolute() {
        Some(path)
    } else {
        Some(current_file.parent().unwrap_or_else(|| Path::new(".")).join(path))
    }
}

fn token_word(token: &Tok) -> Option<&str> {
    match token {
        Tok::Word(word) => Some(word),
        _ => None,
    }
}

fn token_text(token: &Tok) -> Option<&str> {
    match token {
        Tok::Word(word) | Tok::Str(word) => Some(word),
        Tok::Eq => None,
    }
}

fn token_display(token: &Tok) -> String {
    match token {
        Tok::Word(word) | Tok::Str(word) => format!("`{word}`"),
        Tok::Eq => "`=`".to_string(),
    }
}

fn parse_time_value(raw: &str) -> Option<(i32, i32)> {
    let (hour, minute) = raw.split_once(':')?;
    let hour = hour.parse::<i32>().ok()?;
    let minute = minute.parse::<i32>().ok()?;
    ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some((hour, minute))
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: i32) -> i32 {
    match month {
        2 if is_leap_year(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn parse_date_value(raw: &str) -> Option<(i32, i32, i32)> {
    let parts: Vec<&str> = raw.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let year = parts[0].parse::<i32>().ok()?;
    let month = parts[1].parse::<i32>().ok()?;
    let day = parts[2].parse::<i32>().ok()?;
    if !(MIN_YEAR..=MAX_YEAR).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    if !(1..=days_in_month(year, month)).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

fn parse_color_value(raw: &str) -> Option<(i32, i32, i32)> {
    let hex = raw.strip_prefix('#')?;
    if hex.len() != 6 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let red = u8::from_str_radix(&hex[0..2], 16).ok()? as i32;
    let green = u8::from_str_radix(&hex[2..4], 16).ok()? as i32;
    let blue = u8::from_str_radix(&hex[4..6], 16).ok()? as i32;
    Some((red, green, blue))
}

fn parse_max_length(value: Option<&String>) -> Option<i32> {
    match value {
        None => Some(DEFAULT_INPUT_MAX_LENGTH),
        Some(raw) => raw.parse::<i32>().ok().filter(|length| *length > 0),
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn is_property_name(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else { return false };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn is_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else { return false };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn tokenize(line: &str) -> Result<Vec<Tok>, String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        if ch == '#' {
            break;
        }
        if ch == '=' {
            tokens.push(Tok::Eq);
            index += 1;
            continue;
        }
        if ch == '"' {
            index += 1;
            let mut value = String::new();
            let mut closed = false;
            while index < chars.len() {
                let c = chars[index];
                index += 1;
                if c == '"' {
                    closed = true;
                    break;
                }
                if c == '\\' {
                    if index >= chars.len() {
                        return Err("unterminated escape in string".to_string());
                    }
                    let escaped = chars[index];
                    index += 1;
                    match escaped {
                        'n' => value.push('\n'),
                        'r' => value.push('\r'),
                        't' => value.push('\t'),
                        '"' => value.push('"'),
                        '\\' => value.push('\\'),
                        _ => return Err(format!("unknown escape `\\{escaped}`")),
                    }
                } else {
                    value.push(c);
                }
            }
            if !closed {
                return Err("unterminated string literal".to_string());
            }
            tokens.push(Tok::Str(value));
            continue;
        }
        let mut word = String::new();
        while index < chars.len() {
            let c = chars[index];
            if c.is_whitespace() || c == '=' || c == '#' {
                break;
            }
            if c == '"' {
                return Err("unexpected quote inside unquoted token".to_string());
            }
            word.push(c);
            index += 1;
        }
        if !word.is_empty() {
            tokens.push(Tok::Word(word));
        }
    }
    Ok(tokens)
}

/// Parse a `.qui` file and all of its includes, validating the structure.
pub fn compile_file(path: impl AsRef<Path>) -> Result<Program, Vec<Diagnostic>> {
    compile_file_with_version(path, "")
}

/// Like [`compile_file`], substituting `$version` with the given application version.
pub fn compile_file_with_version(path: impl AsRef<Path>, version: &str) -> Result<Program, Vec<Diagnostic>> {
    let path = path.as_ref();
    let mut compiler = Compiler::new(version.to_string());
    compiler.parse_top_file(path);
    if compiler.menus.is_empty() {
        compiler.error(path, 0, "no menus found");
    }
    let root_menu = match compiler.root_menu.clone() {
        Some((name, _, _)) => {
            if !compiler.menu_by_name.contains_key(&name) {
                compiler.error(path, 0, format!("root menu `{name}` is not defined"));
            }
            name
        }
        None => {
            if compiler.menu_by_name.contains_key("main") {
                "main".to_string()
            } else if let Some(first) = compiler.menus.first() {
                first.name.clone()
            } else {
                String::new()
            }
        }
    };
    let missing_targets: Vec<(String, String)> = compiler
        .menus
        .iter()
        .flat_map(|menu| menu.items.iter())
        .filter_map(|item| match &item.kind {
            ItemKind::Action { submenu: Some(target), .. }
                if !compiler.menu_by_name.contains_key(target) =>
            {
                Some((item.id.clone(), target.clone()))
            }
            _ => None,
        })
        .collect();
    for (item_id, target) in missing_targets {
        compiler.error(path, 0, format!("action `{item_id}` targets unknown menu `{target}`"));
    }
    if compiler.diagnostics.is_empty() {
        Ok(Program { root_menu, menus: compiler.menus })
    } else {
        Err(compiler.diagnostics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir() -> PathBuf {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("quick-ui-compiler-test-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_line_language_and_includes() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("parts")).unwrap();
        fs::create_dir_all(dir.join("menus")).unwrap();
        fs::write(
            dir.join("menus/about.qui"),
            "menu about\n  header about_title \"About\"\n  action back \"Back\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("parts/controls.qui"),
            "toggle invert \"Invert colors\" value=true\nslider volume \"Volume\" min=0 max=10 step=2 value=4\ninput name \"Name\" placeholder=\"Type here\"\nnumber age \"Age\" value=42\ntextarea notes \"Notes\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("main.qui"),
            "include menus/about.qui\nroot main\nmenu main\n  include parts/controls.qui\n  action quit \"Quit\"\n",
        )
        .unwrap();

        let program = compile_file(dir.join("main.qui")).unwrap();
        assert_eq!(program.root_menu, "main");
        assert_eq!(program.menus.len(), 2);
        let main = program.menus.iter().find(|menu| menu.name == "main").unwrap();
        assert!(program.menus.iter().any(|menu| menu.name == "about"));
        assert_eq!(main.items.len(), 6);
        assert_eq!(main.items[0].id, "invert");
        assert!(matches!(main.items[0].kind, ItemKind::Toggle { checked: true, .. }));
        assert!(matches!(main.items[1].kind, ItemKind::Slider { minimum: 0.0, maximum: 10.0, step: 2.0, value: 4.0, .. }));
        assert!(matches!(main.items[3].kind, ItemKind::Number { .. }));
    }

    #[test]
    fn rejects_duplicate_ids_and_bad_slider_bounds() {
        let dir = temp_dir();
        fs::write(
            dir.join("bad.qui"),
            "menu main\n  slider volume \"Volume\" min=10 max=1\n  action volume \"Again\"\n",
        )
        .unwrap();
        let errors = compile_file(dir.join("bad.qui")).unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("min must be smaller")));
    }

    #[test]
    fn validates_submenu_targets() {
        let dir = temp_dir();
        fs::write(
            dir.join("menus.qui"),
            "root main\nmenu main\n  action open \"Open\" to=sub\nmenu sub\n  title heading \"Sub\"\n",
        )
        .unwrap();
        let program = compile_file(dir.join("menus.qui")).unwrap();
        let main = program.menus.iter().find(|menu| menu.name == "main").unwrap();
        assert!(matches!(&main.items[0].kind, ItemKind::Action { submenu: Some(target), .. } if target == "sub"));
        assert!(matches!(&program.menus[1].items[0].kind, ItemKind::Header { .. }));

        fs::write(dir.join("broken.qui"), "menu main\n  action open \"Open\" to=missing\n").unwrap();
        let errors = compile_file(dir.join("broken.qui")).unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("unknown menu `missing`")));
    }

    #[test]
    fn parses_choices_multi_and_input_styles() {
        let dir = temp_dir();
        fs::write(
            dir.join("ui.qui"),
            "menu main\n  input a \"A\"\n  textarea b \"B\" style=bordered\n  input n \"N\" style=none\n  choice c \"C\" options=\"One,Two,Three\" value=2\n  multi m \"M\" options=\"X,Y,Z\" value=\"0,2\"\n",
        )
        .unwrap();
        let program = compile_file(dir.join("ui.qui")).unwrap();
        let items = &program.menus[0].items;
        assert!(matches!(&items[0].kind, ItemKind::Input { style: InputStyle::Underlined, .. }));
        assert!(matches!(&items[1].kind, ItemKind::Input { style: InputStyle::Bordered, multiline: true, .. }));
        assert!(matches!(&items[2].kind, ItemKind::Input { style: InputStyle::None, .. }));
        assert!(matches!(&items[3].kind, ItemKind::Choice { value: 2, options, .. } if options.len() == 3));
        assert!(matches!(&items[4].kind, ItemKind::Multi { mask: 0b101, options, .. } if options.len() == 3));

        fs::write(
            dir.join("picker.qui"),
            "menu main\n  time alarm \"Alarm\" value=\"07:30\"\n  date birthday \"Birthday\" value=\"1990-06-15\"\n  color accent \"Accent\" value=\"#3a7bd5\"\n",
        )
        .unwrap();
        let picker_program = compile_file(dir.join("picker.qui")).unwrap();
        assert_eq!(picker_program.menus[0].items[0].kind.picker_field_count(), Some(2));
        assert_eq!(picker_program.menus[0].items[1].kind.picker_field_count(), Some(3));
        assert_eq!(picker_program.menus[0].items[2].kind.picker_field_count(), Some(3));

        fs::write(dir.join("bad.qui"), "menu main\n  input a \"A\" style=round\n  choice c \"C\" options=\"One,Two\" value=5\n  multi m \"M\" options=\"X,Y\" value=\"2\"\n").unwrap();
        let errors = compile_file(dir.join("bad.qui")).unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("underlined, bordered, or none")));
        assert!(errors.iter().any(|e| e.message.contains("choice value")));
        assert!(errors.iter().any(|e| e.message.contains("multi value")));
    }

    #[test]
    fn validates_max_length() {
        let dir = temp_dir();
        fs::write(dir.join("ok.qui"), "menu main\n  input a \"A\" value=\"abc\" max-length=5\n").unwrap();
        let program = compile_file(dir.join("ok.qui")).unwrap();
        assert!(matches!(&program.menus[0].items[0].kind, ItemKind::Input { max_length: 5, .. }));

        fs::write(dir.join("bad.qui"), "menu main\n  input a \"A\" value=\"abcdef\" max-length=5\n  input b \"B\" max-length=0\n").unwrap();
        let errors = compile_file(dir.join("bad.qui")).unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("longer than max-length")));
        assert!(errors.iter().any(|e| e.message.contains("max-length must be a positive integer")));
    }

    #[test]
    fn substitutes_version_variable() {
        let dir = temp_dir();
        fs::write(dir.join("v.qui"), "menu main\n  label v \"Version $version\"\n  action a \"Release $version\"\n").unwrap();
        let program = compile_file_with_version(dir.join("v.qui"), "9.8.7").unwrap();
        assert!(matches!(&program.menus[0].items[0].kind, ItemKind::Label { text } if text == "Version 9.8.7"));
        assert!(matches!(&program.menus[0].items[1].kind, ItemKind::Action { label, .. } if label == "Release 9.8.7"));
    }

    #[test]
    fn parses_progress_time_date_color() {
        let dir = temp_dir();
        fs::write(
            dir.join("extra.qui"),
            "menu main\n  progress battery \"Battery\" min=0 max=100 value=78 unit=\"%\"\n  time alarm \"Alarm\" value=\"07:30\"\n  date birthday \"Birthday\" value=\"1990-06-15\"\n  color accent \"Accent\" value=\"#3a7bd5\"\n",
        )
        .unwrap();
        let program = compile_file(dir.join("extra.qui")).unwrap();
        let items = &program.menus[0].items;
        assert!(matches!(&items[0].kind, ItemKind::Progress { value, unit, .. } if *value == 78.0 && unit == "%"));
        assert!(matches!(&items[1].kind, ItemKind::Time { hour: 7, minute: 30, .. }));
        assert!(matches!(&items[2].kind, ItemKind::Date { year: 1990, month: 6, day: 15, .. }));
        assert!(matches!(&items[3].kind, ItemKind::Color { red: 58, green: 123, blue: 213, .. }));

        fs::write(
            dir.join("bad-extra.qui"),
            "menu main\n  progress battery \"Battery\" min=10 max=5\n  time alarm \"Alarm\" value=\"24:00\"\n  date birthday \"Birthday\" value=\"2000-02-30\"\n  color accent \"Accent\" value=\"#xyz\"\n",
        )
        .unwrap();
        let errors = compile_file(dir.join("bad-extra.qui")).unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("progress min")));
        assert!(errors.iter().any(|e| e.message.contains("time value")));
        assert!(errors.iter().any(|e| e.message.contains("date value")));
        assert!(errors.iter().any(|e| e.message.contains("color value")));
    }

    #[test]
    fn rejects_invalid_declaration_and_cycle() {
        let dir = temp_dir();
        fs::write(dir.join("a.qui"), "include b.qui\nmenu main\n  action quit \"Quit\"\n").unwrap();
        fs::write(dir.join("b.qui"), "include a.qui\n").unwrap();
        let errors = compile_file(dir.join("a.qui")).unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("cycle")));
    }
}
