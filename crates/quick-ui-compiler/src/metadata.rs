//! Extracts the component schema from the Rust doc comments on the structs in
//! `components.rs`. This keeps component definitions and documentation in one
//! place: the same metadata drives compiler validation and generated docs.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TypeKind {
    Identifier,
    Text,
    Bool,
    Float,
    PositiveInt,
    Index,
    IndexList,
    Options,
    MenuName,
    InputStyle,
    TimeOfDay,
    DateIso,
    ColorHex,
    UnitText,
    DigitText,
}

impl TypeKind {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "Identifier" => Self::Identifier,
            "Text" => Self::Text,
            "Bool" => Self::Bool,
            "Float" => Self::Float,
            "PositiveInt" => Self::PositiveInt,
            "Index" => Self::Index,
            "IndexList" => Self::IndexList,
            "Options" => Self::Options,
            "MenuName" => Self::MenuName,
            "InputStyle" => Self::InputStyle,
            "TimeOfDay" => Self::TimeOfDay,
            "DateIso" => Self::DateIso,
            "ColorHex" => Self::ColorHex,
            "UnitText" => Self::UnitText,
            "DigitText" => Self::DigitText,
            _ => return None,
        })
    }

    pub(crate) fn display_name(self) -> &'static str {
        match self {
            Self::Identifier => "identifier",
            Self::Text | Self::UnitText => "string",
            Self::Bool => "bool",
            Self::Float => "number",
            Self::PositiveInt => "positive int",
            Self::Index => "int index",
            Self::IndexList => "comma-separated indices",
            Self::Options => "comma-separated strings",
            Self::MenuName => "menu name",
            Self::InputStyle => "enum",
            Self::TimeOfDay => "HH:MM",
            Self::DateIso => "YYYY-MM-DD",
            Self::ColorHex => "#RRGGBB",
            Self::DigitText => "digit string",
        }
    }
}

#[derive(Debug)]
pub(crate) struct FieldSpec {
    pub name: String,
    pub kind: TypeKind,
    pub optional: bool,
    pub description: String,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FieldNavigationSpec {
    pub field_count: i32,
}

#[derive(Debug)]
pub(crate) struct ComponentSpec {
    pub keyword: String,
    pub summary: String,
    pub fields: Vec<FieldSpec>,
    pub accelerated_adjustment: bool,
    pub field_navigation: Option<FieldNavigationSpec>,
}

impl ComponentSpec {
    pub fn field(&self, name: &str) -> Option<&FieldSpec> {
        self.fields.iter().find(|field| field.name == name)
    }

    pub fn mandatory_fields(&self) -> impl Iterator<Item = &FieldSpec> {
        self.fields.iter().filter(|field| !field.optional)
    }

    pub fn optional_fields(&self) -> impl Iterator<Item = &FieldSpec> {
        self.fields.iter().filter(|field| field.optional)
    }

    /// Parameters accepted after the positional `<id> "label"` prefix.
    pub fn allowed_properties(&self) -> Vec<&str> {
        self.fields
            .iter()
            .filter(|field| field.name != "id" && field.name != "label" && field.name != "text")
            .map(|field| field.name.as_str())
            .collect()
    }
}

fn parse_components_source(source: &str) -> Vec<ComponentSpec> {
    let mut components = Vec::new();
    let mut pending_doc: Vec<String> = Vec::new();
    let mut current: Option<(String, String, Vec<FieldSpec>)> = None;

    for raw_line in source.lines() {
        let line = raw_line.trim();
        if let Some(doc) = line.strip_prefix("///") {
            let doc = doc.strip_prefix(' ').unwrap_or(doc).trim_end();
            pending_doc.push(doc.to_string());
            continue;
        }
        if line.starts_with("pub struct ") {
            let name = line
                .strip_prefix("pub struct ")
                .and_then(|rest| rest.split_whitespace().next())
                .unwrap_or_else(|| panic!("bad component struct line: {line}"));
            let summary = pending_doc.join(" ");
            pending_doc.clear();
            assert!(!summary.is_empty(), "component `{name}` has no doc comment");
            current = Some((name.to_string(), summary, Vec::new()));
            continue;
        }
        if line == "}" {
            if let Some((name, summary, fields)) = current.take() {
                components.push(ComponentSpec {
                    keyword: name.to_ascii_lowercase(),
                    summary,
                    fields,
                    accelerated_adjustment: false,
                    field_navigation: None,
                });
            }
            pending_doc.clear();
            continue;
        }
        if let Some((struct_name, _, fields)) = current.as_mut() {
            if line.is_empty() || line.starts_with("//") {
                continue;
            }
            let Some(rest) = line.strip_prefix("pub ") else {
                continue;
            };
            let Some((field_name, raw_type)) = rest.split_once(':') else {
                panic!("bad field line in `{struct_name}`: {line}");
            };
            let mut raw_type = raw_type.trim().trim_end_matches(',').trim();
            let optional = raw_type.starts_with("Option<") && raw_type.ends_with('>');
            if optional {
                raw_type = raw_type
                    .strip_prefix("Option<")
                    .and_then(|inner| inner.strip_suffix('>'))
                    .expect("unbalanced Option type");
            }
            let kind = TypeKind::parse(raw_type)
                .unwrap_or_else(|| panic!("unknown component field type `{raw_type}` in `{struct_name}`"));
            let description = pending_doc.join(" ");
            pending_doc.clear();
            assert!(
                !description.is_empty(),
                "field `{field_name}` in `{struct_name}` has no doc comment"
            );
            fields.push(FieldSpec {
                name: field_name.to_ascii_lowercase().replace('_', "-"),
                kind,
                optional,
                description,
            });
        }
    }
    let lines: Vec<&str> = source.lines().collect();
    for (index, raw_line) in lines.iter().enumerate() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("impl AcceleratedAdjustment for ") {
            let name = rest.split_whitespace().next().unwrap_or("");
            let keyword = name.to_ascii_lowercase();
            if let Some(component) = components.iter_mut().find(|component| component.keyword == keyword) {
                component.accelerated_adjustment = true;
            }
        }
        if let Some(rest) = line.strip_prefix("impl FieldNavigation for ") {
            let name = rest.split_whitespace().next().unwrap_or("");
            let keyword = name.to_ascii_lowercase();
            let mut field_count = None;
            for body_line in lines.iter().skip(index + 1) {
                let body_line = body_line.trim();
                if body_line.starts_with('}') {
                    break;
                }
                if let Some(value) = body_line
                    .strip_prefix("const FIELD_COUNT: i32 =")
                    .and_then(|value| value.trim().strip_suffix(';'))
                {
                    field_count = Some(
                        value
                            .parse::<i32>()
                            .unwrap_or_else(|_| panic!("invalid FIELD_COUNT for `{name}`: `{value}`")),
                    );
                }
            }
            let field_count = field_count
                .unwrap_or_else(|| panic!("`impl FieldNavigation for {name}` has no FIELD_COUNT"));
            assert!(field_count > 0, "FIELD_COUNT for `{name}` must be positive");
            let component = components
                .iter_mut()
                .find(|component| component.keyword == keyword)
                .unwrap_or_else(|| panic!("`impl FieldNavigation for {name}` has no component struct"));
            component.field_navigation = Some(FieldNavigationSpec { field_count });
        }
    }
    components
}

static COMPONENTS: OnceLock<Vec<ComponentSpec>> = OnceLock::new();

pub(crate) fn components() -> &'static [ComponentSpec] {
    COMPONENTS.get_or_init(|| parse_components_source(include_str!("components.rs")))
}

pub(crate) fn component(keyword: &str) -> Option<&'static ComponentSpec> {
    components().iter().find(|component| component.keyword == keyword)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_component_structs_and_docs() {
        let components = components();
        assert_eq!(components.len(), 14);
        let slider = component("slider").expect("slider");
        assert_eq!(slider.summary, "Numeric slider row. Good/right action enters a focused slider edit view; hold+drag up/down or Up/Down keys change the value, left/bad exits.");
        let mandatory: Vec<&str> = slider.mandatory_fields().map(|f| f.name.as_str()).collect();
        assert_eq!(mandatory, ["id", "label"]);
        let optional: Vec<&str> = slider.optional_fields().map(|f| f.name.as_str()).collect();
        assert_eq!(optional, ["min", "max", "step", "value"]);
        assert_eq!(slider.field("step").unwrap().kind, TypeKind::Float);
        assert_eq!(slider.field("step").unwrap().description, "Increment per step; default 1, must be positive.");

        let input = component("input").unwrap();
        assert!(input.field("invert-on-selected").is_some());
        assert!(input.field("max-length").is_some());

        let choice = component("choice").unwrap();
        assert_eq!(
            choice.mandatory_fields().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["id", "label", "options"]
        );
        for keyword in ["time", "date", "color"] {
            assert!(component(keyword).unwrap().accelerated_adjustment, "{keyword}");
        }
        for keyword in ["slider", "choice", "multi", "input"] {
            assert!(!component(keyword).unwrap().accelerated_adjustment, "{keyword}");
        }
        assert_eq!(component("time").unwrap().field_navigation.unwrap().field_count, 2);
        assert_eq!(component("date").unwrap().field_navigation.unwrap().field_count, 3);
        assert_eq!(component("color").unwrap().field_navigation.unwrap().field_count, 3);
        for keyword in ["slider", "choice", "multi", "input"] {
            assert!(component(keyword).unwrap().field_navigation.is_none(), "{keyword}");
        }
    }
}
