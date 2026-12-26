//! Backend-neutral native application loop.
//!
//! The host abstraction supplies window creation, input events, drawing to a
//! canvas, and frame waiting. SDL2 is one implementation (`crate::sdl`); a
//! Wayland, framebuffer, or platform-native host can implement the same trait
//! without changing session logic, editing, IME integration, or UI drawing.

use std::time::{Duration, Instant};

use quick_app_core::VibrationStrength as CoreVibrationStrength;
use quick_ui_bridge::{ClientAction, ItemState, Session, SoundName, UiState};
use quick_ui_platform::audio::{self, Sound};
use quick_ui_platform::feedback::{self, VibrationStrength};
use quick_ui_platform::ime::{ImeEvent, ImeInputType, ImeKey, ImeProperties, MaliitBridge};

use crate::draw::Caret;

const SWIPE_STEP: f32 = 24.0;
const POLL_DELAY: Duration = Duration::from_millis(16);

#[derive(Clone, Debug)]
pub struct NativeOptions {
    pub title: String,
    pub width: u32,
    pub height: u32,
    /// Integer device scale factor (1 on desktop, 3 on Sailfish phones).
    pub scale: u32,
}

impl Default for NativeOptions {
    fn default() -> Self {
        Self {
            title: "Quick App".to_string(),
            width: 480,
            height: 800,
            scale: 1,
        }
    }
}

/// Semantic keyboard keys delivered by a native host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeKey {
    Escape,
    Return,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    /// Physical letter key (used for vim navigation when not editing).
    Character(char),
}

/// Backend-neutral input and lifecycle events.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeEvent {
    Quit,
    Resize { width: i32, height: i32 },
    Key(NativeKey),
    Text(String),
    /// Pointer coordinates are normalized window fractions (0.0..=1.0),
    /// independent of UI scale and layout.
    PointerDown { x: f32, y: f32 },
    PointerMove { x: f32, y: f32 },
    PointerUp { x: f32, y: f32 },
    Wheel { notches: i32 },
}

/// Window, input, rendering and sleep implementation used by the native loop.
pub trait NativeHost {
    /// Current logical window size.
    fn logical_size(&self) -> (i32, i32);

    /// Drain pending input events into `events`. Pointer events must use
    /// normalized window coordinates (0.0..=1.0), never scale-dependent
    /// logical pixels, so gestures stay stable across UI-scale changes.
    fn poll_events(&mut self, events: &mut Vec<NativeEvent>) -> Result<(), String>;

    /// Clear and draw one frame of the shared `UiState`, then present it.
    fn draw_frame(
        &mut self,
        state: &UiState,
        caret: Option<&Caret>,
        width: i32,
        height: i32,
    );

    /// Apply a UI scale multiplier when this backend supports scaled layouts.
    /// The default implementation ignores it (for text-only/fixed-grid hosts).
    fn set_ui_scale(&mut self, _scale: f32) {}

    /// Wait for a frame interval.
    fn sleep(&mut self, duration: Duration);
}

fn map_sound(name: SoundName) -> Sound {
    match name {
        SoundName::Select => Sound::Select,
        SoundName::GoodAction => Sound::GoodAction,
        SoundName::BadAction => Sound::BadAction,
        SoundName::Error => Sound::Error,
    }
}

fn map_vibration_strength(strength: CoreVibrationStrength) -> VibrationStrength {
    match strength {
        CoreVibrationStrength::Weak => VibrationStrength::Weak,
        CoreVibrationStrength::Normal => VibrationStrength::Normal,
        CoreVibrationStrength::Strong => VibrationStrength::Strong,
    }
}

fn sync_platform(session: &Session) {
    let core = session.core();
    audio::set_enabled(core.sound_enabled());
    audio::set_volume(core.sound_volume() as f32);
    feedback::set_enabled(core.vibration_enabled());
    feedback::set_strength(map_vibration_strength(core.vibration_strength()));
}

/// Swipe recognition over normalized pointer coordinates.
///
/// The logical surface size and UI scale are captured on pointer-down and
/// multiplied to recover scale-independent base units: normalized movement is
/// divided by the logical scale and then multiplied by the same scale, leaving
/// a fixed physical/density-independent swipe threshold. A UI-scale change
/// during an active gesture can neither jump coordinates nor change intensity;
/// subsequent gestures use the new logical size.
#[derive(Default)]
struct Swipe {
    tracking: bool,
    horizontal: bool,
    vertical: bool,
    start_x: f32,
    start_y: f32,
    width: f32,
    height: f32,
    last_steps: i32,
}

impl Swipe {
    fn down(&mut self, x: f32, y: f32, width: i32, height: i32, ui_scale: f32) {
        let ui_scale = if ui_scale.is_finite() && ui_scale > 0.0 {
            ui_scale
        } else {
            1.0
        };
        self.tracking = true;
        self.horizontal = false;
        self.vertical = false;
        self.start_x = x;
        self.start_y = y;
        self.width = width.max(1) as f32 * ui_scale;
        self.height = height.max(1) as f32 * ui_scale;
        self.last_steps = 0;
    }

    fn displacement(&self, x: f32, y: f32) -> (f32, f32) {
        (
            (x - self.start_x) * self.width,
            (y - self.start_y) * self.height,
        )
    }

    fn movement(&mut self, x: f32, y: f32, actions: &mut Vec<ClientAction>) {
        if !self.tracking {
            return;
        }
        let (dx, dy) = self.displacement(x, y);
        if !self.horizontal && !self.vertical {
            if dx.abs() >= SWIPE_STEP || dy.abs() >= SWIPE_STEP {
                if dx.abs() >= dy.abs() {
                    self.horizontal = true;
                } else {
                    self.vertical = true;
                }
            }
        }
        if self.vertical {
            let magnitude = (dy.abs() / SWIPE_STEP).floor() as i32;
            let signed = if dy >= 0.0 { magnitude } else { -magnitude };
            if signed != self.last_steps {
                actions.push(ClientAction::SelectBy {
                    delta: signed - self.last_steps,
                });
                self.last_steps = signed;
            }
        }
    }

    fn up(&mut self, x: f32, y: f32, actions: &mut Vec<ClientAction>) {
        if !self.tracking {
            return;
        }
        self.tracking = false;
        if self.horizontal {
            let (dx, _) = self.displacement(x, y);
            if dx.abs() >= SWIPE_STEP {
                actions.push(if dx > 0.0 {
                    ClientAction::Good
                } else {
                    ClientAction::Bad
                });
            }
        }
    }
}

fn input_text<'a>(state: &'a UiState, id: &str) -> Option<&'a str> {
    state.items.iter().find_map(|item| match item {
        ItemState::Input {
            id: item_id, text, ..
        } if item_id == id => Some(text.as_str()),
        _ => None,
    })
}

#[derive(Clone, Debug)]
struct Editor {
    id: String,
    text: String,
    cursor: usize,
    numeric: bool,
    multiline: bool,
}

impl Editor {
    fn from_state(state: &UiState, id: &str) -> Option<Self> {
        state.items.iter().find_map(|item| match item {
            ItemState::Input {
                id: item_id,
                text,
                numeric,
                multiline,
                ..
            } if item_id == id => Some(Self {
                id: id.to_string(),
                cursor: text.len(),
                text: text.clone(),
                numeric: *numeric,
                multiline: *multiline,
            }),
            _ => None,
        })
    }

    fn clamp_cursor(&mut self) {
        self.cursor = self.cursor.min(self.text.len());
        while self.cursor > 0 && !self.text.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
    }

    fn insert(&mut self, text: &str) -> bool {
        let value: String = if self.numeric {
            text.chars().filter(|ch| ch.is_ascii_digit()).collect()
        } else {
            text.to_string()
        };
        if value.is_empty() {
            return false;
        }
        self.text.insert_str(self.cursor, &value);
        self.cursor += value.len();
        true
    }

    fn backspace(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        let previous = self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0);
        self.text.replace_range(previous..self.cursor, "");
        self.cursor = previous;
        true
    }

    fn delete(&mut self) -> bool {
        if self.cursor >= self.text.len() {
            return false;
        }
        let next = self.text[self.cursor..]
            .char_indices()
            .nth(1)
            .map(|(index, _)| self.cursor + index)
            .unwrap_or(self.text.len());
        self.text.replace_range(self.cursor..next, "");
        true
    }

    fn move_left(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.cursor = self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0);
    }

    fn move_right(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        self.cursor = self.text[self.cursor..]
            .char_indices()
            .nth(1)
            .map(|(index, _)| self.cursor + index)
            .unwrap_or(self.text.len());
    }

    fn ime_properties(&self) -> ImeProperties {
        ImeProperties {
            input_type: if self.numeric {
                ImeInputType::Number
            } else {
                ImeInputType::Text
            },
            text: self.text.clone(),
            cursor_position: self.cursor,
            anchor_position: None,
        }
    }
}

fn send_editor(session: &mut Session, editor: &mut Editor) {
    let result = session.apply(ClientAction::TextEdit {
        id: editor.id.clone(),
        text: editor.text.clone(),
    });
    sync_platform(session);
    if let Some(actual) = input_text(&result.state, &editor.id) {
        editor.text = actual.to_string();
    }
    editor.clamp_cursor();
}

fn sync_editor_from_state(
    state: &UiState,
    editor: &mut Option<Editor>,
    bridge: &mut MaliitBridge,
    ime_active: &mut bool,
    ime_dirty: &mut bool,
) {
    match (state.editing_id.as_deref(), editor.as_ref()) {
        (None, Some(_)) => {
            *editor = None;
            bridge.hide();
            *ime_active = false;
            *ime_dirty = false;
        }
        (Some(id), None) => {
            if let Some(new_editor) = Editor::from_state(state, id) {
                *editor = Some(new_editor);
                *ime_active = false;
                *ime_dirty = true;
            }
        }
        (Some(id), Some(current)) if current.id != id => {
            *editor = Editor::from_state(state, id);
            *ime_active = false;
            *ime_dirty = true;
        }
        _ => {}
    }
}

fn update_ime(
    editor: &Option<Editor>,
    bridge: &mut MaliitBridge,
    ime_active: &mut bool,
    ime_dirty: &mut bool,
) {
    if !*ime_dirty {
        return;
    }
    let Some(editor) = editor else {
        return;
    };
    let props = editor.ime_properties();
    if *ime_active {
        bridge.update(&props);
    } else {
        bridge.show(&props);
        *ime_active = true;
    }
    *ime_dirty = false;
}

fn apply_action(
    session: &mut Session,
    action: ClientAction,
    editor: &mut Option<Editor>,
    bridge: &mut MaliitBridge,
    ime_active: &mut bool,
    ime_dirty: &mut bool,
    dirty: &mut bool,
) -> bool {
    let result = session.apply(action);
    sync_platform(session);
    if let Some(cue) = result.sound {
        audio::play(map_sound(cue.name));
    }
    if result.vibrate {
        feedback::vibrate();
    }
    sync_editor_from_state(&result.state, editor, bridge, ime_active, ime_dirty);
    *dirty = true;
    result.state.quit
}

fn map_navigation_key(key: NativeKey) -> Option<ClientAction> {
    match key {
        NativeKey::Return | NativeKey::Right | NativeKey::Character('d') | NativeKey::Character('l') => {
            Some(ClientAction::Good)
        }
        NativeKey::Escape | NativeKey::Left | NativeKey::Backspace | NativeKey::Character('a') | NativeKey::Character('h') => {
            Some(ClientAction::Bad)
        }
        NativeKey::Down | NativeKey::Character('s') | NativeKey::Character('j') => {
            Some(ClientAction::SelectBy { delta: 1 })
        }
        NativeKey::Up | NativeKey::Character('w') | NativeKey::Character('k') => {
            Some(ClientAction::SelectBy { delta: -1 })
        }
        NativeKey::Delete | NativeKey::Home | NativeKey::End | NativeKey::Character(_) => None,
    }
}

/// Run the shared native app loop against any [`NativeHost`].
pub fn run_with_host(mut session: Session, mut host: Box<dyn NativeHost>) -> Result<(), String> {
    let mut ui_scale = session.core().ui_scale() as f32;
    host.set_ui_scale(ui_scale);
    let (mut width, mut height) = host.logical_size();
    let mut swipe = Swipe::default();
    let mut dirty = true;
    let mut actions = Vec::new();
    let mut events = Vec::new();
    let mut quit = false;
    let mut editor: Option<Editor> = None;
    let mut bridge = MaliitBridge::new();
    let mut ime_active = false;
    let mut ime_dirty = false;
    sync_platform(&session);

    while !quit {
        let frame_start = Instant::now();
        events.clear();
        host.poll_events(&mut events)?;
        for event in events.drain(..) {
            match event {
                NativeEvent::Quit => quit = true,
                NativeEvent::Resize {
                    width: next_width,
                    height: next_height,
                } => {
                    width = next_width.max(1);
                    height = next_height.max(1);
                    dirty = true;
                }
                NativeEvent::Key(key) => {
                    if let Some(ed) = editor.as_mut() {
                        let mut edited = false;
                        match key {
                            NativeKey::Escape => actions.push(ClientAction::Bad),
                            NativeKey::Backspace => {
                                if ed.backspace() {
                                    edited = true;
                                }
                            }
                            NativeKey::Delete => {
                                if ed.delete() {
                                    edited = true;
                                }
                            }
                            NativeKey::Left => ed.move_left(),
                            NativeKey::Right => ed.move_right(),
                            NativeKey::Home => ed.cursor = 0,
                            NativeKey::End => ed.cursor = ed.text.len(),
                            NativeKey::Return if ed.multiline => {
                                if ed.insert("\n") {
                                    edited = true;
                                }
                            }
                            _ => {}
                        }
                        if edited {
                            send_editor(&mut session, ed);
                            ime_dirty = true;
                            dirty = true;
                        } else {
                            ime_dirty = true;
                        }
                    } else if let Some(action) = map_navigation_key(key) {
                        actions.push(action);
                    }
                }
                NativeEvent::Text(text) => {
                    if let Some(ed) = editor.as_mut() {
                        if ed.insert(&text) {
                            send_editor(&mut session, ed);
                            ime_dirty = true;
                            dirty = true;
                        }
                    }
                }
                NativeEvent::PointerDown { x, y } => swipe.down(x, y, width, height, ui_scale),
                NativeEvent::PointerMove { x, y } => {
                    if swipe.tracking {
                        swipe.movement(x, y, &mut actions);
                    }
                }
                NativeEvent::PointerUp { x, y } => swipe.up(x, y, &mut actions),
                NativeEvent::Wheel { notches } => {
                    if notches != 0 {
                        actions.push(ClientAction::SelectBy { delta: -notches });
                    }
                }
            }
        }

        for event in bridge.drain_events() {
            match event {
                ImeEvent::Area(top, area_height) => {
                    bridge.set_keyboard_area(top, area_height);
                }
                ImeEvent::ActivationLost => {
                    bridge.mark_activation_lost();
                    ime_active = false;
                    ime_dirty = true;
                }
                ImeEvent::Commit {
                    text,
                    replace_range,
                    cursor_position,
                    ..
                } => {
                    if let Some(ed) = editor.as_mut() {
                        let start = replace_range.start.min(ed.text.len());
                        let end = replace_range.end.min(ed.text.len());
                        if start <= end
                            && ed.text.is_char_boundary(start)
                            && ed.text.is_char_boundary(end)
                        {
                            ed.text.replace_range(start..end, &text);
                            ed.cursor = cursor_position.min(ed.text.len());
                            ed.clamp_cursor();
                            send_editor(&mut session, ed);
                            ime_dirty = true;
                            dirty = true;
                        }
                    }
                }
                ImeEvent::Key(key) => {
                    if let Some(ed) = editor.as_mut() {
                        let mut changed = false;
                        match key {
                            ImeKey::Escape => actions.push(ClientAction::Bad),
                            ImeKey::Backspace => changed = ed.backspace(),
                            ImeKey::Delete => changed = ed.delete(),
                            ImeKey::Left => ed.move_left(),
                            ImeKey::Right => ed.move_right(),
                            ImeKey::Home => ed.cursor = 0,
                            ImeKey::End => ed.cursor = ed.text.len(),
                            ImeKey::Return if ed.multiline => changed = ed.insert("\n"),
                            _ => {}
                        }
                        if changed {
                            send_editor(&mut session, ed);
                        }
                        ime_dirty = true;
                        dirty = true;
                    }
                }
            }
        }

        for action in actions.drain(..) {
            if apply_action(
                &mut session,
                action,
                &mut editor,
                &mut bridge,
                &mut ime_active,
                &mut ime_dirty,
                &mut dirty,
            ) {
                quit = true;
                break;
            }
        }

        let requested_scale = session.core().ui_scale() as f32;
        if (requested_scale - ui_scale).abs() > f32::EPSILON {
            ui_scale = requested_scale;
            host.set_ui_scale(ui_scale);
            let (next_width, next_height) = host.logical_size();
            width = next_width.max(1);
            height = next_height.max(1);
            dirty = true;
        }

        update_ime(&editor, &mut bridge, &mut ime_active, &mut ime_dirty);

        if dirty && !quit {
            let state = session.state();
            let caret = editor.as_ref().map(|ed| Caret {
                id: ed.id.clone(),
                byte: ed.cursor,
            });
            host.draw_frame(&state, caret.as_ref(), width, height);
            dirty = false;
        }

        let max_fps = session.core().max_fps();
        let frame_interval = max_fps
            .filter(|fps| *fps > 0)
            .map(|fps| Duration::from_secs_f64(1.0 / f64::from(fps)));
        if let Some(interval) = frame_interval {
            let elapsed = frame_start.elapsed();
            if elapsed < interval {
                let remaining = interval - elapsed;
                host.sleep(Duration::from_millis(remaining.as_millis().max(1) as u64));
            }
        } else {
            host.sleep(POLL_DELAY);
        }
    }
    bridge.stop();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::fs;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn editor_insert_delete_and_move_roundtrip() {
        let mut editor = Editor {
            id: "name".to_string(),
            text: "ac".to_string(),
            cursor: 1,
            numeric: false,
            multiline: false,
        };
        assert!(editor.insert("b"));
        assert_eq!(editor.text, "abc");
        assert_eq!(editor.cursor, 2);
        assert!(editor.backspace());
        assert_eq!(editor.text, "ac");
        assert_eq!(editor.cursor, 1);
        assert!(editor.delete());
        assert_eq!(editor.text, "a");
        editor.move_left();
        assert_eq!(editor.cursor, 0);
        editor.move_right();
        assert_eq!(editor.cursor, 1);
    }

    #[test]
    fn numeric_editor_filters_non_digits() {
        let mut editor = Editor {
            id: "age".to_string(),
            text: String::new(),
            cursor: 0,
            numeric: true,
            multiline: false,
        };
        assert!(editor.insert("a1b2"));
        assert_eq!(editor.text, "12");
        assert!(!editor.insert("xyz"));
    }

    #[test]
    fn swipe_gestures_map_to_client_actions() {
        let mut swipe = Swipe::default();
        let mut actions = Vec::new();
        // Normalized coordinates over a 100x100 logical surface: dy=72 => 3 steps.
        swipe.down(0.0, 0.0, 100, 100, 1.0);
        swipe.movement(0.0, 0.72, &mut actions);
        swipe.up(0.0, 0.72, &mut actions);
        assert_eq!(actions, vec![ClientAction::SelectBy { delta: 3 }]);
        actions.clear();
        swipe.down(0.0, 0.0, 100, 100, 1.0);
        swipe.movement(0.72, 0.0, &mut actions);
        swipe.up(0.72, 0.0, &mut actions);
        assert_eq!(actions, vec![ClientAction::Good]);
        actions.clear();
        swipe.down(0.72, 0.0, 100, 100, 1.0);
        swipe.movement(0.0, 0.0, &mut actions);
        swipe.up(0.0, 0.0, &mut actions);
        assert_eq!(actions, vec![ClientAction::Bad]);
    }

    #[test]
    fn swipe_threshold_is_independent_of_ui_scale() {
        // Same normalized movement over the same physical window (logical
        // surface = physical / (device_scale * ui_scale)) must yield one step
        // at every UI scale.
        for (width, height, ui_scale) in [(240, 426, 1.0), (120, 213, 2.0), (480, 853, 0.5)] {
            let mut swipe = Swipe::default();
            let mut actions = Vec::new();
            swipe.down(0.5, 0.5, width, height, ui_scale);
            swipe.movement(0.5, 0.5 + 30.0 / 426.0, &mut actions);
            assert_eq!(
                actions,
                vec![ClientAction::SelectBy { delta: 1 }],
                "scale {ui_scale} should keep the same swipe intensity"
            );
        }
    }

    #[test]
    fn active_swipe_ignores_ui_scale_changes() {
        let mut swipe = Swipe::default();
        let mut actions = Vec::new();
        // Start at 100% UI scale (logical 240x426). A normalized 24/426 move
        // is one logical step.
        swipe.down(0.5, 0.5, 240, 426, 1.0);
        swipe.movement(0.5, 0.5 + 24.5 / 426.0, &mut actions);
        assert_eq!(actions, vec![ClientAction::SelectBy { delta: 1 }]);
        let before = actions.len();
        // Even if the UI layout is now scaled up (smaller logical 160x284),
        // the ongoing swipe keeps its down-time logical surface and yields
        // no jump. Native loop passes the new size only on the next down.
        swipe.movement(0.5, 0.5 + 49.0 / 426.0, &mut actions);
        assert_eq!(actions.len(), before + 1);
        assert!(matches!(actions.last(), Some(ClientAction::SelectBy { delta: 1 })));
    }

    #[test]
    fn maps_navigation_keys() {
        assert_eq!(map_navigation_key(NativeKey::Return), Some(ClientAction::Good));
        assert_eq!(map_navigation_key(NativeKey::Escape), Some(ClientAction::Bad));
        assert_eq!(map_navigation_key(NativeKey::Character('l')), Some(ClientAction::Good));
        assert_eq!(map_navigation_key(NativeKey::Character('j')), Some(ClientAction::SelectBy { delta: 1 }));
        assert_eq!(map_navigation_key(NativeKey::Character('k')), Some(ClientAction::SelectBy { delta: -1 }));
        assert_eq!(map_navigation_key(NativeKey::Delete), None);
    }

    struct MockHost {
        frames: Rc<RefCell<Vec<UiState>>>,
        scales: Rc<RefCell<Vec<f32>>>,
        batches: Vec<Vec<NativeEvent>>,
        polls: usize,
        width: i32,
        height: i32,
    }

    impl NativeHost for MockHost {
        fn logical_size(&self) -> (i32, i32) {
            (self.width, self.height)
        }

        fn poll_events(&mut self, events: &mut Vec<NativeEvent>) -> Result<(), String> {
            if let Some(batch) = self.batches.get(self.polls) {
                events.extend(batch.iter().cloned());
            }
            self.polls += 1;
            Ok(())
        }

        fn set_ui_scale(&mut self, scale: f32) {
            self.scales.borrow_mut().push(scale);
            self.width = (240.0 / scale).round().max(1.0) as i32;
        }

        fn draw_frame(
            &mut self,
            state: &UiState,
            _caret: Option<&Caret>,
            _width: i32,
            _height: i32,
        ) {
            self.frames.borrow_mut().push(state.clone());
        }

        fn sleep(&mut self, _duration: Duration) {}
    }

    fn mock_host(
        batches: Vec<Vec<NativeEvent>>,
    ) -> (MockHost, Rc<RefCell<Vec<UiState>>>, Rc<RefCell<Vec<f32>>>) {
        let frames = Rc::new(RefCell::new(Vec::new()));
        let scales = Rc::new(RefCell::new(Vec::new()));
        (
            MockHost {
                frames: Rc::clone(&frames),
                scales: Rc::clone(&scales),
                batches,
                polls: 0,
                width: 240,
                height: 426,
            },
            frames,
            scales,
        )
    }

    fn compile_temp(name: &str, source: &str) -> quick_ui_compiler::Program {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "quick-ui-native-{name}-{}-{id}.qui",
            std::process::id()
        ));
        fs::write(&path, source).unwrap();
        let program = quick_ui_compiler::compile_file_with_version(&path, "0.5.0").unwrap();
        let _ = fs::remove_file(path);
        program
    }

    #[test]
    fn runs_against_a_non_sdl_host() {
        let program = compile_temp(
            "toggle",
            "root main\nmenu main\n  toggle invert \"Invert colors\" value=false\n",
        );
        let (host, frames, scales) = mock_host(vec![
            vec![NativeEvent::Key(NativeKey::Return)],
            vec![NativeEvent::Quit],
        ]);
        run_with_host(Session::new(program), Box::new(host)).unwrap();
        let frames = frames.borrow();
        assert_eq!(frames.len(), 1);
        assert!(frames[0].inverted);
        assert_eq!(&*scales.borrow(), &[1.0]);
    }

    #[test]
    fn propagates_ui_scale_changes_to_host() {
        let program = compile_temp(
            "scale",
            "root main\nmenu main\n  slider ui_scale \"UI scale\" min=50 max=200 step=10 value=100\n",
        );
        let (host, frames, scales) = mock_host(vec![
            vec![NativeEvent::Key(NativeKey::Return)],
            vec![NativeEvent::Key(NativeKey::Up)],
            vec![NativeEvent::Quit],
        ]);
        run_with_host(Session::new(program), Box::new(host)).unwrap();
        let scales = scales.borrow();
        assert_eq!(&*scales, &[1.0, 1.1]);
        let frames = frames.borrow();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].ui_scale, 1.0);
        assert_eq!(frames[1].ui_scale, 1.1);
    }
}
