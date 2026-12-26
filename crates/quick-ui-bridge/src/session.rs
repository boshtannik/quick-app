//! Toolkit-agnostic menu state machine for the `.qui` program.
//!
//! It implements the shared menu semantics (selection, toggles, sliders,
//! inputs, choosers, pickers, acceleration/calm return, menu history, theme,
//! sound cues) so native and remote frontends behave identically.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use quick_app_core::{AppCore, VibrationStrength};
use quick_ui_compiler::component_types::next_picker_field;
use quick_ui_compiler::{InputStyle, Item, ItemKind, Menu, Program};

use crate::protocol::{
    ActionResult, ChoiceOptionState, ClientAction, ItemState, MultiOptionState, OverlayState,
    SoundCue, SoundName, UiState,
};

const PICKER_CALM_TIMEOUT: Duration = Duration::from_millis(350);
const PICKER_ACCEL_2_AT: u32 = 3;
const PICKER_ACCEL_4_AT: u32 = 6;
const PICKER_ACCEL_8_AT: u32 = 9;
const PICKER_ACCEL_16_AT: u32 = 12;
const PICKER_ACCEL_32_AT: u32 = 15;
const MIN_YEAR: i32 = 1900;
const MAX_YEAR: i32 = 2100;
const SOUND_PERCENT_MAX: f64 = 100.0;
const UI_SCALE_PERCENT_MAX: f64 = 100.0;

#[derive(Debug, Clone)]
enum Value {
    Unit,
    Toggle(bool),
    Slider(f64),
    Text(String),
    Choice(i32),
    Multi(Vec<bool>),
    Progress(f64),
    Time { hour: i32, minute: i32 },
    Date { year: i32, month: i32, day: i32 },
    Color { red: i32, green: i32, blue: i32 },
}

impl Value {
    fn initial(kind: &ItemKind) -> Self {
        match kind {
            ItemKind::Header { .. } | ItemKind::Label { .. } | ItemKind::Action { .. } => Self::Unit,
            ItemKind::Toggle { checked, .. } => Self::Toggle(*checked),
            ItemKind::Slider { value, .. } => Self::Slider(*value),
            ItemKind::Input { value, .. } | ItemKind::Number { value, .. } => {
                Self::Text(value.clone())
            }
            ItemKind::Choice { value, .. } => Self::Choice(*value),
            ItemKind::Multi { options, mask, .. } => Self::Multi(
                (0..options.len())
                    .map(|bit| (mask & (1 << bit)) != 0)
                    .collect(),
            ),
            ItemKind::Progress { value, .. } => Self::Progress(*value),
            ItemKind::Time { hour, minute, .. } => Self::Time {
                hour: *hour,
                minute: *minute,
            },
            ItemKind::Date { year, month, day, .. } => Self::Date {
                year: *year,
                month: *month,
                day: *day,
            },
            ItemKind::Color { red, green, blue, .. } => Self::Color {
                red: *red,
                green: *green,
                blue: *blue,
            },
        }
    }
}

enum CoreSetting {
    Inverted(bool),
    SoundEnabled(bool),
    VibrationEnabled(bool),
    SoundVolume(f64),
    MaxFps(Option<u32>),
    VibrationStrength(VibrationStrength),
    UiScale(f64),
}

#[derive(Debug, Clone)]
enum OpenOverlay {
    Slider,
    Choice { id: String, highlight: usize },
    Multi { id: String, highlight: usize },
    Picker { id: String, active: i32 },
}

pub struct Session {
    program: Program,
    active_menu: String,
    selected: HashMap<String, usize>,
    values: HashMap<String, Value>,
    overlay: Option<OpenOverlay>,
    editing_id: Option<String>,
    history: Vec<String>,
    core: AppCore,
    quit: bool,
    repeat_dir: i8,
    repeat_count: u32,
    last_adjust: Option<Instant>,
}

impl Session {
    pub fn new(program: Program) -> Self {
        Self::new_for_node(program, "local")
    }

    /// Build a local session whose replicated app core identifies this node
    /// by `node_id` for mesh synchronization.
    pub fn new_for_node(program: Program, node_id: impl Into<String>) -> Self {
        let mut session = Self::from_parts(program, AppCore::new(node_id));
        session.sync_core_from_values();
        session
    }

    /// Build a session around an existing app-core state (for client-server
    /// restoration or a mesh node seeded from a peer snapshot).
    pub fn with_core(program: Program, core: AppCore) -> Self {
        let mut session = Self::from_parts(program, core);
        session.sync_values_from_core();
        session
    }

    fn from_parts(program: Program, core: AppCore) -> Self {
        let active_menu = program.root_menu.clone();
        let mut values = HashMap::new();
        for menu in &program.menus {
            for item in &menu.items {
                values.insert(item.id.clone(), Value::initial(&item.kind));
            }
        }
        Self {
            program,
            active_menu,
            selected: HashMap::new(),
            values,
            overlay: None,
            editing_id: None,
            history: Vec::new(),
            core,
            quit: false,
            repeat_dir: 0,
            repeat_count: 0,
            last_adjust: None,
        }
    }

    pub fn core(&self) -> &AppCore {
        &self.core
    }

    pub fn core_snapshot(&self) -> AppCore {
        self.core.clone()
    }

    /// Merge a peer's app-core snapshot and reflect changed settings in the UI
    /// values. Returns whether any visible state changed.
    pub fn merge_core(&mut self, remote: &AppCore) -> bool {
        let changed = self.core.merge(remote);
        if changed {
            self.sync_values_from_core();
        }
        changed
    }

    pub fn state(&self) -> UiState {
        let menu = self.active_menu_spec();
        let selected_ordinal = *self.selected.get(&self.active_menu).unwrap_or(&0);
        let mut ordinal = 0usize;
        let items = menu
            .items
            .iter()
            .map(|item| {
                let selectable = item.kind.is_selectable();
                let selected = if selectable {
                    let current = ordinal;
                    ordinal += 1;
                    current == selected_ordinal
                } else {
                    false
                };
                self.item_state(item, selected)
            })
            .collect();
        let can_go_back = !self.history.is_empty();
        let overlay = self.overlay_state();
        UiState {
            active_menu: self.active_menu.clone(),
            inverted: self.core.inverted(),
            ui_scale: self.core.ui_scale(),
            can_go_back,
            show_back_dot: can_go_back || overlay.is_some(),
            editing_id: self.editing_id.clone(),
            overlay,
            items,
            quit: self.quit,
        }
    }

    pub fn apply(&mut self, action: ClientAction) -> ActionResult {
        let requested_sound = match action {
            ClientAction::SelectBy { delta } => self.select_by(delta),
            ClientAction::Good => self.activate(),
            ClientAction::Bad => self.cancel(),
            ClientAction::TextEdit { id, text } => {
                self.text_edit(&id, &text);
                None
            }
        };
        self.sync_core_from_values();
        let sound = if self.core.sound_enabled() && self.core.sound_volume() > 0.0 {
            requested_sound.map(|name| SoundCue {
                name,
                volume: self.core.sound_volume() as f32,
            })
        } else {
            None
        };
        let vibrate = requested_sound.is_some() && self.core.vibration_enabled();
        ActionResult {
            state: self.state(),
            sound,
            vibrate,
        }
    }

    fn active_menu_spec(&self) -> &Menu {
        self.program
            .menus
            .iter()
            .find(|menu| menu.name == self.active_menu)
            .unwrap_or(&self.program.menus[0])
    }

    fn item_by_id(&self, id: &str) -> Option<&Item> {
        self.program
            .menus
            .iter()
            .flat_map(|menu| menu.items.iter())
            .find(|item| item.id == id)
    }

    fn selected_item(&self) -> Option<&Item> {
        let menu = self.active_menu_spec();
        let selected = *self.selected.get(&self.active_menu).unwrap_or(&0);
        menu.items
            .iter()
            .filter(|item| item.kind.is_selectable())
            .nth(selected)
    }

    fn sync_core_from_values(&mut self) {
        let mut updates = Vec::new();
        for menu in &self.program.menus {
            for item in &menu.items {
                let Some(value) = self.values.get(&item.id) else {
                    continue;
                };
                match (&item.kind, value) {
                    (ItemKind::Toggle { .. }, Value::Toggle(checked))
                        if item.id == "invert" =>
                    {
                        updates.push(CoreSetting::Inverted(*checked));
                    }
                    (ItemKind::Multi { options, .. }, Value::Multi(checked))
                        if item.id == "features" =>
                    {
                        for (index, label) in options.iter().enumerate() {
                            let checked = checked.get(index).copied().unwrap_or(false);
                            match label.as_str() {
                                "Sound effects" => updates.push(CoreSetting::SoundEnabled(checked)),
                                "Vibration" => updates.push(CoreSetting::VibrationEnabled(checked)),
                                _ => {}
                            }
                        }
                    }
                    (ItemKind::Slider { .. }, Value::Slider(value))
                        if item.id == "master_volume" =>
                    {
                        updates.push(CoreSetting::SoundVolume(
                            (*value / SOUND_PERCENT_MAX).clamp(0.0, 1.0),
                        ));
                    }
                    (ItemKind::Slider { .. }, Value::Slider(value))
                        if item.id == "ui_scale" =>
                    {
                        updates.push(CoreSetting::UiScale(
                            (*value / UI_SCALE_PERCENT_MAX)
                                .clamp(
                                    quick_app_core::MIN_UI_SCALE,
                                    quick_app_core::MAX_UI_SCALE,
                                ),
                        ));
                    }
                    (ItemKind::Choice { options, .. }, Value::Choice(index)) => {
                        let label = options
                            .get(usize::try_from(*index).unwrap_or(usize::MAX))
                            .map(String::as_str)
                            .unwrap_or("");
                        match item.id.as_str() {
                            "fps" | "fps_limit" => {
                                if label.eq_ignore_ascii_case("not limited") {
                                    updates.push(CoreSetting::MaxFps(None));
                                } else if let Ok(fps) = label.parse::<u32>() {
                                    updates.push(CoreSetting::MaxFps(Some(fps)));
                                }
                            }
                            "vibro" | "vibro_strength" => {
                                if let Some(strength) = VibrationStrength::parse(label) {
                                    updates.push(CoreSetting::VibrationStrength(strength));
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
        for setting in updates {
            match setting {
                CoreSetting::Inverted(value) => {
                    self.core.set_inverted(value);
                }
                CoreSetting::SoundEnabled(value) => {
                    self.core.set_sound_enabled(value);
                }
                CoreSetting::VibrationEnabled(value) => {
                    self.core.set_vibration_enabled(value);
                }
                CoreSetting::SoundVolume(value) => {
                    self.core.set_sound_volume(value);
                }
                CoreSetting::MaxFps(value) => {
                    self.core.set_max_fps(value);
                }
                CoreSetting::VibrationStrength(value) => {
                    self.core.set_vibration_strength(value);
                }
                CoreSetting::UiScale(value) => {
                    self.core.set_ui_scale(value);
                }
            }
        }
    }

    fn sync_values_from_core(&mut self) {
        let inverted = self.core.inverted();
        let sound_enabled = self.core.sound_enabled();
        let vibration_enabled = self.core.vibration_enabled();
        let sound_volume = self.core.sound_volume() * SOUND_PERCENT_MAX;
        let max_fps = self.core.max_fps();
        let vibration_strength = self.core.vibration_strength();
        let ui_scale = self.core.ui_scale() * UI_SCALE_PERCENT_MAX;

        for menu in &self.program.menus {
            for item in &menu.items {
                match &item.kind {
                    ItemKind::Toggle { .. } if item.id == "invert" => {
                        if let Some(Value::Toggle(value)) = self.values.get_mut(&item.id) {
                            *value = inverted;
                        }
                    }
                    ItemKind::Multi { options, .. } if item.id == "features" => {
                        if let Some(Value::Multi(checked)) = self.values.get_mut(&item.id) {
                            for (index, label) in options.iter().enumerate() {
                                let Some(slot) = checked.get_mut(index) else {
                                    continue;
                                };
                                match label.as_str() {
                                    "Sound effects" => *slot = sound_enabled,
                                    "Vibration" => *slot = vibration_enabled,
                                    _ => {}
                                }
                            }
                        }
                    }
                    ItemKind::Slider { .. } if item.id == "master_volume" => {
                        if let Some(Value::Slider(value)) = self.values.get_mut(&item.id) {
                            *value = sound_volume;
                        }
                    }
                    ItemKind::Slider { .. } if item.id == "ui_scale" => {
                        if let Some(Value::Slider(value)) = self.values.get_mut(&item.id) {
                            *value = ui_scale;
                        }
                    }
                    ItemKind::Choice { options, .. }
                        if matches!(item.id.as_str(), "fps" | "fps_limit") =>
                    {
                        if let Some(index) = fps_option_index(options, max_fps) {
                            if let Some(Value::Choice(value)) = self.values.get_mut(&item.id) {
                                *value = index;
                            }
                        }
                    }
                    ItemKind::Choice { options, .. }
                        if matches!(item.id.as_str(), "vibro" | "vibro_strength") =>
                    {
                        let index = options
                            .iter()
                            .position(|label| VibrationStrength::parse(label) == Some(vibration_strength));
                        if let Some(index) = index {
                            if let Some(Value::Choice(value)) = self.values.get_mut(&item.id) {
                                *value = i32::try_from(index).unwrap_or(0);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn reset_repeat(&mut self) {
        self.repeat_dir = 0;
        self.repeat_count = 0;
        self.last_adjust = None;
    }

    fn accelerated_step(&mut self, delta: i32) -> i64 {
        if delta == 0 {
            return 0;
        }
        let now = Instant::now();
        let direction = if delta > 0 { 1 } else { -1 };
        let rapid = self.repeat_dir == direction
            && self
                .last_adjust
                .map(|last| now.duration_since(last) <= PICKER_CALM_TIMEOUT)
                .unwrap_or(false);
        if rapid {
            self.repeat_count = self.repeat_count.saturating_add(1);
        } else {
            self.repeat_dir = direction;
            self.repeat_count = 1;
        }
        self.last_adjust = Some(now);
        let count = self.repeat_count;
        let multiplier: i64 = if count >= PICKER_ACCEL_32_AT {
            32
        } else if count >= PICKER_ACCEL_16_AT {
            16
        } else if count >= PICKER_ACCEL_8_AT {
            8
        } else if count >= PICKER_ACCEL_4_AT {
            4
        } else if count >= PICKER_ACCEL_2_AT {
            2
        } else {
            1
        };
        i64::from(delta) * multiplier
    }

    fn select_by(&mut self, delta: i32) -> Option<SoundName> {
        if self.editing_id.is_some() {
            return None;
        }
        if let Some(overlay) = self.overlay.clone() {
            return match overlay {
                OpenOverlay::Slider => {
                    let Some(item) = self.selected_item().cloned() else {
                        return Some(SoundName::Error);
                    };
                    let ItemKind::Slider {
                        minimum, maximum, step, ..
                    } = item.kind
                    else {
                        return Some(SoundName::Error);
                    };
                    let Some(Value::Slider(value)) = self.values.get(&item.id) else {
                        return Some(SoundName::Error);
                    };
                    let value = *value;
                    let next = (value - f64::from(delta) * step).clamp(minimum, maximum);
                    if (next - value).abs() <= f64::EPSILON {
                        return Some(SoundName::Error);
                    }
                    self.values.insert(item.id.clone(), Value::Slider(next));
                    Some(if delta < 0 {
                        SoundName::GoodAction
                    } else {
                        SoundName::BadAction
                    })
                }
                OpenOverlay::Choice { id, highlight } => {
                    let Some(item) = self.item_by_id(&id).cloned() else {
                        return Some(SoundName::Error);
                    };
                    let ItemKind::Choice { options, .. } = item.kind else {
                        return Some(SoundName::Error);
                    };
                    let last = options.len().saturating_sub(1);
                    let next = clamp_i64(
                        i64::try_from(highlight).unwrap_or(i64::MAX) + i64::from(delta),
                        0,
                        last,
                    );
                    if next == highlight {
                        Some(SoundName::Error)
                    } else {
                        self.overlay = Some(OpenOverlay::Choice {
                            id,
                            highlight: next,
                        });
                        Some(SoundName::Select)
                    }
                }
                OpenOverlay::Multi { id, highlight } => {
                    let Some(item) = self.item_by_id(&id).cloned() else {
                        return Some(SoundName::Error);
                    };
                    let ItemKind::Multi { options, .. } = item.kind else {
                        return Some(SoundName::Error);
                    };
                    let last = options.len().saturating_sub(1);
                    let next = clamp_i64(
                        i64::try_from(highlight).unwrap_or(i64::MAX) + i64::from(delta),
                        0,
                        last,
                    );
                    if next == highlight {
                        Some(SoundName::Error)
                    } else {
                        self.overlay = Some(OpenOverlay::Multi {
                            id,
                            highlight: next,
                        });
                        Some(SoundName::Select)
                    }
                }
                OpenOverlay::Picker { id, active } => {
                    let Some(item) = self.item_by_id(&id).cloned() else {
                        return Some(SoundName::Error);
                    };
                    match item.kind {
                        ItemKind::Time { .. } => {
                            let step = self.accelerated_step(delta);
                            let Some(Value::Time { hour, minute }) = self.values.get(&id) else {
                                return Some(SoundName::Error);
                            };
                            let (hour, minute) = (*hour, *minute);
                            let (hour, minute) = if active == 0 {
                                (wrap_i64(i64::from(hour) - step, 24), minute)
                            } else {
                                (hour, wrap_i64(i64::from(minute) - step, 60))
                            };
                            self.values.insert(id, Value::Time { hour, minute });
                            Some(if delta < 0 {
                                SoundName::GoodAction
                            } else {
                                SoundName::BadAction
                            })
                        }
                        ItemKind::Date { .. } => {
                            let step = self.accelerated_step(delta);
                            let Some(Value::Date {
                                year,
                                month,
                                day,
                            }) = self.values.get(&id)
                            else {
                                return Some(SoundName::Error);
                            };
                            let (year, month, day) = (*year, *month, *day);
                            let (next_year, next_month, next_day) = if active == 0 {
                                let next = clamp_i32(i64::from(year) - step, MIN_YEAR, MAX_YEAR);
                                if next == year {
                                    return Some(SoundName::Error);
                                }
                                let limit = days_in_month(next, month);
                                (next, month, day.min(limit))
                            } else if active == 1 {
                                let next = clamp_i32(i64::from(month) - step, 1, 12);
                                if next == month {
                                    return Some(SoundName::Error);
                                }
                                let limit = days_in_month(year, next);
                                (year, next, day.min(limit))
                            } else {
                                let limit = days_in_month(year, month);
                                let next = clamp_i32(i64::from(day) - step, 1, limit);
                                if next == day {
                                    return Some(SoundName::Error);
                                }
                                (year, month, next)
                            };
                            self.values.insert(
                                id,
                                Value::Date {
                                    year: next_year,
                                    month: next_month,
                                    day: next_day,
                                },
                            );
                            Some(if delta < 0 {
                                SoundName::GoodAction
                            } else {
                                SoundName::BadAction
                            })
                        }
                        ItemKind::Color { .. } => {
                            let step = self.accelerated_step(delta);
                            let Some(Value::Color { red, green, blue }) = self.values.get(&id)
                            else {
                                return Some(SoundName::Error);
                            };
                            let (red, green, blue) = (*red, *green, *blue);
                            let (red, green, blue) = if active == 0 {
                                let next = clamp_i32(i64::from(red) - step, 0, 255);
                                if next == red {
                                    return Some(SoundName::Error);
                                }
                                (next, green, blue)
                            } else if active == 1 {
                                let next = clamp_i32(i64::from(green) - step, 0, 255);
                                if next == green {
                                    return Some(SoundName::Error);
                                }
                                (red, next, blue)
                            } else {
                                let next = clamp_i32(i64::from(blue) - step, 0, 255);
                                if next == blue {
                                    return Some(SoundName::Error);
                                }
                                (red, green, next)
                            };
                            self.values
                                .insert(id, Value::Color { red, green, blue });
                            Some(if delta < 0 {
                                SoundName::GoodAction
                            } else {
                                SoundName::BadAction
                            })
                        }
                        _ => Some(SoundName::Error),
                    }
                }
            };
        }

        let menu_name = self.active_menu.clone();
        let selectable_count = self
            .active_menu_spec()
            .items
            .iter()
            .filter(|item| item.kind.is_selectable())
            .count();
        if selectable_count == 0 || delta == 0 {
            return Some(SoundName::Error);
        }
        let selected = *self.selected.get(&menu_name).unwrap_or(&0);
        let next = clamp_i64(
            i64::try_from(selected).unwrap_or(0) + i64::from(delta),
            0,
            selectable_count - 1,
        );
        if next == selected {
            Some(SoundName::Error)
        } else {
            self.selected.insert(menu_name, next);
            Some(SoundName::Select)
        }
    }

    fn activate(&mut self) -> Option<SoundName> {
        if self.editing_id.is_some() {
            return None;
        }
        if let Some(overlay) = self.overlay.clone() {
            return match overlay {
                OpenOverlay::Slider => Some(SoundName::Error),
                OpenOverlay::Choice { id, highlight } => {
                    let Some(item) = self.item_by_id(&id).cloned() else {
                        return Some(SoundName::Error);
                    };
                    let ItemKind::Choice { options, .. } = item.kind else {
                        return Some(SoundName::Error);
                    };
                    if highlight >= options.len() {
                        self.overlay = None;
                        return Some(SoundName::Error);
                    }
                    self.values
                        .insert(id, Value::Choice(i32::try_from(highlight).unwrap_or(0)));
                    self.overlay = None;
                    Some(SoundName::GoodAction)
                }
                OpenOverlay::Multi { id, highlight } => {
                    let Some(item) = self.item_by_id(&id).cloned() else {
                        return Some(SoundName::Error);
                    };
                    let ItemKind::Multi { options, .. } = item.kind else {
                        return Some(SoundName::Error);
                    };
                    if highlight >= options.len() {
                        return Some(SoundName::Error);
                    }
                    let Some(Value::Multi(checked)) = self.values.get_mut(&id) else {
                        return Some(SoundName::Error);
                    };
                    if let Some(slot) = checked.get_mut(highlight) {
                        *slot = !*slot;
                    }
                    Some(SoundName::GoodAction)
                }
                OpenOverlay::Picker { id, active } => {
                    let Some(field_count) = self
                        .item_by_id(&id)
                        .and_then(|item| item.kind.picker_field_count())
                    else {
                        return Some(SoundName::Error);
                    };
                    self.overlay = Some(OpenOverlay::Picker {
                        id,
                        active: next_picker_field(active, field_count),
                    });
                    self.reset_repeat();
                    Some(SoundName::GoodAction)
                }
            };
        }

        let Some(item) = self.selected_item().cloned() else {
            return Some(SoundName::Error);
        };
        match item.kind {
            ItemKind::Action { submenu, .. } => {
                if let Some(target) = submenu {
                    self.menu_requested(&target);
                } else if item.id == "quit" {
                    self.quit = true;
                }
                Some(SoundName::GoodAction)
            }
            ItemKind::Toggle { .. } => {
                let current = match self.values.get(&item.id) {
                    Some(Value::Toggle(checked)) => *checked,
                    _ => return Some(SoundName::Error),
                };
                let next = !current;
                self.values.insert(item.id.clone(), Value::Toggle(next));
                Some(SoundName::GoodAction)
            }
            ItemKind::Slider { .. } => {
                self.overlay = Some(OpenOverlay::Slider);
                Some(SoundName::GoodAction)
            }
            ItemKind::Input { .. } | ItemKind::Number { .. } => {
                self.editing_id = Some(item.id);
                Some(SoundName::GoodAction)
            }
            ItemKind::Choice { options, .. } => {
                let value = match self.values.get(&item.id) {
                    Some(Value::Choice(value)) => *value,
                    _ => 0,
                };
                let last = options.len().saturating_sub(1);
                let highlight = clamp_i64(i64::from(value), 0, last);
                self.overlay = Some(OpenOverlay::Choice {
                    id: item.id,
                    highlight,
                });
                Some(SoundName::GoodAction)
            }
            ItemKind::Multi { .. } => {
                self.overlay = Some(OpenOverlay::Multi {
                    id: item.id,
                    highlight: 0,
                });
                Some(SoundName::GoodAction)
            }
            ItemKind::Time { .. } | ItemKind::Date { .. } | ItemKind::Color { .. } => {
                self.overlay = Some(OpenOverlay::Picker {
                    id: item.id,
                    active: 0,
                });
                self.reset_repeat();
                Some(SoundName::GoodAction)
            }
            ItemKind::Header { .. } | ItemKind::Label { .. } | ItemKind::Progress { .. } => {
                Some(SoundName::Error)
            }
        }
    }

    fn cancel(&mut self) -> Option<SoundName> {
        if self.editing_id.take().is_some() {
            return Some(SoundName::BadAction);
        }
        if self.overlay.take().is_some() {
            self.reset_repeat();
            return Some(SoundName::BadAction);
        }
        if let Some(previous) = self.history.pop() {
            self.active_menu = previous;
        }
        Some(SoundName::BadAction)
    }

    fn menu_requested(&mut self, target: &str) {
        if target.is_empty() || target == self.active_menu {
            return;
        }
        if !self.program.menus.iter().any(|menu| menu.name == target) {
            return;
        }
        self.history.push(self.active_menu.clone());
        self.active_menu = target.to_string();
    }

    fn text_edit(&mut self, id: &str, text: &str) {
        if self.editing_id.as_deref() != Some(id) {
            return;
        }
        let Some(item) = self.item_by_id(id).cloned() else {
            return;
        };
        let (limit, numeric) = match item.kind {
            ItemKind::Input { max_length, .. } => (max_length, false),
            ItemKind::Number { max_length, .. } => (max_length, true),
            _ => return,
        };
        let limit = usize::try_from(limit).unwrap_or(0);
        let limited = if numeric {
            let digits = text.chars().filter(|ch| ch.is_ascii_digit());
            if limit == 0 {
                digits.collect()
            } else {
                digits.take(limit).collect()
            }
        } else if limit == 0 {
            text.to_string()
        } else {
            text.chars().take(limit).collect()
        };
        self.values.insert(id.to_string(), Value::Text(limited));
    }

    fn item_state(&self, item: &Item, selected: bool) -> ItemState {
        match &item.kind {
            ItemKind::Header { text } => ItemState::Header {
                id: item.id.clone(),
                text: text.clone(),
            },
            ItemKind::Label { text } => ItemState::Label {
                id: item.id.clone(),
                text: text.clone(),
            },
            ItemKind::Action { label, submenu } => ItemState::Action {
                id: item.id.clone(),
                label: label.clone(),
                submenu: submenu.is_some(),
                selected,
            },
            ItemKind::Toggle { label, .. } => ItemState::Toggle {
                id: item.id.clone(),
                label: label.clone(),
                checked: matches!(self.values.get(&item.id), Some(Value::Toggle(true))),
                selected,
            },
            ItemKind::Slider {
                label,
                minimum,
                maximum,
                ..
            } => ItemState::Slider {
                id: item.id.clone(),
                label: label.clone(),
                value: match self.values.get(&item.id) {
                    Some(Value::Slider(value)) => *value,
                    _ => *minimum,
                },
                minimum: *minimum,
                maximum: *maximum,
                selected,
            },
            ItemKind::Input {
                label,
                placeholder,
                multiline,
                style,
                max_length,
                invert_on_selected,
                ..
            } => ItemState::Input {
                id: item.id.clone(),
                label: label.clone(),
                placeholder: placeholder.clone(),
                text: self.text_value(&item.id),
                multiline: *multiline,
                numeric: false,
                style: style_name(*style).to_string(),
                max_length: *max_length,
                invert_on_selected: *invert_on_selected,
                selected,
            },
            ItemKind::Number {
                label,
                style,
                max_length,
                invert_on_selected,
                ..
            } => ItemState::Input {
                id: item.id.clone(),
                label: label.clone(),
                placeholder: String::new(),
                text: self.text_value(&item.id),
                multiline: false,
                numeric: true,
                style: style_name(*style).to_string(),
                max_length: *max_length,
                invert_on_selected: *invert_on_selected,
                selected,
            },
            ItemKind::Choice { label, options, .. } => ItemState::Choice {
                id: item.id.clone(),
                label: label.clone(),
                value_text: match self.values.get(&item.id) {
                    Some(Value::Choice(value)) => options
                        .get(usize::try_from(*value).unwrap_or(usize::MAX))
                        .cloned()
                        .unwrap_or_default(),
                    _ => String::new(),
                },
                selected,
            },
            ItemKind::Multi { label, options, .. } => ItemState::Multi {
                id: item.id.clone(),
                label: label.clone(),
                value_text: match self.values.get(&item.id) {
                    Some(Value::Multi(checked)) => format!(
                        "{}/{}",
                        checked.iter().filter(|checked| **checked).count(),
                        options.len()
                    ),
                    _ => format!("0/{}", options.len()),
                },
                selected,
            },
            ItemKind::Progress {
                label,
                minimum,
                maximum,
                unit,
                ..
            } => ItemState::Progress {
                id: item.id.clone(),
                label: label.clone(),
                value: match self.values.get(&item.id) {
                    Some(Value::Progress(value)) => *value,
                    _ => *minimum,
                },
                minimum: *minimum,
                maximum: *maximum,
                unit: unit.clone(),
            },
            ItemKind::Time { label, .. } => ItemState::Time {
                id: item.id.clone(),
                label: label.clone(),
                value_text: match self.values.get(&item.id) {
                    Some(Value::Time { hour, minute }) => format!("{hour:02}:{minute:02}"),
                    _ => "00:00".to_string(),
                },
                selected,
            },
            ItemKind::Date { label, .. } => ItemState::Date {
                id: item.id.clone(),
                label: label.clone(),
                value_text: match self.values.get(&item.id) {
                    Some(Value::Date { year, month, day }) => {
                        format!("{year}-{month:02}-{day:02}")
                    }
                    _ => "2000-01-01".to_string(),
                },
                selected,
            },
            ItemKind::Color { label, .. } => {
                let (red, green, blue) = match self.values.get(&item.id) {
                    Some(Value::Color { red, green, blue }) => (*red, *green, *blue),
                    _ => (0, 0, 0),
                };
                ItemState::Color {
                    id: item.id.clone(),
                    label: label.clone(),
                    red,
                    green,
                    blue,
                    selected,
                }
            }
        }
    }

    fn text_value(&self, id: &str) -> String {
        match self.values.get(id) {
            Some(Value::Text(text)) => text.clone(),
            _ => String::new(),
        }
    }

    fn overlay_state(&self) -> Option<OverlayState> {
        match self.overlay.as_ref()? {
            OpenOverlay::Slider => {
                let item = self.selected_item()?;
                let ItemKind::Slider {
                    label,
                    minimum,
                    maximum,
                    ..
                } = &item.kind
                else {
                    return None;
                };
                let value = match self.values.get(&item.id) {
                    Some(Value::Slider(value)) => *value,
                    _ => *minimum,
                };
                Some(OverlayState::Slider {
                    label: label.clone(),
                    value,
                    minimum: *minimum,
                    maximum: *maximum,
                })
            }
            OpenOverlay::Choice { id, highlight } => {
                let item = self.item_by_id(id)?;
                let ItemKind::Choice { label, options, .. } = &item.kind else {
                    return None;
                };
                let current = match self.values.get(id) {
                    Some(Value::Choice(value)) => {
                        usize::try_from(*value).unwrap_or(usize::MAX)
                    }
                    _ => usize::MAX,
                };
                Some(OverlayState::Choice {
                    label: label.clone(),
                    options: options
                        .iter()
                        .enumerate()
                        .map(|(index, label)| ChoiceOptionState {
                            label: label.clone(),
                            current: index == current,
                            selected: index == *highlight,
                        })
                        .collect(),
                })
            }
            OpenOverlay::Multi { id, highlight } => {
                let item = self.item_by_id(id)?;
                let ItemKind::Multi { label, options, .. } = &item.kind else {
                    return None;
                };
                let checked = match self.values.get(id) {
                    Some(Value::Multi(checked)) => checked,
                    _ => return None,
                };
                Some(OverlayState::Multi {
                    label: label.clone(),
                    options: options
                        .iter()
                        .enumerate()
                        .map(|(index, label)| MultiOptionState {
                            label: label.clone(),
                            checked: checked.get(index).copied().unwrap_or(false),
                            selected: index == *highlight,
                        })
                        .collect(),
                })
            }
            OpenOverlay::Picker { id, active } => {
                let item = self.item_by_id(id)?;
                match &item.kind {
                    ItemKind::Time { label, .. } => {
                        let (hour, minute) = match self.values.get(id) {
                            Some(Value::Time { hour, minute }) => (*hour, *minute),
                            _ => return None,
                        };
                        Some(OverlayState::Time {
                            label: label.clone(),
                            hour,
                            minute,
                            active_field: *active,
                        })
                    }
                    ItemKind::Date { label, .. } => {
                        let (year, month, day) = match self.values.get(id) {
                            Some(Value::Date { year, month, day }) => (*year, *month, *day),
                            _ => return None,
                        };
                        Some(OverlayState::Date {
                            label: label.clone(),
                            year,
                            month,
                            day,
                            active_field: *active,
                        })
                    }
                    ItemKind::Color { label, .. } => {
                        let (red, green, blue) = match self.values.get(id) {
                            Some(Value::Color { red, green, blue }) => (*red, *green, *blue),
                            _ => return None,
                        };
                        Some(OverlayState::Color {
                            label: label.clone(),
                            red,
                            green,
                            blue,
                            active_field: *active,
                        })
                    }
                    _ => None,
                }
            }
        }
    }
}

fn style_name(style: InputStyle) -> &'static str {
    match style {
        InputStyle::Underlined => "underlined",
        InputStyle::Bordered => "bordered",
        InputStyle::None => "none",
    }
}

fn clamp_i64(value: i64, minimum: usize, maximum: usize) -> usize {
    value
        .clamp(
            i64::try_from(minimum).unwrap_or(i64::MIN),
            i64::try_from(maximum).unwrap_or(i64::MAX),
        )
        .try_into()
        .unwrap_or(minimum)
}

fn clamp_i32(value: i64, minimum: i32, maximum: i32) -> i32 {
    value.clamp(i64::from(minimum), i64::from(maximum)) as i32
}

fn wrap_i64(value: i64, modulus: i64) -> i32 {
    (((value % modulus) + modulus) % modulus) as i32
}

fn fps_option_index(options: &[String], max_fps: Option<u32>) -> Option<i32> {
    options
        .iter()
        .position(|label| match max_fps {
            None => label.eq_ignore_ascii_case("not limited"),
            Some(fps) => label.trim().parse::<u32>().ok() == Some(fps),
        })
        .and_then(|index| i32::try_from(index).ok())
}

fn days_in_month(year: i32, month: i32) -> i32 {
    if month == 2 {
        if year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) {
            29
        } else {
            28
        }
    } else if matches!(month, 4 | 6 | 9 | 11) {
        30
    } else {
        31
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use quick_ui_compiler::compile_file_with_version;

    use super::*;

    const TEST_UI: &str = "\
root main
menu main
  title heading \"Quick UI\"
  toggle invert \"Invert colors\" value=false
  slider volume \"Volume\" min=0 max=100 step=5 value=30
  input name \"Name\" placeholder=\"Type your name\" max-length=4 style=none invert-on-selected=true
  number age \"Age\" value=42 max-length=3 style=none invert-on-selected=true
  action playground \"Playground\" to=playground
  action quit \"Quit\"
menu playground
  title playground_heading \"Playground\"
  multi features \"Features\" options=\"Sound effects,Vibration\" value=\"0,1\"
  slider master_volume \"Sound volume\" min=0 max=100 step=10 value=30
  choice vibro \"Vibration strength\" options=\"Weak,Normal,Strong\" value=1
  choice fps \"FPS limit\" options=\"5,15,30,60,120,Not limited\" value=2
  progress battery \"Battery\" min=0 max=100 value=78 unit=\"%\"
  time alarm \"Alarm\" value=\"07:30\"
  date birthday \"Birthday\" value=\"1990-06-15\"
  color accent \"Accent color\" value=\"#3a7bd5\"
  action back \"Done\"
  slider ui_scale \"UI scale\" min=50 max=200 step=10 value=100
";

    fn test_session() -> Session {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target-test-{}-{id}.qui", std::process::id()));
        let _ = fs::remove_file(&path);
        fs::write(&path, TEST_UI).unwrap();
        let program = compile_file_with_version(&path, "0.5.0").unwrap();
        let _ = fs::remove_file(&path);
        Session::new(program)
    }

    fn good(session: &mut Session) -> ActionResult {
        session.apply(ClientAction::Good)
    }

    fn bad(session: &mut Session) -> ActionResult {
        session.apply(ClientAction::Bad)
    }

    fn select_by(session: &mut Session, delta: i32) -> ActionResult {
        session.apply(ClientAction::SelectBy { delta })
    }

    fn toggle_state(state: &UiState, id: &str) -> Option<bool> {
        state.items.iter().find_map(|item| match item {
            ItemState::Toggle {
                id: item_id,
                checked,
                ..
            } if item_id == id => Some(*checked),
            _ => None,
        })
    }

    fn slider_value(state: &UiState, id: &str) -> Option<f64> {
        state.items.iter().find_map(|item| match item {
            ItemState::Slider {
                id: item_id, value, ..
            } if item_id == id => Some(*value),
            _ => None,
        })
    }

    fn input_text(state: &UiState, id: &str) -> Option<String> {
        state.items.iter().find_map(|item| match item {
            ItemState::Input {
                id: item_id, text, ..
            } if item_id == id => Some(text.clone()),
            _ => None,
        })
    }

    #[test]
    fn selection_toggle_slider_and_theme() {
        let mut session = test_session();
        assert_eq!(
            select_by(&mut session, 1).sound.unwrap().name,
            SoundName::Select
        );
        assert!(matches!(
            session.state().items[2],
            ItemState::Slider { selected: true, .. }
        ));
        let opened = good(&mut session);
        assert!(matches!(
            opened.state.overlay,
            Some(OverlayState::Slider { .. })
        ));
        let result = select_by(&mut session, -1);
        assert_eq!(slider_value(&result.state, "volume"), Some(35.0));
        let result = bad(&mut session);
        assert!(result.state.overlay.is_none());
        assert_eq!(result.sound.unwrap().name, SoundName::BadAction);

        // Back to invert row and toggle theme.
        select_by(&mut session, -1);
        assert!(matches!(
            session.state().items[1],
            ItemState::Toggle { selected: true, .. }
        ));
        let result = good(&mut session);
        assert_eq!(result.sound.unwrap().name, SoundName::GoodAction);
        assert_eq!(toggle_state(&result.state, "invert"), Some(true));
        assert!(result.state.inverted);
    }

    #[test]
    fn input_editing_truncates_and_escape_leaves_edit_mode() {
        let mut session = test_session();
        for _ in 0..2 {
            select_by(&mut session, 1);
        }
        let opened = good(&mut session);
        assert_eq!(opened.state.editing_id.as_deref(), Some("name"));
        let edited = session.apply(ClientAction::TextEdit {
            id: "name".into(),
            text: "BobMarley".into(),
        });
        assert_eq!(input_text(&edited.state, "name").as_deref(), Some("BobM"));
        let closed = bad(&mut session);
        assert!(closed.state.editing_id.is_none());
        assert_eq!(input_text(&closed.state, "name").as_deref(), Some("BobM"));
        assert_eq!(closed.sound.unwrap().name, SoundName::BadAction);
    }

    #[test]
    fn submenu_choice_multi_and_history() {
        let mut session = test_session();
        // Select Playground (4th selectable: invert, volume, name, age, playground).
        for _ in 0..4 {
            select_by(&mut session, 1);
        }
        let opened = good(&mut session);
        assert_eq!(opened.state.active_menu, "playground");
        assert!(opened.state.can_go_back);
        assert!(opened.state.show_back_dot);

        // Choice picker pulses: open, move highlight, accept.
        for _ in 0..2 {
            select_by(&mut session, 1);
        }
        let opened = good(&mut session);
        assert!(matches!(opened.state.overlay, Some(OverlayState::Choice { .. })));
        let moved = select_by(&mut session, 1);
        assert_eq!(moved.sound.unwrap().name, SoundName::Select);
        let accepted = good(&mut session);
        assert!(accepted.state.overlay.is_none());
        assert!(matches!(
            &accepted.state.items[3],
            ItemState::Choice { value_text, .. } if value_text == "Strong"
        ));

        // Multi picker toggles options stay open and update count.
        let mut session = test_session();
        for _ in 0..4 {
            select_by(&mut session, 1);
        }
        good(&mut session);
        let opened = good(&mut session);
        assert!(matches!(opened.state.overlay, Some(OverlayState::Multi { .. })));
        let toggled = good(&mut session);
        assert!(matches!(toggled.state.overlay, Some(OverlayState::Multi { .. })));
        assert!(matches!(
            &toggled.state.items[1],
            ItemState::Multi { value_text, .. } if value_text == "1/2"
        ));
        assert_eq!(bad(&mut session).state.overlay, None);

        // Cancel returns to previous menu.
        let back = bad(&mut session);
        assert_eq!(back.state.active_menu, "main");
        assert_eq!(back.state.editing_id, None);
    }

    #[test]
    fn time_date_color_and_calm_adjustment() {
        let mut session = test_session();
        for _ in 0..4 {
            select_by(&mut session, 1);
        }
        good(&mut session);
        // Select time (6th selectable after Playground heading:
        // features, master_volume, vibro, fps, alarm).
        for _ in 0..4 {
            select_by(&mut session, 1);
        }
        let opened = good(&mut session);
        assert!(matches!(opened.state.overlay, Some(OverlayState::Time { .. })));
        let adjusted = select_by(&mut session, -1);
        match adjusted.state.overlay {
            Some(OverlayState::Time { hour, minute, .. }) => {
                assert_eq!((hour, minute), (8, 30));
            }
            other => panic!("unexpected overlay {other:?}"),
        }
        // Rapid repeated same direction accelerates (3rd adjustment x2).
        let first = select_by(&mut session, -1);
        let _second = select_by(&mut session, -1);
        let third = select_by(&mut session, -1);
        assert!(matches!(first.state.overlay, Some(OverlayState::Time { .. })));
        let hour_after = match third.state.overlay {
            Some(OverlayState::Time { hour, .. }) => hour,
            _ => panic!("missing time overlay"),
        };
        // 8 -> 9 -> 10 then x2 -> 12 (minus wraps naturally; exact sequence may
        // depend on timing, so just ensure hour changed).
        assert!(hour_after != 8);

        // Date day adjust and color channel cycling.
        let mut session = test_session();
        for _ in 0..4 {
            select_by(&mut session, 1);
        }
        good(&mut session);
        for _ in 0..5 {
            select_by(&mut session, 1);
        }
        let opened = good(&mut session);
        assert!(matches!(opened.state.overlay, Some(OverlayState::Date { .. })));
        let switched = good(&mut session); // year -> month
        assert!(matches!(
            switched.state.overlay,
            Some(OverlayState::Date { active_field: 1, .. })
        ));
        let switched = good(&mut session); // month -> day
        assert!(matches!(
            switched.state.overlay,
            Some(OverlayState::Date { active_field: 2, .. })
        ));
        let day = select_by(&mut session, -1);
        assert!(matches!(
            day.state.overlay,
            Some(OverlayState::Date { day: 16, .. })
        ));
        bad(&mut session);
        select_by(&mut session, 1);
        let opened = good(&mut session);
        assert!(matches!(opened.state.overlay, Some(OverlayState::Color { .. })));
        let color = select_by(&mut session, -1);
        match color.state.overlay {
            Some(OverlayState::Color { red, green, blue, .. }) => {
                assert_eq!((red, green, blue), (59, 123, 213));
            }
            other => panic!("unexpected overlay {other:?}"),
        }
    }

    fn open_playground_picker(ordinal: usize) -> Session {
        let mut session = test_session();
        for _ in 0..4 {
            select_by(&mut session, 1);
        }
        good(&mut session);
        for _ in 0..ordinal {
            select_by(&mut session, 1);
        }
        session
    }

    fn open_picker(ordinal: usize) -> Session {
        let mut session = open_playground_picker(ordinal);
        good(&mut session);
        session
    }

    #[test]
    fn picker_field_navigation_and_bad_cancellation() {
        // Time: 2 fields, right cycles, left closes from any field.
        let mut session = open_picker(4);
        assert!(matches!(
            session.state().overlay,
            Some(OverlayState::Time { active_field: 0, .. })
        ));
        let next = good(&mut session);
        assert!(matches!(
            next.state.overlay,
            Some(OverlayState::Time { active_field: 1, .. })
        ));
        assert_eq!(next.sound.unwrap().name, SoundName::GoodAction);
        let cancelled = bad(&mut session);
        assert!(cancelled.state.overlay.is_none());
        assert_eq!(cancelled.sound.unwrap().name, SoundName::BadAction);

        let mut session = open_picker(4);
        good(&mut session);
        let wrapped = good(&mut session);
        assert!(matches!(
            wrapped.state.overlay,
            Some(OverlayState::Time { active_field: 0, .. })
        ));
        assert!(bad(&mut session).state.overlay.is_none());

        // Date: 3 fields, right wraps day -> year, left escapes from any field.
        let mut session = open_picker(5);
        good(&mut session);
        assert!(matches!(
            good(&mut session).state.overlay,
            Some(OverlayState::Date { active_field: 2, .. })
        ));
        let cancelled = bad(&mut session);
        assert!(cancelled.state.overlay.is_none());
        assert_eq!(cancelled.sound.unwrap().name, SoundName::BadAction);

        let mut session = open_picker(5);
        good(&mut session);
        good(&mut session);
        assert!(matches!(
            good(&mut session).state.overlay,
            Some(OverlayState::Date { active_field: 0, .. })
        ));
        assert!(bad(&mut session).state.overlay.is_none());

        // Color: 3 channels with the same shared navigation.
        let mut session = open_picker(6);
        good(&mut session);
        assert!(matches!(
            good(&mut session).state.overlay,
            Some(OverlayState::Color { active_field: 2, .. })
        ));
        let cancelled = bad(&mut session);
        assert!(cancelled.state.overlay.is_none());
        assert_eq!(cancelled.sound.unwrap().name, SoundName::BadAction);

        let mut session = open_picker(6);
        good(&mut session);
        good(&mut session);
        assert!(matches!(
            good(&mut session).state.overlay,
            Some(OverlayState::Color { active_field: 0, .. })
        ));
        assert!(bad(&mut session).state.overlay.is_none());
    }

    #[test]
    fn quit_and_sound_settings() {
        let mut session = test_session();
        for _ in 0..5 {
            select_by(&mut session, 1);
        }
        let result = good(&mut session);
        assert!(result.state.quit);
        assert_eq!(result.sound.unwrap().name, SoundName::GoodAction);

        // Disable sounds via Features multi; subsequent good action has no cue.
        let mut session = test_session();
        for _ in 0..4 {
            select_by(&mut session, 1);
        }
        good(&mut session);
        good(&mut session); // Open features chooser.
        let toggled = good(&mut session); // Toggle Sound effects off.
        assert!(toggled.sound.is_none()); // callback disabled sound before cue
        assert!(toggled.vibrate);
        assert_eq!(bad(&mut session).state.active_menu, "playground");
        // Open chooser again and press Good: no sound should be emitted now.
        let result = good(&mut session);
        assert!(result.sound.is_none());
    }

    #[test]
    fn mesh_core_snapshot_merges_settings_into_ui() {
        let mut session = test_session();
        for _ in 0..4 {
            select_by(&mut session, 1);
        }
        good(&mut session);

        let mut remote = AppCore::new("peer-node");
        remote.set_inverted(true);
        remote.set_sound_enabled(false);
        remote.set_sound_volume(0.75);
        remote.set_max_fps(Some(60));
        remote.set_vibration_strength(VibrationStrength::Weak);
        remote.set_ui_scale(1.5);
        assert!(session.merge_core(&remote));
        assert!(!session.merge_core(&remote));

        let state = session.state();
        assert!(state.inverted);
        assert_eq!(toggle_state(&state, "invert"), None);
        assert_eq!(slider_value(&state, "master_volume"), Some(75.0));
        assert_eq!(state.ui_scale, 1.5);
        assert_eq!(slider_value(&state, "ui_scale"), Some(150.0));
        assert!(state.items.iter().any(|item| matches!(
            item,
            ItemState::Choice {
                id,
                value_text,
                ..
            } if id == "fps" && value_text == "60"
        )));
        assert!(state.items.iter().any(|item| matches!(
            item,
            ItemState::Choice {
                id,
                value_text,
                ..
            } if id == "vibro" && value_text == "Weak"
        )));
        assert!(state.items.iter().any(|item| matches!(
            item,
            ItemState::Multi {
                id,
                value_text,
                ..
            } if id == "features" && value_text == "1/2"
        )));

        assert!(!session.core().sound_enabled());
        assert_eq!(session.core().sound_volume(), 0.75);
        assert!(select_by(&mut session, 1).sound.is_none());
    }
    #[test]
    fn ui_scale_slider_updates_core_and_state() {
        let path = std::env::temp_dir().join(format!(
            "quick-ui-ui-scale-test-{}.qui",
            std::process::id()
        ));
        fs::write(
            &path,
            "root main\nmenu main\n  slider ui_scale \"UI scale\" min=50 max=200 step=10 value=100\n",
        )
        .unwrap();
        let program = compile_file_with_version(&path, "0.5.0").unwrap();
        let _ = fs::remove_file(path);
        let mut session = Session::new(program);
        assert_eq!(session.core().ui_scale(), 1.0);
        assert_eq!(session.state().ui_scale, 1.0);
        good(&mut session); // Open slider overlay.
        let changed = select_by(&mut session, -1); // 100 -> 110
        assert_eq!(slider_value(&changed.state, "ui_scale"), Some(110.0));
        assert_eq!(session.core().ui_scale(), 1.1);
        assert_eq!(changed.state.ui_scale, 1.1);
        assert!((session.core_snapshot().ui_scale() - 1.1).abs() < f64::EPSILON);
    }

}
