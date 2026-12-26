//! Parser, validator, and Slint code generator for Quick UI's line-based
//! declarative menu language.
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

    fn is_bordered(self) -> bool {
        matches!(self, Self::Bordered)
    }

    fn is_underlined(self) -> bool {
        matches!(self, Self::Underlined)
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

fn slint_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn slint_float(value: f64) -> String {
    let text = format!("{value}");
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
    }
}

fn row_id(index: usize, id: &str) -> String {
    format!("row_{index}_{id}")
}

/// Generate the Slint source for the parsed program.
pub fn generate_slint(program: &Program) -> String {
    let mut out = String::new();
    out.push_str("// Generated by quick-ui-compiler. Do not edit by hand.\n\n");
    out.push_str("import { QuickUiAction, QuickUiColorPicker, QuickUiDatePicker, QuickUiHeader, QuickUiInput, QuickUiLabel, QuickUiMetrics, QuickUiProgress, QuickUiSlider, QuickUiTimePicker, QuickUiToggle } from \"@quick-ui\";\n\n");
    out.push_str("export enum QuickUiSound {\n    select,\n    good,\n    bad,\n    error,\n}\n\n");

    for menu in &program.menus {
        generate_menu_component(&mut out, menu);
        out.push('\n');
    }

    generate_root_component(&mut out, program);
    out
}

const SOUND_SELECT: &str = "QuickUiSound.select";
const SOUND_GOOD: &str = "QuickUiSound.good";
const SOUND_BAD: &str = "QuickUiSound.bad";
const SOUND_ERROR: &str = "QuickUiSound.error";

fn generate_menu_component(out: &mut String, menu: &Menu) {
    let selectable: Vec<(usize, usize, &Item)> = menu
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.kind.is_selectable())
        .enumerate()
        .map(|(ordinal, (index, item))| (ordinal, index, item))
        .collect();

    out.push_str(&format!("component QuickUiMenu_{} inherits Rectangle {{\n", menu.name));
    out.push_str("    in property <color> theme-background;\n");
    out.push_str("    in property <color> theme-foreground;\n");
    out.push_str("    in property <color> theme-selected-background;\n");
    out.push_str("    in property <color> theme-selected-foreground;\n");
    out.push_str("    in property <bool> can-go-back;\n");
    for item in &menu.items {
        match &item.kind {
            ItemKind::Toggle { checked, .. } => {
                out.push_str(&format!("    in-out property <bool> {}_checked: {};\n", item.id, if *checked { "true" } else { "false" }));
                out.push_str(&format!("    callback {}_toggled(bool);\n", item.id));
            }
            ItemKind::Slider { value, .. } => {
                out.push_str(&format!("    in-out property <float> {}_value: {};\n", item.id, slint_float(*value)));
                out.push_str(&format!("    callback {}_changed(float);\n", item.id));
            }
            ItemKind::Input { value, .. } | ItemKind::Number { value, .. } => {
                out.push_str(&format!("    in-out property <string> {}_text: {};\n", item.id, slint_string(value)));
                out.push_str(&format!("    callback {}_edited(string);\n", item.id));
            }
            ItemKind::Action { .. } => {
                out.push_str(&format!("    callback {}_triggered();\n", item.id));
            }
            ItemKind::Choice { value, .. } => {
                out.push_str(&format!("    in-out property <int> {}_value: {value};\n", item.id));
                out.push_str(&format!("    callback {}_changed(int);\n", item.id));
            }
            ItemKind::Multi { options, mask, .. } => {
                for (k, _) in options.iter().enumerate() {
                    let checked = (*mask & (1 << k)) != 0;
                    out.push_str(&format!("    in-out property <bool> {}_{k}_checked: {};\n", item.id, if checked { "true" } else { "false" }));
                }
                out.push_str(&format!("    callback {}_changed();\n", item.id));
            }
            ItemKind::Progress { value, .. } => {
                out.push_str(&format!("    in-out property <float> {}_value: {};\n", item.id, slint_float(*value)));
            }
            ItemKind::Time { hour, minute, .. } => {
                out.push_str(&format!("    in-out property <int> {}_hour: {hour};\n", item.id));
                out.push_str(&format!("    in-out property <int> {}_minute: {minute};\n", item.id));
                out.push_str(&format!("    callback {}_changed(int, int);\n", item.id));
            }
            ItemKind::Date { year, month, day, .. } => {
                out.push_str(&format!("    in-out property <int> {}_year: {year};\n", item.id));
                out.push_str(&format!("    in-out property <int> {}_month: {month};\n", item.id));
                out.push_str(&format!("    in-out property <int> {}_day: {day};\n", item.id));
                out.push_str(&format!("    callback {}_changed(int, int, int);\n", item.id));
            }
            ItemKind::Color { red, green, blue, .. } => {
                out.push_str(&format!("    in-out property <int> {}_red: {red};\n", item.id));
                out.push_str(&format!("    in-out property <int> {}_green: {green};\n", item.id));
                out.push_str(&format!("    in-out property <int> {}_blue: {blue};\n", item.id));
                out.push_str(&format!("    callback {}_changed(int, int, int);\n", item.id));
            }
            ItemKind::Header { .. } | ItemKind::Label { .. } => {}
        }
    }
    out.push_str("    callback menu-cancelled();\n");
    out.push_str("    callback menu-requested(menu: string);\n");
    out.push_str("    callback menu-limit-text(text: string, max_length: int) -> string;\n");
    out.push_str("    callback menu-sound(sound: QuickUiSound);\n\n");
    out.push_str("    property <bool> editing: false;\n");
    out.push_str("    property <bool> slider-editing: false;\n");
    out.push_str("    property <int> picker-repeat-dir: 0;\n");
    out.push_str("    property <int> picker-repeat-count: 0;\n");
    out.push_str("    property <duration> picker-last-adjust: 0ms;\n");
    for item in &menu.items {
        match item.kind {
            ItemKind::Choice { .. } | ItemKind::Multi { .. } => {
                out.push_str(&format!("    property <bool> chooser-open-{}: false;\n", item.id));
                out.push_str(&format!("    property <int> chooser-highlight-{}: 0;\n", item.id));
            }
            ItemKind::Time { .. } | ItemKind::Date { .. } | ItemKind::Color { .. } => {
                out.push_str(&format!("    property <bool> chooser-open-{}: false;\n", item.id));
                out.push_str(&format!("    property <int> chooser-field-{}: 0;\n", item.id));
            }
            _ => {}
        }
    }
    out.push_str("    in-out property <int> selected: 0;\n");
    out.push_str(&format!("    property <int> selectable-count: {};\n", selectable.len()));
    out.push_str("    background: root.theme-background;\n\n");

    // Selected row geometry helpers.
    out.push_str("    function selected-y() -> length {\n");
    if selectable.is_empty() {
        out.push_str("        return 0px;\n");
    } else {
        for (ordinal, index, item) in &selectable {
            out.push_str(&format!(
                "        if (root.selected == {ordinal}) {{ return {}.y; }}\n",
                row_id(*index, &item.id)
            ));
        }
        out.push_str("        return 0px;\n");
    }
    out.push_str("    }\n\n");
    out.push_str("    function selected-height() -> length {\n");
    if selectable.is_empty() {
        out.push_str("        return 0px;\n");
    } else {
        for (ordinal, index, item) in &selectable {
            out.push_str(&format!(
                "        if (root.selected == {ordinal}) {{ return {}.height; }}\n",
                row_id(*index, &item.id)
            ));
        }
        out.push_str("        return 0px;\n");
    }
    out.push_str("    }\n\n");

    out.push_str("    function pad2(value: int) -> string {\n        return value < 10 ? \"0\" + value : \"\" + value;\n    }\n\n");
    out.push_str("    function days-in-month(year: int, month: int) -> int {\n");
    out.push_str("        if (month == 2) {\n");
    out.push_str("            if (Math.mod(year, 400) == 0 || (Math.mod(year, 4) == 0 && Math.mod(year, 100) != 0)) { return 29; }\n");
    out.push_str("            return 28;\n        }\n");
    out.push_str("        if (month == 4 || month == 6 || month == 9 || month == 11) { return 30; }\n");
    out.push_str("        return 31;\n    }\n\n");
    out.push_str("    function picker-reset-repeat() {\n        root.picker-repeat-dir = 0;\n        root.picker-repeat-count = 0;\n        root.picker-last-adjust = 0ms;\n    }\n\n");
    out.push_str("    function picker-accelerated-step(delta: int) -> int {\n");
    out.push_str("        if (delta == 0) { return 0; }\n");
    out.push_str("        let now = animation-tick();\n");
    out.push_str("        let dir = delta > 0 ? 1 : -1;\n");
    out.push_str("        let rapid = root.picker-repeat-dir == dir && now >= root.picker-last-adjust && now - root.picker-last-adjust <= QuickUiMetrics.picker-calm-timeout;\n");
    out.push_str("        if (rapid) { root.picker-repeat-count = root.picker-repeat-count + 1; } else { root.picker-repeat-dir = dir; root.picker-repeat-count = 1; }\n");
    out.push_str("        root.picker-last-adjust = now;\n");
    out.push_str("        let count = root.picker-repeat-count;\n");
    out.push_str("        if (count >= QuickUiMetrics.picker-accel-32-at) { return delta * 32; }\n");
    out.push_str("        if (count >= QuickUiMetrics.picker-accel-16-at) { return delta * 16; }\n");
    out.push_str("        if (count >= QuickUiMetrics.picker-accel-8-at) { return delta * 8; }\n");
    out.push_str("        if (count >= QuickUiMetrics.picker-accel-4-at) { return delta * 4; }\n");
    out.push_str("        if (count >= QuickUiMetrics.picker-accel-2-at) { return delta * 2; }\n");
    out.push_str("        return delta;\n    }\n\n");
    out.push_str("    function picker-next-field(field: int, field-count: int) -> int {\n");
    out.push_str("        let count = max(1, field-count);\n");
    out.push_str("        let active = clamp(field, 0, count - 1);\n");
    out.push_str("        return active + 1 >= count ? 0 : active + 1;\n");
    out.push_str("    }\n\n");

    // Current selected value text for choice/multi/time/date/color rows.
    for item in &menu.items {
        match &item.kind {
            ItemKind::Choice { options, .. } => {
                out.push_str(&format!("    function value-text-{}() -> string {{\n", item.id));
                for (k, option) in options.iter().enumerate() {
                    out.push_str(&format!(
                        "        if (root.{}_value == {k}) {{ return {}; }}\n",
                        item.id,
                        slint_string(option)
                    ));
                }
                out.push_str("        return \"\";\n");
                out.push_str("    }\n\n");
            }
            ItemKind::Multi { options, .. } => {
                out.push_str(&format!("    function value-text-{}() -> string {{\n", item.id));
                let mut sum = String::new();
                for k in 0..options.len() {
                    if k > 0 {
                        sum.push_str(" + ");
                    }
                    sum.push_str(&format!("(root.{}_{k}_checked ? 1 : 0)", item.id));
                }
                out.push_str(&format!(
                    "        return \"\" + ({sum}) + \"/{}\";\n",
                    options.len()
                ));
                out.push_str("    }\n\n");
            }
            ItemKind::Time { .. } => {
                out.push_str(&format!("    function value-text-{}() -> string {{\n", item.id));
                out.push_str(&format!(
                    "        return pad2(root.{}_hour) + \":\" + pad2(root.{}_minute);\n",
                    item.id, item.id
                ));
                out.push_str("    }\n\n");
            }
            ItemKind::Date { .. } => {
                out.push_str(&format!("    function value-text-{}() -> string {{\n", item.id));
                out.push_str(&format!(
                    "        return \"\" + root.{}_year + \"-\" + pad2(root.{}_month) + \"-\" + pad2(root.{}_day);\n",
                    item.id, item.id, item.id
                ));
                out.push_str("    }\n\n");
            }
            _ => {}
        }
    }

    // Whether the back dot should be visible (submenu, slider edit, or chooser).
    out.push_str("    function show-back-dot() -> bool {\n");
    out.push_str("        if (root.can-go-back || root.slider-editing) { return true; }\n");
    for item in &menu.items {
        if matches!(item.kind, ItemKind::Choice { .. } | ItemKind::Multi { .. } | ItemKind::Time { .. } | ItemKind::Date { .. } | ItemKind::Color { .. }) {
            out.push_str(&format!("        if (root.chooser-open-{}) {{ return true; }}\n", item.id));
        }
    }
    out.push_str("        return false;\n");
    out.push_str("    }\n\n");

    // Close any open chooser overlay.
    out.push_str("    function close-choosers() {\n");
    for item in &menu.items {
        if matches!(item.kind, ItemKind::Choice { .. } | ItemKind::Multi { .. } | ItemKind::Time { .. } | ItemKind::Date { .. } | ItemKind::Color { .. }) {
            out.push_str(&format!("        root.chooser-open-{} = false;\n", item.id));
        }
    }
    out.push_str("        root.picker-reset-repeat();\n");
    out.push_str("    }\n\n");

    // Selection navigation / slider adjustment / chooser navigation.
    out.push_str("    function select-by(delta: int) {\n");
    out.push_str("        if (root.editing) { return; }\n");
    for item in &menu.items {
        if let ItemKind::Choice { options, .. } = &item.kind {
            let last = options.len().saturating_sub(1);
            out.push_str(&format!(
                "        if (root.chooser-open-{id}) {{\n            let next = clamp(root.chooser-highlight-{id} + delta, 0, {last});\n            if (next != root.chooser-highlight-{id}) {{\n                root.chooser-highlight-{id} = next;\n                root.menu-sound({SOUND_SELECT});\n            }} else {{\n                root.menu-sound({SOUND_ERROR});\n            }}\n            return;\n        }}\n",
                id = item.id
            ));
        }
        if let ItemKind::Multi { options, .. } = &item.kind {
            let last = options.len().saturating_sub(1);
            out.push_str(&format!(
                "        if (root.chooser-open-{id}) {{\n            let next = clamp(root.chooser-highlight-{id} + delta, 0, {last});\n            if (next != root.chooser-highlight-{id}) {{\n                root.chooser-highlight-{id} = next;\n                root.menu-sound({SOUND_SELECT});\n            }} else {{\n                root.menu-sound({SOUND_ERROR});\n            }}\n            return;\n        }}\n",
                id = item.id
            ));
        }
    }
    for item in &menu.items {
        match &item.kind {
            ItemKind::Time { .. } => {
                out.push_str(&format!(
                    "        if (root.chooser-open-{id}) {{\n            let step = root.picker-accelerated-step(delta);\n            if (root.chooser-field-{id} == 0) {{\n                let next = Math.mod(Math.mod(root.{id}_hour - step, 24) + 24, 24);\n                root.{id}_hour = next;\n                root.{id}_changed(root.{id}_hour, root.{id}_minute);\n            }} else {{\n                let next = Math.mod(Math.mod(root.{id}_minute - step, 60) + 60, 60);\n                root.{id}_minute = next;\n                root.{id}_changed(root.{id}_hour, root.{id}_minute);\n            }}\n            if (delta < 0) {{ root.menu-sound({SOUND_GOOD}); }} else {{ root.menu-sound({SOUND_BAD}); }}\n            return;\n        }}\n",
                    id = item.id
                ));
            }
            ItemKind::Date { .. } => {
                out.push_str(&format!(
                    "        if (root.chooser-open-{id}) {{\n            let step = root.picker-accelerated-step(delta);\n            if (root.chooser-field-{id} == 0) {{\n                let next = clamp(root.{id}_year - step, {MIN_YEAR}, {MAX_YEAR});\n                if (next != root.{id}_year) {{\n                    root.{id}_year = next;\n                    let limit = root.days-in-month(root.{id}_year, root.{id}_month);\n                    if (root.{id}_day > limit) {{ root.{id}_day = limit; }}\n                    root.{id}_changed(root.{id}_year, root.{id}_month, root.{id}_day);\n                    if (delta < 0) {{ root.menu-sound({SOUND_GOOD}); }} else {{ root.menu-sound({SOUND_BAD}); }}\n                }} else {{ root.menu-sound({SOUND_ERROR}); }}\n                return;\n            }}\n            if (root.chooser-field-{id} == 1) {{\n                let next = clamp(root.{id}_month - step, 1, 12);\n                if (next != root.{id}_month) {{\n                    root.{id}_month = next;\n                    let limit = root.days-in-month(root.{id}_year, root.{id}_month);\n                    if (root.{id}_day > limit) {{ root.{id}_day = limit; }}\n                    root.{id}_changed(root.{id}_year, root.{id}_month, root.{id}_day);\n                    if (delta < 0) {{ root.menu-sound({SOUND_GOOD}); }} else {{ root.menu-sound({SOUND_BAD}); }}\n                }} else {{ root.menu-sound({SOUND_ERROR}); }}\n                return;\n            }}\n            let limit = root.days-in-month(root.{id}_year, root.{id}_month);\n            let next = clamp(root.{id}_day - step, 1, limit);\n            if (next != root.{id}_day) {{\n                root.{id}_day = next;\n                root.{id}_changed(root.{id}_year, root.{id}_month, root.{id}_day);\n                if (delta < 0) {{ root.menu-sound({SOUND_GOOD}); }} else {{ root.menu-sound({SOUND_BAD}); }}\n            }} else {{ root.menu-sound({SOUND_ERROR}); }}\n            return;\n        }}\n",
                    id = item.id, MIN_YEAR = MIN_YEAR, MAX_YEAR = MAX_YEAR
                ));
            }
            ItemKind::Color { .. } => {
                out.push_str(&format!(
                    "        if (root.chooser-open-{id}) {{\n            let step = root.picker-accelerated-step(delta);\n            if (root.chooser-field-{id} == 0) {{\n                let next = clamp(root.{id}_red - step, 0, 255);\n                if (next != root.{id}_red) {{ root.{id}_red = next; root.{id}_changed(root.{id}_red, root.{id}_green, root.{id}_blue); if (delta < 0) {{ root.menu-sound({SOUND_GOOD}); }} else {{ root.menu-sound({SOUND_BAD}); }} }} else {{ root.menu-sound({SOUND_ERROR}); }}\n                return;\n            }}\n            if (root.chooser-field-{id} == 1) {{\n                let next = clamp(root.{id}_green - step, 0, 255);\n                if (next != root.{id}_green) {{ root.{id}_green = next; root.{id}_changed(root.{id}_red, root.{id}_green, root.{id}_blue); if (delta < 0) {{ root.menu-sound({SOUND_GOOD}); }} else {{ root.menu-sound({SOUND_BAD}); }} }} else {{ root.menu-sound({SOUND_ERROR}); }}\n                return;\n            }}\n            let next = clamp(root.{id}_blue - step, 0, 255);\n            if (next != root.{id}_blue) {{ root.{id}_blue = next; root.{id}_changed(root.{id}_red, root.{id}_green, root.{id}_blue); if (delta < 0) {{ root.menu-sound({SOUND_GOOD}); }} else {{ root.menu-sound({SOUND_BAD}); }} }} else {{ root.menu-sound({SOUND_ERROR}); }}\n            return;\n        }}\n",
                    id = item.id
                ));
            }
            _ => {}
        }
    }
    out.push_str("        if (root.slider-editing) {\n");
    for (ordinal, index, item) in &selectable {
        if let ItemKind::Slider { minimum, maximum, step, .. } = &item.kind {
            let _ = index;
            out.push_str(&format!(
                "            if (root.selected == {ordinal}) {{\n                let next = clamp(root.{id}_value - delta * {step}, {min}, {max});\n                if (next != root.{id}_value) {{\n                    root.{id}_value = next;\n                    root.{id}_changed(next);\n                    if (delta < 0) {{ root.menu-sound({SOUND_GOOD}); }} else {{ root.menu-sound({SOUND_BAD}); }}\n                }} else {{\n                    root.menu-sound({SOUND_ERROR});\n                }}\n                return;\n            }}\n",
                id = item.id,
                step = slint_float(*step),
                min = slint_float(*minimum),
                max = slint_float(*maximum),
            ));
        }
    }
    out.push_str(&format!("            root.menu-sound({SOUND_ERROR});\n"));
    out.push_str("            return;\n");
    out.push_str("        }\n");
    out.push_str("        if (root.selectable-count <= 0 || delta == 0) {\n");
    out.push_str(&format!("            root.menu-sound({SOUND_ERROR});\n"));
    out.push_str("            return;\n");
    out.push_str("        }\n");
    out.push_str("        let next = clamp(root.selected + delta, 0, root.selectable-count - 1);\n");
    out.push_str("        if (next != root.selected) {\n");
    out.push_str("            root.selected = next;\n");
    out.push_str(&format!("            root.menu-sound({SOUND_SELECT});\n"));
    out.push_str("        } else {\n");
    out.push_str(&format!("            root.menu-sound({SOUND_ERROR});\n"));
    out.push_str("        }\n");
    out.push_str("    }\n\n");

    // Focus helpers for text inputs.
    out.push_str("    function blur-selected-input() {\n");
    for (ordinal, index, item) in &selectable {
        if matches!(item.kind, ItemKind::Input { .. } | ItemKind::Number { .. }) {
            out.push_str(&format!(
                "        if (root.selected == {ordinal}) {{ {}.clear-focus-input(); return; }}\n",
                row_id(*index, &item.id)
            ));
        }
    }
    out.push_str("    }\n\n");

    // Activate selected row (swipe right / keyboard right).
    out.push_str("    function activate() {\n");
    out.push_str("        if (root.editing) { return; }\n");
    for item in &menu.items {
        if let ItemKind::Choice { options, .. } = &item.kind {
            let _ = options;
            out.push_str(&format!(
                "        if (root.chooser-open-{id}) {{\n            root.{id}_value = root.chooser-highlight-{id};\n            root.{id}_changed(root.{id}_value);\n            root.chooser-open-{id} = false;\n            root.menu-sound({SOUND_GOOD});\n            return;\n        }}\n",
                id = item.id
            ));
        }
        if let ItemKind::Multi { options, .. } = &item.kind {
            for k in 0..options.len() {
                out.push_str(&format!(
                    "        if (root.chooser-open-{id} && root.chooser-highlight-{id} == {k}) {{\n            root.{id}_{k}_checked = !root.{id}_{k}_checked;\n            root.{id}_changed();\n            root.menu-sound({SOUND_GOOD});\n            return;\n        }}\n",
                    id = item.id
                ));
            }
        }
    }
    for item in &menu.items {
        if let Some(field_count) = item.kind.picker_field_count() {
            out.push_str(&format!(
                "        if (root.chooser-open-{id}) {{\n            root.chooser-field-{id} = root.picker-next-field(root.chooser-field-{id}, {field_count});\n            root.picker-reset-repeat();\n            root.menu-sound({SOUND_GOOD});\n            return;\n        }}\n",
                id = item.id
            ));
        }
    }
    out.push_str("        if (root.slider-editing) {\n");
    out.push_str(&format!("            root.menu-sound({SOUND_ERROR});\n"));
    out.push_str("            return;\n");
    out.push_str("        }\n");
    for (ordinal, index, item) in &selectable {
        let rid = row_id(*index, &item.id);
        match &item.kind {
            ItemKind::Action { submenu, .. } => {
                let request = match submenu {
                    Some(target) => format!("root.menu-requested({}); ", slint_string(target)),
                    None => String::new(),
                };
                out.push_str(&format!(
                    "        if (root.selected == {ordinal}) {{ root.{}_triggered(); {request}root.menu-sound({SOUND_GOOD}); return; }}\n",
                    item.id
                ));
            }
            ItemKind::Toggle { .. } => {
                out.push_str(&format!(
                    "        if (root.selected == {ordinal}) {{\n            root.{}_checked = !root.{}_checked;\n            root.{}_toggled(root.{}_checked);\n            root.menu-sound({SOUND_GOOD});\n            return;\n        }}\n",
                    item.id, item.id, item.id, item.id
                ));
            }
            ItemKind::Slider { .. } => {
                out.push_str(&format!(
                    "        if (root.selected == {ordinal}) {{\n            root.slider-editing = true;\n            root.menu-sound({SOUND_GOOD});\n            return;\n        }}\n"
                ));
            }
            ItemKind::Input { .. } | ItemKind::Number { .. } => {
                out.push_str(&format!(
                    "        if (root.selected == {ordinal}) {{\n            root.editing = true;\n            {rid}.focus-input();\n            root.menu-sound({SOUND_GOOD});\n            return;\n        }}\n"
                ));
            }
            ItemKind::Choice { value: _, .. } => {
                out.push_str(&format!(
                    "        if (root.selected == {ordinal}) {{\n            root.chooser-open-{id} = true;\n            root.chooser-highlight-{id} = root.{id}_value;\n            root.menu-sound({SOUND_GOOD});\n            return;\n        }}\n",
                    id = item.id
                ));
            }
            ItemKind::Multi { .. } => {
                out.push_str(&format!(
                    "        if (root.selected == {ordinal}) {{\n            root.chooser-open-{id} = true;\n            root.chooser-highlight-{id} = 0;\n            root.menu-sound({SOUND_GOOD});\n            return;\n        }}\n",
                    id = item.id
                ));
            }
            ItemKind::Time { .. } | ItemKind::Date { .. } | ItemKind::Color { .. } => {
                out.push_str(&format!(
                    "        if (root.selected == {ordinal}) {{\n            root.chooser-open-{id} = true;\n            root.chooser-field-{id} = 0;\n            root.picker-reset-repeat();\n            root.menu-sound({SOUND_GOOD});\n            return;\n        }}\n",
                    id = item.id
                ));
            }
            ItemKind::Header { .. } | ItemKind::Label { .. } | ItemKind::Progress { .. } => {}
        }
    }
    out.push_str(&format!("        root.menu-sound({SOUND_ERROR});\n"));
    out.push_str("    }\n\n");

    // Cancel / swipe left / keyboard left.
    out.push_str("    function cancel() {\n");
    out.push_str("        if (root.editing) {\n");
    out.push_str("            root.blur-selected-input();\n");
    out.push_str("            root.editing = false;\n");
    out.push_str(&format!("            root.menu-sound({SOUND_BAD});\n"));
    out.push_str("            key-focus.focus();\n");
    out.push_str("            return;\n");
    out.push_str("        }\n");
    out.push_str("        if (root.slider-editing) {\n");
    out.push_str("            root.slider-editing = false;\n");
    out.push_str(&format!("            root.menu-sound({SOUND_BAD});\n"));
    out.push_str("            return;\n");
    out.push_str("        }\n");
    let chooser_condition = menu
        .items
        .iter()
        .filter(|item| matches!(item.kind, ItemKind::Choice { .. } | ItemKind::Multi { .. } | ItemKind::Time { .. } | ItemKind::Date { .. } | ItemKind::Color { .. }))
        .map(|item| format!("root.chooser-open-{}", item.id))
        .collect::<Vec<_>>()
        .join(" || ");
    if !chooser_condition.is_empty() {
        out.push_str(&format!("        if ({chooser_condition}) {{\n"));
        out.push_str("            root.close-choosers();\n");
        out.push_str(&format!("            root.menu-sound({SOUND_BAD});\n"));
        out.push_str("            return;\n");
        out.push_str("        }\n");
    }
    out.push_str(&format!("        root.menu-sound({SOUND_BAD});\n"));
    out.push_str("        root.menu-cancelled();\n");
    out.push_str("    }\n\n");

    // Content.
    out.push_str("    flick := Flickable {\n");
    out.push_str("        x: 0px;\n        y: 0px;\n        width: root.width;\n        height: root.height;\n");
    out.push_str("        interactive: false;\n");
    out.push_str("        mouse-drag-pan-enabled: false;\n");
    out.push_str("        content-width: flick.width;\n");
    out.push_str("        property <length> desired-y: max(0px, min(max(0px, content-layout.height - flick.height), root.selected-y() - (flick.height - root.selected-height()) / 2));\n");
    out.push_str("        content-y: -flick.desired-y;\n\n");
    out.push_str("        content-layout := VerticalLayout {\n");
    out.push_str("            width: flick.width;\n            padding: QuickUiMetrics.menu-padding;\n            spacing: QuickUiMetrics.row-spacing;\n\n");

    for (index, item) in menu.items.iter().enumerate() {
        let rid = row_id(index, &item.id);
        let ordinal = selectable.iter().find(|(_, item_index, _)| *item_index == index).map(|(ordinal, _, _)| *ordinal);
        match &item.kind {
            ItemKind::Header { text } => {
                out.push_str(&format!(
                    "            {rid} := QuickUiHeader {{ text: {}; foreground-color: root.theme-foreground; }}\n",
                    slint_string(text)
                ));
            }
            ItemKind::Label { text } => {
                out.push_str(&format!(
                    "            {rid} := QuickUiLabel {{ text: {}; foreground-color: root.theme-foreground; }}\n",
                    slint_string(text)
                ));
            }
            ItemKind::Action { label, submenu } => {
                let sel = format!("root.selected == {}", ordinal.unwrap());
                let has_submenu = if submenu.is_some() { "true" } else { "false" };
                out.push_str(&format!(
                    "            {rid} := QuickUiAction {{ label: {}; value-text: \"\"; has-submenu: {has_submenu}; selected: {sel}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                    slint_string(label)
                ));
            }
            ItemKind::Toggle { label, .. } => {
                let sel = format!("root.selected == {}", ordinal.unwrap());
                out.push_str(&format!(
                    "            {rid} := QuickUiToggle {{ label: {}; checked: root.{}_checked; selected: {sel}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                    slint_string(label),
                    item.id
                ));
            }
            ItemKind::Slider { label, minimum, maximum, .. } => {
                let sel = format!("root.selected == {}", ordinal.unwrap());
                out.push_str(&format!(
                    "            {rid} := QuickUiSlider {{ label: {}; value: root.{}_value; minimum: {}; maximum: {}; selected: {sel}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                    slint_string(label),
                    item.id,
                    slint_float(*minimum),
                    slint_float(*maximum)
                ));
            }
            ItemKind::Input { label, placeholder, multiline, style, max_length, invert_on_selected, .. } => {
                let sel = format!("root.selected == {}", ordinal.unwrap());
                out.push_str(&format!(
                    "            {rid} := QuickUiInput {{ label: {}; placeholder: {}; max-length: {max_length}; text <=> root.{}_text; multiline: {}; numeric: false; bordered: {}; underlined: {}; invert-on-selected: {}; selected: {sel}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; edited(text) => {{ root.{}_text = root.menu-limit-text(text, {max_length}); root.{}_edited(root.{}_text); }} escape-pressed => {{ root.cancel(); }} }}\n",
                    slint_string(label),
                    slint_string(placeholder),
                    item.id,
                    if *multiline { "true" } else { "false" },
                    if style.is_bordered() { "true" } else { "false" },
                    if style.is_underlined() { "true" } else { "false" },
                    if *invert_on_selected { "true" } else { "false" },
                    item.id,
                    item.id,
                    item.id
                ));
            }
            ItemKind::Number { label, max_length, style, invert_on_selected, .. } => {
                let sel = format!("root.selected == {}", ordinal.unwrap());
                out.push_str(&format!(
                    "            {rid} := QuickUiInput {{ label: {}; placeholder: \"\"; max-length: {max_length}; text <=> root.{}_text; multiline: false; numeric: true; bordered: {}; underlined: {}; invert-on-selected: {}; selected: {sel}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; edited(text) => {{ root.{}_text = root.menu-limit-text(text, {max_length}); root.{}_edited(root.{}_text); }} escape-pressed => {{ root.cancel(); }} }}\n",
                    slint_string(label),
                    item.id,
                    if style.is_bordered() { "true" } else { "false" },
                    if style.is_underlined() { "true" } else { "false" },
                    if *invert_on_selected { "true" } else { "false" },
                    item.id,
                    item.id,
                    item.id
                ));
            }
            ItemKind::Progress { label, minimum, maximum, unit, .. } => {
                out.push_str(&format!(
                    "            {rid} := QuickUiProgress {{ label: {}; value: root.{}_value; minimum: {}; maximum: {}; unit: {}; background-color: root.theme-background; foreground-color: root.theme-foreground; }}\n",
                    slint_string(label),
                    item.id,
                    slint_float(*minimum),
                    slint_float(*maximum),
                    slint_string(unit)
                ));
            }
            ItemKind::Choice { label, .. } | ItemKind::Multi { label, .. } | ItemKind::Time { label, .. } | ItemKind::Date { label, .. } => {
                let sel = format!("root.selected == {}", ordinal.unwrap());
                out.push_str(&format!(
                    "            {rid} := QuickUiAction {{ label: {}; value-text: root.value-text-{}(); has-submenu: true; selected: {sel}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                    slint_string(label),
                    item.id
                ));
            }
            ItemKind::Color { label, .. } => {
                let sel = format!("root.selected == {}", ordinal.unwrap());
                out.push_str(&format!(
                    "            {rid} := QuickUiAction {{ label: {}; value-text: \"\"; has-submenu: true; has-swatch: true; swatch-color: rgb(root.{id}_red, root.{id}_green, root.{id}_blue); selected: {sel}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                    slint_string(label), id = item.id
                ));
            }
        }
    }
    out.push_str("        }\n");
    out.push_str("    }\n\n");

    // Slider edit overlay: show only the active slider.
    for (ordinal, index, item) in &selectable {
        if let ItemKind::Slider { label, minimum, maximum, .. } = &item.kind {
            let _ = index;
            out.push_str(&format!(
                "    if root.slider-editing && root.selected == {ordinal} : Rectangle {{\n"
            ));
            out.push_str("        x: 0px;\n        y: 0px;\n        width: root.width;\n        height: root.height;\n");
            out.push_str("        background: root.theme-background;\n");
            out.push_str("        VerticalLayout {\n");
            out.push_str("            width: parent.width;\n            padding: QuickUiMetrics.menu-padding;\n");
            out.push_str("            padding-top: QuickUiMetrics.back-dot-inset + QuickUiMetrics.dot-size + QuickUiMetrics.row-spacing;\n");
            out.push_str("            spacing: QuickUiMetrics.row-spacing;\n");
            out.push_str(&format!(
                "            QuickUiSlider {{ label: {}; value: root.{id}_value; minimum: {min}; maximum: {max}; selected: true; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                slint_string(label),
                id = item.id,
                min = slint_float(*minimum),
                max = slint_float(*maximum),
            ));
            out.push_str("        }\n");
            out.push_str("    }\n\n");
        }
    }

    // Chooser overlays.
    for item in &menu.items {
        match &item.kind {
            ItemKind::Choice { label, options, .. } => {
                out.push_str(&format!("    if root.chooser-open-{id} : Rectangle {{\n", id = item.id));
                out.push_str("        x: 0px;\n        y: 0px;\n        width: root.width;\n        height: root.height;\n");
                out.push_str("        background: root.theme-background;\n");
                out.push_str("        VerticalLayout {\n");
                out.push_str("            width: parent.width;\n            padding: QuickUiMetrics.menu-padding;\n            spacing: QuickUiMetrics.row-spacing;\n");
                out.push_str(&format!(
                    "            QuickUiHeader {{ text: {}; foreground-color: root.theme-foreground; }}\n",
                    slint_string(label)
                ));
                for (k, option) in options.iter().enumerate() {
                    out.push_str(&format!(
                        "            QuickUiAction {{ label: {}; has-submenu: root.{id}_value == {k}; selected: root.chooser-highlight-{id} == {k}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                        slint_string(option),
                        id = item.id
                    ));
                }
                out.push_str("        }\n    }\n\n");
            }
            ItemKind::Multi { label, options, .. } => {
                out.push_str(&format!("    if root.chooser-open-{id} : Rectangle {{\n", id = item.id));
                out.push_str("        x: 0px;\n        y: 0px;\n        width: root.width;\n        height: root.height;\n");
                out.push_str("        background: root.theme-background;\n");
                out.push_str("        VerticalLayout {\n");
                out.push_str("            width: parent.width;\n            padding: QuickUiMetrics.menu-padding;\n            spacing: QuickUiMetrics.row-spacing;\n");
                out.push_str(&format!(
                    "            QuickUiHeader {{ text: {}; foreground-color: root.theme-foreground; }}\n",
                    slint_string(label)
                ));
                for (k, option) in options.iter().enumerate() {
                    out.push_str(&format!(
                        "            QuickUiToggle {{ label: {}; checked: root.{id}_{k}_checked; selected: root.chooser-highlight-{id} == {k}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                        slint_string(option),
                        id = item.id
                    ));
                }
                out.push_str("        }\n    }\n\n");
            }
            _ => {}
        }
    }

    // Time/date/color picker overlays: show only the active component.
    for item in &menu.items {
        match &item.kind {
            ItemKind::Time { label, .. } => {
                out.push_str(&format!("    if root.chooser-open-{id} : Rectangle {{\n", id = item.id));
                out.push_str("        x: 0px;\n        y: 0px;\n        width: root.width;\n        height: root.height;\n        background: root.theme-background;\n");
                out.push_str("        VerticalLayout {\n            width: parent.width;\n            padding: QuickUiMetrics.menu-padding;\n            padding-top: QuickUiMetrics.back-dot-inset + QuickUiMetrics.dot-size + QuickUiMetrics.row-spacing;\n            spacing: QuickUiMetrics.row-spacing;\n");
                out.push_str(&format!(
                    "            QuickUiTimePicker {{ label: {}; hour: root.{id}_hour; minute: root.{id}_minute; active-field: root.chooser-field-{id}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                    slint_string(label), id = item.id
                ));
                out.push_str("        }\n    }\n\n");
            }
            ItemKind::Date { label, .. } => {
                out.push_str(&format!("    if root.chooser-open-{id} : Rectangle {{\n", id = item.id));
                out.push_str("        x: 0px;\n        y: 0px;\n        width: root.width;\n        height: root.height;\n        background: root.theme-background;\n");
                out.push_str("        VerticalLayout {\n            width: parent.width;\n            padding: QuickUiMetrics.menu-padding;\n            padding-top: QuickUiMetrics.back-dot-inset + QuickUiMetrics.dot-size + QuickUiMetrics.row-spacing;\n            spacing: QuickUiMetrics.row-spacing;\n");
                out.push_str(&format!(
                    "            QuickUiDatePicker {{ label: {}; year: root.{id}_year; month: root.{id}_month; day: root.{id}_day; active-field: root.chooser-field-{id}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                    slint_string(label), id = item.id
                ));
                out.push_str("        }\n    }\n\n");
            }
            ItemKind::Color { label, .. } => {
                out.push_str(&format!("    if root.chooser-open-{id} : Rectangle {{\n", id = item.id));
                out.push_str("        x: 0px;\n        y: 0px;\n        width: root.width;\n        height: root.height;\n        background: root.theme-background;\n");
                out.push_str("        VerticalLayout {\n            width: parent.width;\n            padding: QuickUiMetrics.menu-padding;\n            padding-top: QuickUiMetrics.back-dot-inset + QuickUiMetrics.dot-size + QuickUiMetrics.row-spacing;\n            spacing: QuickUiMetrics.row-spacing;\n");
                out.push_str(&format!(
                    "            QuickUiColorPicker {{ label: {}; red: root.{id}_red; green: root.{id}_green; blue: root.{id}_blue; active-field: root.chooser-field-{id}; background-color: root.theme-background; foreground-color: root.theme-foreground; selected-background-color: root.theme-selected-background; selected-foreground-color: root.theme-selected-foreground; }}\n",
                    slint_string(label), id = item.id
                ));
                out.push_str("        }\n    }\n\n");
            }
            _ => {}
        }
    }

    // Back indicator dot in the upper-left corner on submenus/edit modes/choosers.
    out.push_str("    if root.show-back-dot() : Rectangle {\n");
    out.push_str("        x: QuickUiMetrics.back-dot-inset;\n");
    out.push_str("        y: QuickUiMetrics.back-dot-inset;\n");
    out.push_str("        width: QuickUiMetrics.dot-size;\n");
    out.push_str("        height: QuickUiMetrics.dot-size;\n");
    out.push_str("        border-radius: QuickUiMetrics.dot-radius;\n");
    out.push_str("        background: root.theme-foreground;\n");
    out.push_str("    }\n\n");

    // Keyboard focus for PC arrow navigation (and hardware keyboards).
    out.push_str("    key-focus := FocusScope {\n");
    out.push_str("        x: 0px;\n        y: 0px;\n        width: root.width;\n        height: root.height;\n");
    out.push_str("        focus-on-click: false;\n");
    out.push_str("        key-pressed(event) => {\n");
    out.push_str("            if (root.editing) { return reject; }\n");
    out.push_str("            if (event.text == Key.RightArrow || event.text == Key.Return || event.text == \"l\") { root.activate(); return accept; }\n");
    out.push_str("            if (event.text == Key.LeftArrow || event.text == Key.Escape || event.text == Key.Backspace || event.text == \"h\") { root.cancel(); return accept; }\n");
    out.push_str("            if (event.text == Key.DownArrow || event.text == \"j\") { root.select-by(1); return accept; }\n");
    out.push_str("            if (event.text == Key.UpArrow || event.text == \"k\") { root.select-by(-1); return accept; }\n");
    out.push_str("            return reject;\n");
    out.push_str("        }\n");
    out.push_str("    }\n");
    out.push_str("    init => { key-focus.focus(); }\n\n");

    // Full-screen swipe layer. Touch-only interaction; it sits above the menu.
    out.push_str("    swipe-area := TouchArea {\n");
    out.push_str("        x: 0px;\n        y: 0px;\n        width: root.width;\n        height: root.height;\n");
    out.push_str("        property <length> start-x: 0px;\n");
    out.push_str("        property <length> start-y: 0px;\n");
    out.push_str("        property <bool> tracking: false;\n");
    out.push_str("        property <bool> horizontal: false;\n");
    out.push_str("        property <bool> vertical: false;\n");
    out.push_str("        property <int> last-steps: 0;\n");
    out.push_str("        pointer-event(event) => {\n");
    out.push_str("            if (event.kind == PointerEventKind.down) {\n");
    out.push_str("                self.tracking = true;\n");
    out.push_str("                self.horizontal = false;\n");
    out.push_str("                self.vertical = false;\n");
    out.push_str("                self.last-steps = 0;\n");
    out.push_str("                self.start-x = self.mouse-x;\n");
    out.push_str("                self.start-y = self.mouse-y;\n");
    out.push_str("            } else if (event.kind == PointerEventKind.move && self.tracking) {\n");
    out.push_str("                let dx = self.mouse-x - self.start-x;\n");
    out.push_str("                let dy = self.mouse-y - self.start-y;\n");
    out.push_str("                if (!self.horizontal && !self.vertical) {\n");
    out.push_str("                    if (abs(dx) >= QuickUiMetrics.swipe-step || abs(dy) >= QuickUiMetrics.swipe-step) {\n");
    out.push_str("                        if (abs(dx) >= abs(dy)) { self.horizontal = true; } else { self.vertical = true; }\n");
    out.push_str("                    }\n");
    out.push_str("                }\n");
    out.push_str("                if (self.vertical) {\n");
    out.push_str("                    let magnitude = floor(abs(dy) / QuickUiMetrics.swipe-step);\n");
    out.push_str("                    let signed_steps = dy >= 0px ? magnitude : -magnitude;\n");
    out.push_str("                    if (signed_steps != self.last-steps) {\n");
    out.push_str("                        root.select-by(signed_steps - self.last-steps);\n");
    out.push_str("                        self.last-steps = signed_steps;\n");
    out.push_str("                    }\n");
    out.push_str("                }\n");
    out.push_str("            } else if (event.kind == PointerEventKind.up && self.tracking) {\n");
    out.push_str("                self.tracking = false;\n");
    out.push_str("                if (self.horizontal) {\n");
    out.push_str("                    let dx = self.mouse-x - self.start-x;\n");
    out.push_str("                    if (abs(dx) >= QuickUiMetrics.swipe-step) {\n");
    out.push_str("                        if (dx > 0px) { root.activate(); } else { root.cancel(); }\n");
    out.push_str("                    }\n");
    out.push_str("                }\n");
    out.push_str("            } else if (event.kind == PointerEventKind.cancel) {\n");
    out.push_str("                self.tracking = false;\n");
    out.push_str("            }\n");
    out.push_str("        }\n");
    out.push_str("    }\n");
    out.push_str("}\n");
}

fn generate_root_component(out: &mut String, program: &Program) {
    out.push_str("export component QuickUiWindow inherits Window {\n");
    out.push_str("    in-out property <color> theme-background: #000000;\n");
    out.push_str("    in-out property <color> theme-foreground: #ffffff;\n");
    out.push_str("    in-out property <color> theme-selected-background: #ffffff;\n");
    out.push_str("    in-out property <color> theme-selected-foreground: #000000;\n");
    out.push_str(&format!("    in-out property <string> active-menu: {};\n", slint_string(&program.root_menu)));
    out.push_str("    in-out property <bool> can-go-back: false;\n");
    for menu in &program.menus {
        out.push_str(&format!("    in-out property <int> menu-selected-{}: 0;\n", menu.name));
    }
    for menu in &program.menus {
        for item in &menu.items {
            match &item.kind {
                ItemKind::Toggle { checked, .. } => {
                    out.push_str(&format!("    in-out property <bool> {}_checked: {};\n", item.id, if *checked { "true" } else { "false" }));
                    out.push_str(&format!("    callback {}_toggled(bool);\n", item.id));
                }
                ItemKind::Slider { value, .. } => {
                    out.push_str(&format!("    in-out property <float> {}_value: {};\n", item.id, slint_float(*value)));
                    out.push_str(&format!("    callback {}_changed(float);\n", item.id));
                }
                ItemKind::Input { value, .. } | ItemKind::Number { value, .. } => {
                    out.push_str(&format!("    in-out property <string> {}_text: {};\n", item.id, slint_string(value)));
                    out.push_str(&format!("    callback {}_edited(string);\n", item.id));
                }
                ItemKind::Action { .. } => {
                    out.push_str(&format!("    callback {}_triggered();\n", item.id));
                }
                ItemKind::Choice { value, .. } => {
                    out.push_str(&format!("    in-out property <int> {}_value: {value};\n", item.id));
                    out.push_str(&format!("    callback {}_changed(int);\n", item.id));
                }
                ItemKind::Multi { options, mask, .. } => {
                    for (k, _) in options.iter().enumerate() {
                        let checked = (*mask & (1 << k)) != 0;
                        out.push_str(&format!("    in-out property <bool> {}_{k}_checked: {};\n", item.id, if checked { "true" } else { "false" }));
                    }
                    out.push_str(&format!("    callback {}_changed();\n", item.id));
                }
                ItemKind::Progress { value, .. } => {
                    out.push_str(&format!("    in-out property <float> {}_value: {};\n", item.id, slint_float(*value)));
                }
                ItemKind::Time { hour, minute, .. } => {
                    out.push_str(&format!("    in-out property <int> {}_hour: {hour};\n", item.id));
                    out.push_str(&format!("    in-out property <int> {}_minute: {minute};\n", item.id));
                    out.push_str(&format!("    callback {}_changed(int, int);\n", item.id));
                }
                ItemKind::Date { year, month, day, .. } => {
                    out.push_str(&format!("    in-out property <int> {}_year: {year};\n", item.id));
                    out.push_str(&format!("    in-out property <int> {}_month: {month};\n", item.id));
                    out.push_str(&format!("    in-out property <int> {}_day: {day};\n", item.id));
                    out.push_str(&format!("    callback {}_changed(int, int, int);\n", item.id));
                }
                ItemKind::Color { red, green, blue, .. } => {
                    out.push_str(&format!("    in-out property <int> {}_red: {red};\n", item.id));
                    out.push_str(&format!("    in-out property <int> {}_green: {green};\n", item.id));
                    out.push_str(&format!("    in-out property <int> {}_blue: {blue};\n", item.id));
                    out.push_str(&format!("    callback {}_changed(int, int, int);\n", item.id));
                }
                ItemKind::Header { .. } | ItemKind::Label { .. } => {}
            }
        }
    }
    out.push_str("    callback cancelled();\n");
    out.push_str("    callback menu-requested(menu: string);\n");
    out.push_str("    callback limit-text(text: string, max_length: int) -> string;\n");
    out.push_str("    callback play-sound(sound: QuickUiSound);\n\n");
    out.push_str("    background: root.theme-background;\n");
    out.push_str("    default-font-size: QuickUiMetrics.body-font-size;\n\n");

    for menu in &program.menus {
        out.push_str(&format!("    if root.active-menu == {}: QuickUiMenu_{} {{\n", slint_string(&menu.name), menu.name));
        out.push_str("        x: 0px;\n        y: 0px;\n        width: 100%;\n        height: 100%;\n");
        out.push_str("        theme-background: root.theme-background;\n");
        out.push_str("        theme-foreground: root.theme-foreground;\n");
        out.push_str("        theme-selected-background: root.theme-selected-background;\n");
        out.push_str("        theme-selected-foreground: root.theme-selected-foreground;\n");
        out.push_str("        can-go-back: root.can-go-back;\n");
        out.push_str(&format!("        selected <=> root.menu-selected-{};\n", menu.name));
        for item in &menu.items {
            match &item.kind {
                ItemKind::Toggle { .. } => {
                    out.push_str(&format!("        {}_checked <=> root.{}_checked;\n", item.id, item.id));
                    out.push_str(&format!("        {}_toggled(v) => {{ root.{}_toggled(v); }}\n", item.id, item.id));
                }
                ItemKind::Slider { .. } => {
                    out.push_str(&format!("        {}_value <=> root.{}_value;\n", item.id, item.id));
                    out.push_str(&format!("        {}_changed(v) => {{ root.{}_changed(v); }}\n", item.id, item.id));
                }
                ItemKind::Input { .. } | ItemKind::Number { .. } => {
                    out.push_str(&format!("        {}_text <=> root.{}_text;\n", item.id, item.id));
                    out.push_str(&format!("        {}_edited(v) => {{ root.{}_edited(v); }}\n", item.id, item.id));
                }
                ItemKind::Action { .. } => {
                    out.push_str(&format!("        {}_triggered => {{ root.{}_triggered(); }}\n", item.id, item.id));
                }
                ItemKind::Choice { .. } => {
                    out.push_str(&format!("        {}_value <=> root.{}_value;\n", item.id, item.id));
                    out.push_str(&format!("        {}_changed(v) => {{ root.{}_changed(v); }}\n", item.id, item.id));
                }
                ItemKind::Multi { options, .. } => {
                    for (k, _) in options.iter().enumerate() {
                        out.push_str(&format!("        {}_{k}_checked <=> root.{}_{k}_checked;\n", item.id, item.id));
                    }
                    out.push_str(&format!("        {}_changed => {{ root.{}_changed(); }}\n", item.id, item.id));
                }
                ItemKind::Progress { .. } => {
                    out.push_str(&format!("        {}_value <=> root.{}_value;\n", item.id, item.id));
                }
                ItemKind::Time { .. } => {
                    out.push_str(&format!("        {}_hour <=> root.{}_hour;\n", item.id, item.id));
                    out.push_str(&format!("        {}_minute <=> root.{}_minute;\n", item.id, item.id));
                    out.push_str(&format!("        {}_changed(h, m) => {{ root.{}_changed(h, m); }}\n", item.id, item.id));
                }
                ItemKind::Date { .. } => {
                    out.push_str(&format!("        {}_year <=> root.{}_year;\n", item.id, item.id));
                    out.push_str(&format!("        {}_month <=> root.{}_month;\n", item.id, item.id));
                    out.push_str(&format!("        {}_day <=> root.{}_day;\n", item.id, item.id));
                    out.push_str(&format!("        {}_changed(y, m, d) => {{ root.{}_changed(y, m, d); }}\n", item.id, item.id));
                }
                ItemKind::Color { .. } => {
                    out.push_str(&format!("        {}_red <=> root.{}_red;\n", item.id, item.id));
                    out.push_str(&format!("        {}_green <=> root.{}_green;\n", item.id, item.id));
                    out.push_str(&format!("        {}_blue <=> root.{}_blue;\n", item.id, item.id));
                    out.push_str(&format!("        {}_changed(r, g, b) => {{ root.{}_changed(r, g, b); }}\n", item.id, item.id));
                }
                ItemKind::Header { .. } | ItemKind::Label { .. } => {}
            }
        }
        out.push_str("        menu-cancelled => { root.cancelled(); }\n");
        out.push_str("        menu-requested(menu) => { root.menu-requested(menu); }\n");
        out.push_str("        menu-limit-text(text, max_length) => { return root.limit-text(text, max_length); }\n");
        out.push_str("        menu-sound(sound) => { root.play-sound(sound); }\n");
        out.push_str("    }\n");
    }
    out.push_str("}\n");
}


fn rust_type_name(id: &str) -> String {
    let mut name = String::new();
    for part in id.split(|ch: char| !ch.is_ascii_alphanumeric()).filter(|part| !part.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            name.extend(first.to_uppercase());
            name.extend(chars);
        }
    }
    if name.is_empty() || name.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        name.insert_str(0, "Ui");
    }
    name
}

fn rust_option_variants(options: &[String]) -> Vec<String> {
    let mut used = std::collections::HashSet::new();
    options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            let base = rust_type_name(option);
            let mut candidate = base.clone();
            let mut suffix = 1;
            while !used.insert(candidate.clone()) {
                candidate = format!("{base}{suffix}");
                suffix += 1;
            }
            if candidate.is_empty() {
                format!("Option{index}")
            } else {
                candidate
            }
        })
        .collect()
}

fn rust_field_name(label: &str) -> String {
    let mut name = String::new();
    for (index, ch) in label.chars().enumerate() {
        if ch.is_ascii_alphanumeric() {
            let lower = ch.to_ascii_lowercase();
            if index == 0 && lower.is_ascii_digit() {
                name.push('_');
            }
            name.push(lower);
        } else {
            name.push('_');
        }
    }
    while name.contains("__") {
        name = name.replace("__", "_");
    }
    let trimmed = name.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "option".to_string()
    } else {
        trimmed
    }
}

/// Generate typed Rust model definitions for choice enums and multi structs.
pub fn generate_rust_model(program: &Program) -> String {
    let mut out = String::new();
    out.push_str("// Generated by quick-ui-compiler. Do not edit by hand.\n\n");
    let mut helper_methods = String::new();
    let mut uses_time = false;
    let mut uses_date = false;
    let mut uses_color = false;
    for menu in &program.menus {
        for item in &menu.items {
            match &item.kind {
                ItemKind::Choice { options, value, .. } => {
                    let type_name = rust_type_name(&item.id);
                    let variants = rust_option_variants(options);
                    out.push_str("#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n");
                    out.push_str(&format!("pub enum {type_name} {{\n"));
                    for variant in &variants {
                        out.push_str(&format!("    {variant},\n"));
                    }
                    out.push_str("}\n");
                    out.push_str(&format!("impl {type_name} {{\n"));
                    out.push_str(&format!("    pub const INITIAL: Self = Self::{};\n", variants[*value as usize]));
                    out.push_str("    pub const fn as_value(self) -> i32 {\n        match self {\n");
                    for (k, variant) in variants.iter().enumerate() {
                        out.push_str(&format!("            Self::{variant} => {k},\n"));
                    }
                    out.push_str("        }\n    }\n");
                    out.push_str("    pub fn from_value(value: i32) -> Option<Self> {\n        match value {\n");
                    for (k, variant) in variants.iter().enumerate() {
                        out.push_str(&format!("            {k} => Some(Self::{variant}),\n"));
                    }
                    out.push_str("            _ => None,\n        }\n    }\n");
                    out.push_str("    pub const fn label(self) -> &'static str {\n        match self {\n");
                    for (variant, option) in variants.iter().zip(options.iter()) {
                        out.push_str(&format!("            Self::{variant} => {},\n", slint_string(option)));
                    }
                    out.push_str("        }\n    }\n");
                    out.push_str("}\n\n");
                    helper_methods.push_str(&format!(
                        "    pub fn set_{id}_choice(&self, value: {type_name}) {{\n        self.set_{id}_value(value.as_value());\n    }}\n    pub fn {id}_choice(&self) -> Option<{type_name}> {{\n        {type_name}::from_value(self.get_{id}_value())\n    }}\n",
                        id = item.id, type_name = type_name
                    ));
                }
                ItemKind::Multi { options, .. } => {
                    let type_name = rust_type_name(&item.id);
                    let fields: Vec<String> = options.iter().map(|option| rust_field_name(option)).collect();
                    out.push_str("#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]\n");
                    out.push_str(&format!("pub struct {type_name} {{\n"));
                    for field in &fields {
                        out.push_str(&format!("    pub {field}: bool,\n"));
                    }
                    out.push_str("}\n");
                    out.push_str(&format!("impl {type_name} {{\n"));
                    out.push_str(&format!("    pub const OPTION_LABELS: [&'static str; {}] = [", options.len()));
                    for (index, option) in options.iter().enumerate() {
                        if index > 0 {
                            out.push_str(", ");
                        }
                        out.push_str(&slint_string(option));
                    }
                    out.push_str("];\n");
                    out.push_str(&format!("    pub const fn from_flags(flags: [bool; {}]) -> Self {{\n        Self {{\n", options.len()));
                    for (index, field) in fields.iter().enumerate() {
                        out.push_str(&format!("            {field}: flags[{index}],\n"));
                    }
                    out.push_str("        }\n    }\n");
                    out.push_str(&format!("    pub const fn flags(self) -> [bool; {}] {{\n        [", options.len()));
                    for (index, field) in fields.iter().enumerate() {
                        if index > 0 {
                            out.push_str(", ");
                        }
                        out.push_str(&format!("self.{field}"));
                    }
                    out.push_str("]\n    }\n");
                    out.push_str("}\n\n");
                    let mut set_flags = String::new();
                    let mut get_flags = String::new();
                    for (index, _) in options.iter().enumerate() {
                        set_flags.push_str(&format!("        self.set_{}_{}_checked(flags[{}]);\n", item.id, index, index));
                        if index > 0 { get_flags.push_str(", "); }
                        get_flags.push_str(&format!("self.get_{}_{}_checked()", item.id, index));
                    }
                    helper_methods.push_str(&format!(
                        "    pub fn set_{id}_flags(&self, value: {type_name}) {{\n        let flags = value.flags();\n{set_flags}    }}\n    pub fn {id}_flags(&self) -> {type_name} {{\n        {type_name}::from_flags([{get_flags}])\n    }}\n",
                        id = item.id, type_name = type_name
                    ));
                }
                ItemKind::Time { .. } => {
                    uses_time = true;
                    helper_methods.push_str(&format!(
                        "    pub fn set_{id}_time(&self, value: TimeValue) {{\n        self.set_{id}_hour(value.hour);\n        self.set_{id}_minute(value.minute);\n    }}\n    pub fn {id}_time(&self) -> TimeValue {{\n        TimeValue {{ hour: self.get_{id}_hour(), minute: self.get_{id}_minute() }}\n    }}\n",
                        id = item.id
                    ));
                }
                ItemKind::Date { .. } => {
                    uses_date = true;
                    helper_methods.push_str(&format!(
                        "    pub fn set_{id}_date(&self, value: DateValue) {{\n        self.set_{id}_year(value.year);\n        self.set_{id}_month(value.month);\n        self.set_{id}_day(value.day);\n    }}\n    pub fn {id}_date(&self) -> DateValue {{\n        DateValue {{ year: self.get_{id}_year(), month: self.get_{id}_month(), day: self.get_{id}_day() }}\n    }}\n",
                        id = item.id
                    ));
                }
                ItemKind::Color { .. } => {
                    uses_color = true;
                    helper_methods.push_str(&format!(
                        "    pub fn set_{id}_color(&self, value: ColorValue) {{\n        self.set_{id}_red(value.red);\n        self.set_{id}_green(value.green);\n        self.set_{id}_blue(value.blue);\n    }}\n    pub fn {id}_color(&self) -> ColorValue {{\n        ColorValue {{ red: self.get_{id}_red(), green: self.get_{id}_green(), blue: self.get_{id}_blue() }}\n    }}\n",
                        id = item.id
                    ));
                }
                _ => {}
            }
        }
    }
    if uses_time {
        out.push_str("#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub struct TimeValue {\n    pub hour: i32,\n    pub minute: i32,\n}\n\n");
    }
    if uses_date {
        out.push_str("#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub struct DateValue {\n    pub year: i32,\n    pub month: i32,\n    pub day: i32,\n}\n\n");
    }
    if uses_color {
        out.push_str("#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub struct ColorValue {\n    pub red: i32,\n    pub green: i32,\n    pub blue: i32,\n}\n\n");
    }
    if !helper_methods.is_empty() {
        out.push_str("impl QuickUiWindow {\n");
        out.push_str(&helper_methods);
        out.push_str("}\n\n");
    }
    out.push_str("pub fn install_quick_ui_hooks(ui: &QuickUiWindow) {\n");
    out.push_str("    ui.on_limit_text(|text, max_length| {\n");
    out.push_str("        let limit = usize::try_from(max_length).unwrap_or(0);\n");
    out.push_str("        if limit == 0 { return text; }\n");
    out.push_str("        text.chars().take(limit).collect::<String>().into()\n");
    out.push_str("    });\n");
    out.push_str("}\n");
    out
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

        let model = generate_rust_model(&program);
        assert!(model.contains("pub enum C"));
        assert!(model.contains("pub struct M"));
        assert!(model.contains("pub x: bool"));
        assert!(model.contains("pub fn from_value(value: i32) -> Option<Self>"));
        assert!(model.contains("pub const fn as_value(self) -> i32"));
        let slint = generate_slint(&program);
        assert!(slint.contains("function value-text-m() -> string"));
        assert!(slint.contains("+ \"/3\""));

        fs::write(
            dir.join("picker.qui"),
            "menu main\n  time alarm \"Alarm\" value=\"07:30\"\n  date birthday \"Birthday\" value=\"1990-06-15\"\n  color accent \"Accent\" value=\"#3a7bd5\"\n",
        )
        .unwrap();
        let picker_program = compile_file(dir.join("picker.qui")).unwrap();
        assert_eq!(picker_program.menus[0].items[0].kind.picker_field_count(), Some(2));
        assert_eq!(picker_program.menus[0].items[1].kind.picker_field_count(), Some(3));
        assert_eq!(picker_program.menus[0].items[2].kind.picker_field_count(), Some(3));
        let picker_slint = generate_slint(&picker_program);
        assert!(picker_slint.contains("function picker-next-field(field: int, field-count: int) -> int"));
        assert!(!picker_slint.contains("picker-previous-field"));
        assert!(picker_slint.contains("root.picker-next-field(root.chooser-field-alarm, 2)"));
        assert!(picker_slint.contains("root.picker-next-field(root.chooser-field-birthday, 3)"));
        assert!(picker_slint.contains("root.picker-next-field(root.chooser-field-accent, 3)"));
        assert!(picker_slint.contains("root.chooser-open-alarm"));
        assert!(picker_slint.contains("root.close-choosers();"));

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
