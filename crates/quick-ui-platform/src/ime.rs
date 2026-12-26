//! Slint-free Sailfish Maliit peer D-Bus bridge.
//!
//! Maliit callbacks run on zbus's thread. They only enqueue [`ImeEvent`]s;
//! the native renderer event-loop thread dispatches them.

use std::{
    collections::{HashMap, VecDeque},
    io::Write as _,
    sync::{Arc, Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};
use zbus::{
    blocking::{connection::Builder, fdo::PropertiesProxy, Connection},
    interface,
    names::InterfaceName,
    zvariant::Value,
};

const MALIIT_BUS_NAME: &str = "org.maliit.server";
const MALIIT_ADDRESS_PATH: &str = "/org/maliit/server/address";
const MALIIT_ADDRESS_IFACE: &str = "org.maliit.Server.Address";
const MALIIT_ADDRESS_PROPERTY: &str = "address";

const SERVER_PATH: &str = "/com/meego/inputmethod/uiserver1";
const SERVER_IFACE: &str = "com.meego.inputmethod.uiserver1";
const CONTEXT_PATH: &str = "/com/meego/inputmethod/inputcontext";

const METHOD_ACTIVATE_CONTEXT: &str = "activateContext";
const METHOD_SHOW_INPUT_METHOD: &str = "showInputMethod";
const METHOD_HIDE_INPUT_METHOD: &str = "hideInputMethod";
const METHOD_APP_ORIENTATION_CHANGED: &str = "appOrientationChanged";
const METHOD_UPDATE_WIDGET_INFO: &str = "updateWidgetInformation";

const FIELD_FOCUS_STATE: &str = "focusState";
const FIELD_CONTENT_TYPE: &str = "contentType";
const FIELD_AUTO_CAPITALIZATION: &str = "autocapitalizationEnabled";
const FIELD_PREDICTION: &str = "predictionEnabled";
const FIELD_HIDDEN_TEXT: &str = "hiddenText";
const FIELD_INPUT_METHOD_HINTS: &str = "maliit-inputmethod-hints";
const FIELD_ENTER_KEY_TYPE: &str = "enterKeyType";
const FIELD_SURROUNDING_TEXT: &str = "surroundingText";
const FIELD_CURSOR_POSITION: &str = "cursorPosition";
const FIELD_ANCHOR_POSITION: &str = "anchorPosition";
const FIELD_HAS_SELECTION: &str = "hasSelection";
const FIELD_TOOLBAR_ID: &str = "toolbarId";

const FREE_TEXT_CONTENT_TYPE: i32 = 0;
const NUMBER_CONTENT_TYPE: i32 = 1;
const ENTER_KEY_DEFAULT: i32 = 0;
const GLOBAL_TOOLBAR_ID: i32 = 0;
const APP_ORIENTATION_PORTRAIT: i32 = 0;
const AUTO_CAPITALIZATION_ENABLED: bool = true;
const PREDICTION_ENABLED: bool = true;
const TEXT_VISIBLE: bool = false;
const TEXT_HIDDEN: bool = true;
const NO_SELECTION: bool = false;
const HAS_SELECTION: bool = true;
const FOCUS_CHANGED: bool = true;
const FOCUS_UNCHANGED: bool = false;

/// `Qt::ImhNone`: an ordinary, non-sensitive free-text field.
///
/// FUTO treats `QT_IMH_SENSITIVE_DATA` like a password field and
/// `QT_IMH_NO_PREDICTIVE_TEXT` as disabling prediction. Both break its
/// swipe/suggestion path, including automatic spaces between swiped words.
const IMH_NORMAL_TEXT: i32 = 0x0;
const QT_IMH_SENSITIVE_DATA: i32 = 0x2;
const QT_IMH_NO_PREDICTIVE_TEXT: i32 = 0x40;
const QT_IMH_PREFER_NUMBERS: i32 = 0x4;
const QT_IMH_DIGITS_ONLY: i32 = 0x0001_0000;

/// QEvent::Type::KeyPress.
const QT_KEY_PRESS: i32 = 6;
const QT_KEY_ESCAPE: i32 = 0x0100_0000;
const QT_KEY_TAB: i32 = 0x0100_0001;
const QT_KEY_BACKSPACE: i32 = 0x0100_0003;
const QT_KEY_ENTER: i32 = 0x0100_0004;
const QT_KEY_RETURN: i32 = 0x0100_0005;
const QT_KEY_DELETE: i32 = 0x0100_0007;
const QT_KEY_HOME: i32 = 0x0100_0010;
const QT_KEY_END: i32 = 0x0100_0011;
const QT_KEY_LEFT: i32 = 0x0100_0012;
const QT_KEY_UP: i32 = 0x0100_0013;
const QT_KEY_RIGHT: i32 = 0x0100_0014;
const QT_KEY_DOWN: i32 = 0x0100_0015;
const QT_KEY_PAGE_UP: i32 = 0x0100_0016;
const QT_KEY_PAGE_DOWN: i32 = 0x0100_0017;

const LOG_PREFIX: &str = "/tmp/quick-ui-ime-";
const LOG_SUFFIX: &str = ".log";


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImeInputType {
    Text,
    Number,
    Password,
    Decimal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImeProperties {
    pub input_type: ImeInputType,
    pub text: String,
    pub cursor_position: usize,
    pub anchor_position: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImeKey {
    Escape,
    Tab,
    Backspace,
    Return,
    Delete,
    Home,
    End,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
}

#[derive(Clone, Debug)]
pub enum ImeEvent {
    /// A final string from Maliit. `replacement` is byte-relative to the
    /// focused field's current cursor (Slint-compatible); `replace_range` and
    /// `cursor_position` are absolute byte offsets in the reported text.
    Commit {
        text: String,
        replacement: Option<std::ops::Range<i32>>,
        replace_range: std::ops::Range<usize>,
        cursor_position: usize,
        cursor: Option<i32>,
    },
    /// A named key (Backspace, arrows, Enter, ...) from Maliit.
    Key(ImeKey),
    /// A keyboard area reported by Maliit: top edge and height, in device px.
    Area(i32, i32),
    /// Lipstick/background switch dropped the peer context.
    ActivationLost,
}

pub const MALIIT_ENABLED: bool = cfg!(target_arch = "aarch64");

#[derive(Default)]
struct SharedState {
    events: VecDeque<ImeEvent>,
    text: String,
    cursor_byte: usize,
    activated: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn log(msg: &str) {
    let path = format!("{LOG_PREFIX}{}{LOG_SUFFIX}", std::process::id());
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        return;
    };
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let _ = writeln!(file, "{} {}", ms, msg);
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn byte_at_utf16(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (byte, ch) in text.char_indices() {
        if seen >= units {
            return byte;
        }
        seen += ch.len_utf16();
    }
    text.len()
}

fn clamp_byte(text: &str, byte: usize) -> usize {
    text.floor_char_boundary(byte.min(text.len()))
}

#[derive(Debug, PartialEq, Eq)]
struct Replacement {
    start: usize,
    end: usize,
}

/// Resolve Maliit's UTF-16 replacement against the last reported caret.
///
/// `replaceStart` is relative to the reported cursor. FUTO deletes a word as
/// a negative start plus a length reaching the caret; Slint can apply that as
/// one `CommitComposition` replacement range, so no grapheme-by-grapheme
/// Backspace synthesis is needed.
fn replacement(
    text: &str,
    cursor_byte: usize,
    replace_start: i32,
    replace_len: i32,
) -> Option<Replacement> {
    if replace_len < 0 {
        return None;
    }
    let total_units = utf16_len(text) as i64;
    let caret_units = utf16_len(&text[..clamp_byte(text, cursor_byte)]) as i64;
    let start_units = caret_units + i64::from(replace_start);
    let end_units = start_units + i64::from(replace_len);
    if start_units < 0 || end_units < start_units || end_units > total_units {
        return None;
    }
    Some(Replacement {
        start: byte_at_utf16(text, start_units as usize),
        end: byte_at_utf16(text, end_units as usize),
    })
}

fn commit_locked(state: &mut SharedState, text: &str, replace_start: i32, replace_len: i32) {
    let Some(repl) = replacement(&state.text, state.cursor_byte, replace_start, replace_len) else {
        log(&format!(
            "unsupported replacement {replace_start}+{replace_len} at {:?}",
            state.text
        ));
        return;
    };
    let relative_start = repl.start as i32 - state.cursor_byte as i32;
    let relative_end = repl.end as i32 - state.cursor_byte as i32;
    let replacement_range = (relative_start != relative_end).then(|| relative_start..relative_end);
    let cursor_byte = repl.start + text.len();
    let cursor = cursor_byte as i32;

    state.events.push_back(ImeEvent::Commit {
        text: text.to_string(),
        replacement: replacement_range,
        replace_range: repl.start..repl.end,
        cursor_position: cursor_byte,
        cursor: Some(cursor),
    });
    state.text.replace_range(repl.start..repl.end, text);
    state.cursor_byte = cursor_byte;
}

fn key_name(key: i32) -> Option<ImeKey> {
    match key {
        QT_KEY_ESCAPE => Some(ImeKey::Escape),
        QT_KEY_TAB => Some(ImeKey::Tab),
        QT_KEY_BACKSPACE => Some(ImeKey::Backspace),
        QT_KEY_ENTER | QT_KEY_RETURN => Some(ImeKey::Return),
        QT_KEY_DELETE => Some(ImeKey::Delete),
        QT_KEY_HOME => Some(ImeKey::Home),
        QT_KEY_END => Some(ImeKey::End),
        QT_KEY_LEFT => Some(ImeKey::Left),
        QT_KEY_UP => Some(ImeKey::Up),
        QT_KEY_RIGHT => Some(ImeKey::Right),
        QT_KEY_DOWN => Some(ImeKey::Down),
        QT_KEY_PAGE_UP => Some(ImeKey::PageUp),
        QT_KEY_PAGE_DOWN => Some(ImeKey::PageDown),
        _ => None,
    }
}

struct InputContext {
    state: Arc<Mutex<SharedState>>,
}

impl InputContext {
    fn new(state: Arc<Mutex<SharedState>>) -> Self {
        Self { state }
    }
}

#[interface(name = "com.meego.inputmethod.inputcontext1")]
impl InputContext {
    #[zbus(name = "commitString")]
    fn commit_string(&self, text: &str, replace_start: i32, replace_len: i32, cursor: i32) {
        log(&format!(
            "commit {text:?} replace_start={replace_start} replace_len={replace_len} cursor={cursor}"
        ));
        commit_locked(&mut lock(&self.state), text, replace_start, replace_len);
    }

    #[zbus(name = "keyEvent")]
    fn key_event(
        &self,
        event_type: i32,
        key: i32,
        _modifiers: i32,
        text: &str,
        _auto_repeat: bool,
        _count: i32,
        _request: u8,
    ) {
        log(&format!(
            "key type={event_type} key={key} text={text:?}"
        ));
        if event_type != QT_KEY_PRESS {
            return;
        }
        let mut state = lock(&self.state);
        if let Some(named) = key_name(key) {
            state.events.push_back(ImeEvent::Key(named));
        } else if !text.is_empty() {
            commit_locked(&mut state, text, 0, 0);
        }
    }

    #[zbus(name = "updateInputMethodArea")]
    fn update_input_method_area(&self, _x: i32, y: i32, _w: i32, h: i32) {
        log(&format!("area {y} {h}"));
        lock(&self.state).events.push_back(ImeEvent::Area(y, h));
    }

    #[zbus(name = "activationLostEvent")]
    fn activation_lost_event(&self) {
        log("activation lost");
        let mut state = lock(&self.state);
        state.activated = false;
        state.events.push_back(ImeEvent::ActivationLost);
    }

    #[zbus(name = "imInitiatedHide")]
    fn im_initiated_hide(&self) {
        log("im initiated hide");
    }

    #[zbus(name = "preeditRectangle")]
    fn preedit_rectangle(&self) -> (bool, i32, i32, i32, i32) {
        (false, 0, 0, 0, 0)
    }

    #[zbus(name = "selection")]
    fn selection(&self) -> (bool, String) {
        (false, String::new())
    }

    #[zbus(name = "updatePreedit")]
    fn update_preedit(
        &self,
        text: &str,
        _formats: Vec<(i32, i32, i32)>,
        _cursor: i32,
        _focus: i32,
        _replace: i32,
    ) {
        // FUTO commits directly instead of using preedit. Keeping this empty
        // matches the rust-glass behavior that the user verified on the phone.
        if !text.is_empty() {
            log(&format!("preedit ignored {text:?}"));
        }
    }

    #[zbus(name = "setGlobalCorrectionEnabled")]
    fn set_global_correction_enabled(&self, _enabled: bool) {}

    #[zbus(name = "setRedirectKeys")]
    fn set_redirect_keys(&self, _enabled: bool) {}

    #[zbus(name = "setDetectableAutoRepeat")]
    fn set_detectable_auto_repeat(&self, _enabled: bool) {}

    #[zbus(name = "setSelection")]
    fn set_selection(&self, _start: i32, _end: i32) {}

    #[zbus(name = "setLanguage")]
    fn set_language(&self, _language: &str) {}

    #[zbus(name = "notifyExtendedAttributeChanged")]
    fn notify_extended_attribute_changed(
        &self,
        _target: i32,
        _attribute: &str,
        _value_type: &str,
        _value: &str,
        _data: Value<'_>,
    ) {
    }

    #[zbus(name = "pluginSettingsLoaded")]
    fn plugin_settings_loaded(
        &self,
        _plugins: Vec<(
            String,
            String,
            String,
            i32,
            Vec<(
                String,
                String,
                i32,
                bool,
                Value<'_>,
                Vec<(String, Value<'_>)>,
            )>,
        )>,
    ) {
    }
}

/// Maliit's input-method area, in display pixels. The keyboard is anchored to
/// the bottom of the display, so `top_px + height_px` is the display height.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct KeyboardArea {
    pub top_px: i32,
    pub height_px: i32,
}

impl KeyboardArea {
    /// No keyboard visible.
    pub const fn hidden() -> Self {
        Self {
            top_px: 0,
            height_px: 0,
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.height_px <= 0
    }
}

/// Sailfish Maliit peer bridge. No Python helper and no temp protocol files.
pub struct MaliitBridge {
    state: Arc<Mutex<SharedState>>,
    conn: Option<Connection>,
    started: bool,
    last_props: Option<ImeProperties>,
    reactivate: bool,
    keyboard_area: KeyboardArea,
}

impl MaliitBridge {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(SharedState::default())),
            conn: None,
            started: false,
            last_props: None,
            reactivate: false,
            keyboard_area: KeyboardArea::hidden(),
        }
    }

    fn connect(state: Arc<Mutex<SharedState>>) -> Result<Connection, zbus::Error> {
        let session = Connection::session()?;
        let props = PropertiesProxy::new(&session, MALIIT_BUS_NAME, MALIIT_ADDRESS_PATH)?;
        let iface = InterfaceName::from_static_str(MALIIT_ADDRESS_IFACE)?;
        let value = props.get(iface, MALIIT_ADDRESS_PROPERTY)?;
        let address: String = value.downcast_ref::<String>()?.clone();
        let conn = Builder::address(address.as_str())?.p2p().build()?;
        conn.object_server()
            .at(CONTEXT_PATH, InputContext::new(state))?;
        Ok(conn)
    }

    fn start(&mut self) {
        if self.started && self.conn.is_some() {
            return;
        }
        self.started = true;
        match Self::connect(self.state.clone()) {
            Ok(conn) => {
                self.conn = Some(conn);
                log("connected");
            }
            Err(error) => {
                log(&format!("connect-err {error}"));
                self.started = false;
            }
        }
    }

    fn call_empty(&self, method: &str) {
        let Some(conn) = &self.conn else { return };
        if let Err(error) =
            conn.call_method(None::<&str>, SERVER_PATH, Some(SERVER_IFACE), method, &())
        {
            log(&format!("call-err {method}: {error}"));
        }
    }

    fn call_orientation(&self) {
        let Some(conn) = &self.conn else { return };
        if let Err(error) = conn.call_method(
            None::<&str>,
            SERVER_PATH,
            Some(SERVER_IFACE),
            METHOD_APP_ORIENTATION_CHANGED,
            &(APP_ORIENTATION_PORTRAIT,),
        ) {
            log(&format!("call-err {METHOD_APP_ORIENTATION_CHANGED}: {error}"));
        }
    }

    fn call_widget_info(&self, focus: bool, focus_changed: bool) {
        let Some(conn) = &self.conn else { return };
        let Some(props) = self.last_props.as_ref() else {
            return;
        };
        let (hints, content_type, auto_capitalization, prediction, hidden_text) = match props.input_type {
            ImeInputType::Password => (
                QT_IMH_SENSITIVE_DATA | QT_IMH_NO_PREDICTIVE_TEXT,
                FREE_TEXT_CONTENT_TYPE,
                !AUTO_CAPITALIZATION_ENABLED,
                !PREDICTION_ENABLED,
                TEXT_HIDDEN,
            ),
            ImeInputType::Number | ImeInputType::Decimal => (
                QT_IMH_DIGITS_ONLY | QT_IMH_PREFER_NUMBERS,
                NUMBER_CONTENT_TYPE,
                !AUTO_CAPITALIZATION_ENABLED,
                !PREDICTION_ENABLED,
                TEXT_VISIBLE,
            ),
            _ => (
                IMH_NORMAL_TEXT,
                FREE_TEXT_CONTENT_TYPE,
                AUTO_CAPITALIZATION_ENABLED,
                PREDICTION_ENABLED,
                TEXT_VISIBLE,
            ),
        };
        let text = props.text.clone();
        let cursor_byte = clamp_byte(&text, props.cursor_position);
        let anchor_byte = props
            .anchor_position
            .map(|byte| clamp_byte(&text, byte))
            .unwrap_or(cursor_byte);
        let has_selection = anchor_byte != cursor_byte;

        let mut info: HashMap<&str, Value<'_>> = HashMap::new();
        info.insert(FIELD_FOCUS_STATE, Value::new(focus));
        if focus {
            info.insert(FIELD_CONTENT_TYPE, Value::new(content_type));
            info.insert(FIELD_AUTO_CAPITALIZATION, Value::new(auto_capitalization));
            info.insert(FIELD_PREDICTION, Value::new(prediction));
            info.insert(FIELD_HIDDEN_TEXT, Value::new(hidden_text));
            info.insert(FIELD_INPUT_METHOD_HINTS, Value::new(hints));
            info.insert(FIELD_ENTER_KEY_TYPE, Value::new(ENTER_KEY_DEFAULT));
            info.insert(FIELD_SURROUNDING_TEXT, Value::new(text.clone()));
            info.insert(
                FIELD_CURSOR_POSITION,
                Value::new(utf16_len(&text[..cursor_byte]) as i32),
            );
            info.insert(
                FIELD_ANCHOR_POSITION,
                Value::new(utf16_len(&text[..anchor_byte]) as i32),
            );
            info.insert(
                FIELD_HAS_SELECTION,
                Value::new(if has_selection {
                    HAS_SELECTION
                } else {
                    NO_SELECTION
                }),
            );
            info.insert(FIELD_TOOLBAR_ID, Value::new(GLOBAL_TOOLBAR_ID));
        }
        if let Err(error) = conn.call_method(
            None::<&str>,
            SERVER_PATH,
            Some(SERVER_IFACE),
            METHOD_UPDATE_WIDGET_INFO,
            &(info, focus_changed),
        ) {
            log(&format!("call-err {METHOD_UPDATE_WIDGET_INFO}: {error}"));
        }
    }

    fn remember(&mut self, props: &ImeProperties) {
        let text = props.text.clone();
        let cursor_byte = clamp_byte(&text, props.cursor_position);
        let mut state = lock(&self.state);
        state.text = text;
        state.cursor_byte = cursor_byte;
        self.last_props = Some(props.clone());
    }

    /// Show the keyboard. Also used after an app switch lost the peer.
    pub fn show(&mut self, props: &ImeProperties) {
        if !MALIIT_ENABLED {
            return;
        }
        self.remember(props);
        self.start();
        let activated = lock(&self.state).activated;
        if !activated {
            self.call_empty(METHOD_ACTIVATE_CONTEXT);
            lock(&self.state).activated = true;
        }
        self.call_orientation();
        self.call_widget_info(true, FOCUS_CHANGED);
        self.call_empty(METHOD_SHOW_INPUT_METHOD);
        log("show");
    }

    /// Refresh surrounding text/caret without re-showing the keyboard.
    pub fn update(&mut self, props: &ImeProperties) {
        if !MALIIT_ENABLED {
            return;
        }
        self.remember(props);
        self.call_widget_info(true, FOCUS_UNCHANGED);
    }

    pub fn hide(&mut self) {
        self.keyboard_area = KeyboardArea::hidden();
        if !MALIIT_ENABLED {
            return;
        }
        self.call_widget_info(false, FOCUS_CHANGED);
        self.call_empty(METHOD_HIDE_INPUT_METHOD);
        log("hide");
    }

    /// Stores Maliit's raw area so the window inset can be recomputed when the
    /// compositor resizes the window around the keyboard.
    pub fn set_keyboard_area(&mut self, top_px: i32, height_px: i32) {
        self.keyboard_area = KeyboardArea {
            top_px: top_px.max(0),
            height_px: height_px.max(0),
        };
    }

    pub fn keyboard_area(&self) -> KeyboardArea {
        self.keyboard_area
    }

    pub fn drain_events(&mut self) -> Vec<ImeEvent> {
        let mut state = lock(&self.state);
        state.events.drain(..).collect()
    }

    pub fn mark_activation_lost(&mut self) {
        self.conn = None;
        self.started = false;
        self.reactivate = true;
        self.keyboard_area = KeyboardArea::hidden();
    }

    pub fn take_reactivation(&mut self) -> bool {
        std::mem::take(&mut self.reactivate)
    }

    pub fn stop(&mut self) {
        self.call_empty(METHOD_HIDE_INPUT_METHOD);
        self.conn = None;
        self.started = false;
        self.keyboard_area = KeyboardArea::hidden();
    }
}

impl Drop for MaliitBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_text_hints_keep_futo_prediction() {
        let disabled = QT_IMH_SENSITIVE_DATA | QT_IMH_NO_PREDICTIVE_TEXT;
        assert_eq!(IMH_NORMAL_TEXT & disabled, 0);
        assert!(PREDICTION_ENABLED);
        assert!(AUTO_CAPITALIZATION_ENABLED);
    }

    #[test]
    fn word_delete_reaches_the_reported_caret() {
        let text = "hello world";
        let cursor = text.len();
        assert_eq!(
            replacement(text, cursor, -6, 6),
            Some(Replacement { start: 5, end: 11 })
        );
    }

    #[test]
    fn emoji_word_delete_uses_utf16_units() {
        let text = "hi 😀";
        let cursor = text.len();
        assert_eq!(
            replacement(text, cursor, -2, 2),
            Some(Replacement { start: 3, end: 7 })
        );
    }

    #[test]
    fn plain_commit_inserts_at_the_caret() {
        let text = "abc";
        assert_eq!(
            replacement(text, text.len(), 0, 0),
            Some(Replacement { start: 3, end: 3 })
        );
    }

    #[test]
    fn middle_replacements_are_reported_as_relative_ranges() {
        let text = "abcdef";
        assert_eq!(
            replacement(text, text.len(), -4, 2),
            Some(Replacement { start: 2, end: 4 })
        );
        assert_eq!(replacement(text, text.len(), -9, 1), None);
    }

    #[test]
    fn named_qt_keys_map_to_ime_keys() {
        assert_eq!(key_name(QT_KEY_BACKSPACE), Some(ImeKey::Backspace));
        assert_eq!(key_name(QT_KEY_PAGE_DOWN), Some(ImeKey::PageDown));
    }
}
