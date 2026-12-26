//! Shared JSON protocol between the bridge core and the HTML client.

use serde::{Deserialize, Serialize};

/// Procedural sound identifiers played by the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundName {
    Select,
    GoodAction,
    BadAction,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SoundCue {
    pub name: SoundName,
    pub volume: f32,
}

/// Normalized input actions sent by any frontend adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ClientAction {
    SelectBy { delta: i32 },
    Good,
    Bad,
    TextEdit { id: String, text: String },
}

fn default_ui_scale() -> f64 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiState {
    pub active_menu: String,
    pub inverted: bool,
    /// Replicated UI scale multiplier (1.0 = 100%). Frontends that support
    /// scaled layouts apply it; others may ignore it.
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f64,
    pub can_go_back: bool,
    pub show_back_dot: bool,
    pub editing_id: Option<String>,
    pub overlay: Option<OverlayState>,
    pub items: Vec<ItemState>,
    pub quit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ItemState {
    Header {
        id: String,
        text: String,
    },
    Label {
        id: String,
        text: String,
    },
    Action {
        id: String,
        label: String,
        submenu: bool,
        selected: bool,
    },
    Toggle {
        id: String,
        label: String,
        checked: bool,
        selected: bool,
    },
    Slider {
        id: String,
        label: String,
        value: f64,
        minimum: f64,
        maximum: f64,
        selected: bool,
    },
    Input {
        id: String,
        label: String,
        placeholder: String,
        text: String,
        multiline: bool,
        numeric: bool,
        style: String,
        max_length: i32,
        invert_on_selected: bool,
        selected: bool,
    },
    Choice {
        id: String,
        label: String,
        value_text: String,
        selected: bool,
    },
    Multi {
        id: String,
        label: String,
        value_text: String,
        selected: bool,
    },
    Progress {
        id: String,
        label: String,
        value: f64,
        minimum: f64,
        maximum: f64,
        unit: String,
    },
    Time {
        id: String,
        label: String,
        value_text: String,
        selected: bool,
    },
    Date {
        id: String,
        label: String,
        value_text: String,
        selected: bool,
    },
    Color {
        id: String,
        label: String,
        red: i32,
        green: i32,
        blue: i32,
        selected: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OverlayState {
    Slider {
        label: String,
        value: f64,
        minimum: f64,
        maximum: f64,
    },
    Choice {
        label: String,
        options: Vec<ChoiceOptionState>,
    },
    Multi {
        label: String,
        options: Vec<MultiOptionState>,
    },
    Time {
        label: String,
        hour: i32,
        minute: i32,
        active_field: i32,
    },
    Date {
        label: String,
        year: i32,
        month: i32,
        day: i32,
        active_field: i32,
    },
    Color {
        label: String,
        red: i32,
        green: i32,
        blue: i32,
        active_field: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChoiceOptionState {
    pub label: String,
    pub current: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiOptionState {
    pub label: String,
    pub checked: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionResult {
    pub state: UiState,
    pub sound: Option<SoundCue>,
    pub vibrate: bool,
}
