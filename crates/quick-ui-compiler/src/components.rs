//! Single source of truth for `.qui` components.
//!
//! Each `pub struct` is a component keyword (lowercased). Its doc comment is
//! the component summary, field doc comments are parameter descriptions, and
//! `Option<T>` marks optional properties. The compiler reads this source (via
//! `include_str!`) to build both validation metadata and generated docs.

use crate::component_types::*;

/// Right-aligned heading shown in a menu or submenu.
pub struct Title {
    /// Unique component id.
    pub id: Identifier,
    /// Heading text.
    pub text: Text,
}

/// Non-selectable descriptive text.
pub struct Label {
    /// Unique component id.
    pub id: Identifier,
    /// Text to display.
    pub text: Text,
}

/// Selectable menu row that runs a Rust callback or opens a submenu.
pub struct Action {
    /// Unique component id; also names the callback.
    pub id: Identifier,
    /// Row label on the left.
    pub label: Text,
    /// If present, opens this menu as a submenu and shows the submenu dot plus a back dot on the submenu.
    pub to: Option<MenuName>,
}

/// Boolean switch row showing ON/OFF on the right.
pub struct Toggle {
    /// Unique component id.
    pub id: Identifier,
    /// Row label.
    pub label: Text,
    /// Initial state; default false.
    pub value: Option<Bool>,
}

/// Numeric slider row. Good/right action enters a focused slider edit view; hold+drag up/down or Up/Down keys change the value, left/bad exits.
pub struct Slider {
    /// Unique component id.
    pub id: Identifier,
    /// Row label.
    pub label: Text,
    /// Minimum value; default 0.
    pub min: Option<Float>,
    /// Maximum value; default 100. Must be greater than min.
    pub max: Option<Float>,
    /// Increment per step; default 1, must be positive.
    pub step: Option<Float>,
    /// Initial value; default min, must be between min and max.
    pub value: Option<Float>,
}

/// Non-selectable progress bar with label, numeric value and optional unit.
pub struct Progress {
    /// Unique component id.
    pub id: Identifier,
    /// Row label.
    pub label: Text,
    /// Minimum value; default 0.
    pub min: Option<Float>,
    /// Maximum value; default 100, greater than min.
    pub max: Option<Float>,
    /// Displayed value; default min.
    pub value: Option<Float>,
    /// Suffix shown after the value, e.g. `%`; default empty.
    pub unit: Option<UnitText>,
}

/// Editable single-line text field. Selected inputs can invert colors or show their configured border/underline.
pub struct Input {
    /// Unique component id.
    pub id: Identifier,
    /// Field label above the input.
    pub label: Text,
    /// Hint shown when empty; default empty.
    pub placeholder: Option<Text>,
    /// Initial text; default empty; must not exceed max-length.
    pub value: Option<Text>,
    /// `underlined` (default), `bordered`, or `none`. Decoration is shown only when selected.
    pub style: Option<InputStyle>,
    /// Maximum character count; default 128; edits are truncated in Rust hook.
    pub max_length: Option<PositiveInt>,
    /// Invert background/text colors when selected; default false. Underscore alias `invert_on_selected` is accepted.
    pub invert_on_selected: Option<Bool>,
}

/// Editable multi-line text field with the same value flow as `input`.
pub struct Textarea {
    /// Unique component id.
    pub id: Identifier,
    /// Field label.
    pub label: Text,
    /// Hint shown when empty.
    pub placeholder: Option<Text>,
    /// Initial text; must not exceed max-length.
    pub value: Option<Text>,
    /// `underlined` (default), `bordered`, or `none`; shown when selected.
    pub style: Option<InputStyle>,
    /// Maximum character count; default 128.
    pub max_length: Option<PositiveInt>,
    /// Invert colors when selected; default false.
    pub invert_on_selected: Option<Bool>,
}

/// Single-line numeric text field; requests the Sailfish numeric keyboard.
pub struct Number {
    /// Unique component id.
    pub id: Identifier,
    /// Field label.
    pub label: Text,
    /// Initial digits only; default `0`.
    pub value: Option<DigitText>,
    /// Maximum digit count; default 128.
    pub max_length: Option<PositiveInt>,
    /// `underlined` (default), `bordered`, or `none`; shown when selected.
    pub style: Option<InputStyle>,
    /// Invert colors when selected; default false.
    pub invert_on_selected: Option<Bool>,
}

/// Single-choice picker row. Opens a focused picker overlay; right selects, left cancels. Generates a Rust enum.
pub struct Choice {
    /// Unique component id.
    pub id: Identifier,
    /// Row label.
    pub label: Text,
    /// Non-empty unique option labels.
    pub options: Options,
    /// Initial option index, zero-based; default 0.
    pub value: Option<Index>,
}

/// Multi-choice picker. Opens a toggle list; right toggles the highlighted option, left closes. Generates a Rust bool-field struct.
pub struct Multi {
    /// Unique component id.
    pub id: Identifier,
    /// Row label.
    pub label: Text,
    /// Non-empty unique option labels.
    pub options: Options,
    /// Initially checked option indices; default none.
    pub value: Option<IndexList>,
}

/// 24-hour time picker row. Opens a focused picker: Up/Down or drag adjusts the active field, Right/Good moves to the next field, Left/Bad closes the picker from any field.
pub struct Time {
    /// Unique component id.
    pub id: Identifier,
    /// Row label.
    pub label: Text,
    /// Initial 24-hour time, 00:00..23:59; default 00:00.
    pub value: Option<TimeOfDay>,
}

/// Date picker row. Opens a focused picker: Up/Down or drag adjusts year/month/day (clamped incl. leap years), Right/Good moves to the next field, Left/Bad closes the picker from any field.
pub struct Date {
    /// Unique component id.
    pub id: Identifier,
    /// Row label.
    pub label: Text,
    /// Initial date, years 1900..2100; default 2000-01-01.
    pub value: Option<DateIso>,
}

/// RGB color picker row. Opens a focused picker with swatch: Up/Down or drag adjusts R/G/B, Right/Good moves to the next channel, Left/Bad closes the picker from any channel.
pub struct Color {
    /// Unique component id.
    pub id: Identifier,
    /// Row label.
    pub label: Text,
    /// Initial hex color; default #000000.
    pub value: Option<ColorHex>,
}

impl AcceleratedAdjustment for Time {}
impl AcceleratedAdjustment for Date {}
impl AcceleratedAdjustment for Color {}

impl FieldNavigation for Time {
    const FIELD_COUNT: i32 = 2;
}

impl FieldNavigation for Date {
    const FIELD_COUNT: i32 = 3;
}

impl FieldNavigation for Color {
    const FIELD_COUNT: i32 = 3;
}
