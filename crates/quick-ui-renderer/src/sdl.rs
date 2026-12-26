//! SDL2-native window, input loop and canvas.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::time::Duration;

use quick_app_core::VibrationStrength as CoreVibrationStrength;
use quick_ui_bridge::{ClientAction, ItemState, Session, SoundName, UiState};
use quick_ui_compiler::Program;
use quick_ui_platform::audio::{self, Sound};
use quick_ui_platform::feedback::{self, VibrationStrength};
use quick_ui_platform::ime::{ImeEvent, ImeInputType, ImeKey, ImeProperties, MaliitBridge};

use crate::canvas::{Canvas, Color, Rect, TextAlign};
use crate::draw::{draw_ui_with_caret, Caret};
use crate::font;

type SdlWindow = c_void;
type SdlRenderer = c_void;
type SdlTexture = c_void;

const SDL_INIT_VIDEO: u32 = 0x0000_0020;
const SDL_WINDOWPOS_CENTERED: c_int = 0x2FFF_0000;
const SDL_WINDOW_SHOWN: u32 = 0x0000_0004;
const SDL_WINDOW_RESIZABLE: u32 = 0x0000_0020;
const SDL_RENDERER_ACCELERATED: u32 = 0x0000_0002;
const SDL_RENDERER_PRESENTVSYNC: u32 = 0x0000_0004;
const SDL_BLENDMODE_BLEND: c_int = 1;
const SDL_TEXTUREACCESS_STATIC: c_int = 0;
/// `SDL_PIXELFORMAT_RGBA32` on little-endian targets (RGBA byte order).
const SDL_PIXELFORMAT_RGBA32: u32 = 376_840_196;

const SDL_QUIT: u32 = 0x100;
const SDL_WINDOWEVENT: u32 = 0x200;
const SDL_KEYDOWN: u32 = 0x300;
const SDL_TEXTINPUT: u32 = 0x303;
const SDL_MOUSEMOTION: u32 = 0x400;
const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
const SDL_MOUSEBUTTONUP: u32 = 0x402;
const SDL_MOUSEWHEEL: u32 = 0x403;
const SDL_FINGERDOWN: u32 = 0x700;
const SDL_FINGERUP: u32 = 0x701;
const SDL_FINGERMOTION: u32 = 0x702;

const SDL_WINDOWEVENT_RESIZED: u8 = 5;
const SDL_WINDOWEVENT_SIZE_CHANGED: u8 = 6;
const SDL_WINDOWEVENT_CLOSE: u8 = 14;
const SDL_BUTTON_LEFT: u8 = 1;

const SDL_SCANCODE_A: i32 = 4;
const SDL_SCANCODE_D: i32 = 7;
const SDL_SCANCODE_H: i32 = 11;
const SDL_SCANCODE_J: i32 = 13;
const SDL_SCANCODE_K: i32 = 14;
const SDL_SCANCODE_L: i32 = 15;
const SDL_SCANCODE_S: i32 = 22;
const SDL_SCANCODE_W: i32 = 26;
const SDL_SCANCODE_RETURN: i32 = 40;
const SDL_SCANCODE_ESCAPE: i32 = 41;
const SDL_SCANCODE_BACKSPACE: i32 = 42;
const SDL_SCANCODE_DELETE: i32 = 76;
const SDL_SCANCODE_END: i32 = 77;
const SDL_SCANCODE_RIGHT: i32 = 79;
const SDL_SCANCODE_LEFT: i32 = 80;
const SDL_SCANCODE_DOWN: i32 = 81;
const SDL_SCANCODE_UP: i32 = 82;
const SDL_SCANCODE_HOME: i32 = 74;

const SWIPE_STEP: f32 = 24.0;
const POLL_DELAY_MS: u32 = 16;

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlEvent {
    type_: u32,
    padding: [u8; 56],
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlKeysym {
    scancode: i32,
    sym: i32,
    mode: u16,
    unused: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlKeyboardEvent {
    type_: u32,
    timestamp: u32,
    window_id: u32,
    state: u8,
    repeat: u8,
    padding: [u8; 2],
    keysym: SdlKeysym,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlTextInputEvent {
    type_: u32,
    timestamp: u32,
    window_id: u32,
    text: [u8; 32],
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlMouseMotionEvent {
    type_: u32,
    timestamp: u32,
    window_id: u32,
    which: u32,
    state: u32,
    x: i32,
    y: i32,
    xrel: i32,
    yrel: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlMouseButtonEvent {
    type_: u32,
    timestamp: u32,
    window_id: u32,
    which: u32,
    button: u8,
    state: u8,
    clicks: u8,
    padding1: u8,
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlMouseWheelEvent {
    type_: u32,
    timestamp: u32,
    window_id: u32,
    which: u32,
    x: i32,
    y: i32,
    direction: u32,
    precise_x: f32,
    precise_y: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlTouchFingerEvent {
    type_: u32,
    timestamp: u32,
    touch_id: i64,
    finger_id: i64,
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
    pressure: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlWindowEvent {
    type_: u32,
    timestamp: u32,
    window_id: u32,
    event: u8,
    padding1: u8,
    padding2: u8,
    padding3: u8,
    data1: i32,
    data2: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SdlRect {
    x: c_int,
    y: c_int,
    w: c_int,
    h: c_int,
}

#[link(name = "SDL2")]
extern "C" {
    fn SDL_Init(flags: u32) -> c_int;
    fn SDL_Quit();
    fn SDL_GetError() -> *const c_char;
    fn SDL_SetHint(name: *const c_char, value: *const c_char) -> c_int;
    fn SDL_CreateWindow(title: *const c_char, x: c_int, y: c_int, w: c_int, h: c_int, flags: u32) -> *mut SdlWindow;
    fn SDL_DestroyWindow(window: *mut SdlWindow);
    fn SDL_CreateRenderer(window: *mut SdlWindow, index: c_int, flags: u32) -> *mut SdlRenderer;
    fn SDL_DestroyRenderer(renderer: *mut SdlRenderer);
    fn SDL_SetRenderDrawBlendMode(renderer: *mut SdlRenderer, blend_mode: c_int) -> c_int;
    fn SDL_SetRenderDrawColor(renderer: *mut SdlRenderer, r: u8, g: u8, b: u8, a: u8) -> c_int;
    fn SDL_RenderClear(renderer: *mut SdlRenderer) -> c_int;
    fn SDL_RenderFillRect(renderer: *mut SdlRenderer, rect: *const SdlRect) -> c_int;
    fn SDL_RenderCopy(
        renderer: *mut SdlRenderer,
        texture: *mut SdlTexture,
        srcrect: *const SdlRect,
        dstrect: *const SdlRect,
    ) -> c_int;
    fn SDL_RenderPresent(renderer: *mut SdlRenderer);
    fn SDL_PollEvent(event: *mut SdlEvent) -> c_int;
    fn SDL_Delay(ms: u32);
    fn SDL_RWFromConstMem(mem: *const c_void, size: c_int) -> *mut c_void;
    fn SDL_LoadBMP_RW(src: *mut c_void, freesrc: c_int) -> *mut c_void;
    fn SDL_SetWindowIcon(window: *mut SdlWindow, icon: *mut c_void);
    fn SDL_FreeSurface(surface: *mut c_void);
    fn SDL_CreateTexture(
        renderer: *mut SdlRenderer,
        format: u32,
        access: c_int,
        w: c_int,
        h: c_int,
    ) -> *mut SdlTexture;
    fn SDL_DestroyTexture(texture: *mut SdlTexture);
    fn SDL_SetTextureBlendMode(texture: *mut SdlTexture, blend_mode: c_int) -> c_int;
    fn SDL_SetTextureColorMod(texture: *mut SdlTexture, r: u8, g: u8, b: u8) -> c_int;
    fn SDL_UpdateTexture(
        texture: *mut SdlTexture,
        rect: *const c_void,
        pixels: *const c_void,
        pitch: c_int,
    ) -> c_int;
}

const WINDOW_ICON_BMP: &[u8] = include_bytes!("../../../assets/icons/quick-ui.bmp");

fn sdl_error(prefix: &str) -> String {
    unsafe {
        let pointer = SDL_GetError();
        if pointer.is_null() {
            prefix.to_string()
        } else {
            format!("{prefix}: {}", CStr::from_ptr(pointer).to_string_lossy())
        }
    }
}

unsafe fn cast_event<T: Copy>(event: &SdlEvent) -> T {
    *(&*event as *const SdlEvent as *const T)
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

fn logical_size(width: i32, height: i32, scale: u32) -> (i32, i32) {
    let scale = scale.max(1) as i32;
    ((width / scale).max(1), (height / scale).max(1))
}

struct SdlContext {
    window: *mut SdlWindow,
    renderer: *mut SdlRenderer,
}

impl SdlContext {
    fn new(options: &NativeOptions) -> Result<Self, String> {
        let title = CString::new(options.title.as_str()).map_err(|e| e.to_string())?;
        let hint = CString::new("SDL_TOUCH_MOUSE_EVENTS").map_err(|e| e.to_string())?;
        let disabled = CString::new("0").map_err(|e| e.to_string())?;
        unsafe {
            SDL_SetHint(hint.as_ptr(), disabled.as_ptr());
            if SDL_Init(SDL_INIT_VIDEO) != 0 {
                return Err(sdl_error("SDL_Init failed"));
            }
            let window = SDL_CreateWindow(
                title.as_ptr(),
                SDL_WINDOWPOS_CENTERED,
                SDL_WINDOWPOS_CENTERED,
                options.width as c_int,
                options.height as c_int,
                SDL_WINDOW_SHOWN | SDL_WINDOW_RESIZABLE,
            );
            if window.is_null() {
                SDL_Quit();
                return Err(sdl_error("SDL_CreateWindow failed"));
            }
            let icon_rw = SDL_RWFromConstMem(
                WINDOW_ICON_BMP.as_ptr().cast(),
                WINDOW_ICON_BMP.len() as c_int,
            );
            if !icon_rw.is_null() {
                let icon = SDL_LoadBMP_RW(icon_rw, 1);
                if !icon.is_null() {
                    SDL_SetWindowIcon(window, icon);
                    SDL_FreeSurface(icon);
                }
            }
            let mut renderer = SDL_CreateRenderer(
                window,
                -1,
                SDL_RENDERER_ACCELERATED | SDL_RENDERER_PRESENTVSYNC,
            );
            if renderer.is_null() {
                renderer = SDL_CreateRenderer(window, -1, 0);
            }
            if renderer.is_null() {
                let error = sdl_error("SDL_CreateRenderer failed");
                SDL_DestroyWindow(window);
                SDL_Quit();
                return Err(error);
            }
            SDL_SetRenderDrawBlendMode(renderer, SDL_BLENDMODE_BLEND);
            Ok(Self { window, renderer })
        }
    }
}

impl Drop for SdlContext {
    fn drop(&mut self) {
        unsafe {
            if !self.renderer.is_null() {
                SDL_DestroyRenderer(self.renderer);
            }
            if !self.window.is_null() {
                SDL_DestroyWindow(self.window);
            }
            SDL_Quit();
        }
    }
}

struct CachedGlyph {
    texture: *mut SdlTexture,
    offset_x: i32,
    offset_y: i32,
    width: i32,
    height: i32,
}

struct GlyphCache {
    renderer: *mut SdlRenderer,
    glyphs: HashMap<(char, i32), Option<CachedGlyph>>,
}

impl GlyphCache {
    fn new(renderer: *mut SdlRenderer) -> Self {
        Self {
            renderer,
            glyphs: HashMap::new(),
        }
    }

    fn get(&mut self, character: char, scale: i32) -> Option<&CachedGlyph> {
        let key = (character, scale);
        if !self.glyphs.contains_key(&key) {
            let glyph = self.create(character, scale);
            self.glyphs.insert(key, glyph);
        }
        self.glyphs.get(&key).and_then(Option::as_ref)
    }

    fn create(&self, character: char, scale: i32) -> Option<CachedGlyph> {
        let glyph = font::glyph(character, scale)?;
        if glyph.width <= 0 || glyph.height <= 0 || glyph.coverage.is_empty() {
            return None;
        }
        let mut pixels = Vec::with_capacity(glyph.coverage.len() * 4);
        for coverage in glyph.coverage {
            pixels.extend_from_slice(&[255, 255, 255, *coverage]);
        }
        unsafe {
            let texture = SDL_CreateTexture(
                self.renderer,
                SDL_PIXELFORMAT_RGBA32,
                SDL_TEXTUREACCESS_STATIC,
                glyph.width,
                glyph.height,
            );
            if texture.is_null() {
                return None;
            }
            SDL_SetTextureBlendMode(texture, SDL_BLENDMODE_BLEND);
            SDL_UpdateTexture(
                texture,
                std::ptr::null(),
                pixels.as_ptr().cast(),
                glyph.width * 4,
            );
            Some(CachedGlyph {
                texture,
                offset_x: glyph.offset_x,
                offset_y: glyph.offset_y,
                width: glyph.width,
                height: glyph.height,
            })
        }
    }

    fn clear(&mut self) {
        for (_, glyph) in self.glyphs.drain() {
            if let Some(glyph) = glyph {
                unsafe {
                    SDL_DestroyTexture(glyph.texture);
                }
            }
        }
    }
}

impl Drop for GlyphCache {
    fn drop(&mut self) {
        self.clear();
    }
}

struct SdlCanvas<'a> {
    renderer: &'a mut SdlRenderer,
    scale: i32,
    glyphs: &'a mut GlyphCache,
}

impl Canvas for SdlCanvas<'_> {
    fn fill_rect(&mut self, rect: Rect, color: Color) {
        if rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let scale = self.scale.max(1);
        let rect = SdlRect {
            x: rect.x * scale,
            y: rect.y * scale,
            w: rect.w * scale,
            h: rect.h * scale,
        };
        unsafe {
            SDL_SetRenderDrawColor(self.renderer, color.r, color.g, color.b, color.a);
            SDL_RenderFillRect(self.renderer, &rect);
        }
    }

    fn draw_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        scale: i32,
        color: Color,
        align: TextAlign,
    ) {
        if text.is_empty() {
            return;
        }
        let physical_scale = self.scale.max(1) as f32;
        let atlas_scale = font::device_scale().max(1) as f32;
        let glyph_scale = physical_scale / atlas_scale;
        let width = font::text_width(text, scale);
        let start_x = match align {
            TextAlign::Left => x,
            TextAlign::Center => x - width / 2,
            TextAlign::Right => x - width,
        };
        let baseline_y =
            y as f32 * physical_scale + font::ascent_physical(scale) * glyph_scale;
        let mut pen_x = start_x as f32 * physical_scale;
        for character in text.chars() {
            if character == '\n' {
                pen_x = start_x as f32 * physical_scale;
                continue;
            }
            let Some(info) = font::glyph(character, scale) else {
                continue;
            };
            if !character.is_whitespace() && character != '\r' && !info.coverage.is_empty() {
                if let Some(glyph) = self.glyphs.get(character, scale) {
                    unsafe {
                        SDL_SetTextureColorMod(glyph.texture, color.r, color.g, color.b);
                        let dest = SdlRect {
                            x: pen_x.round() as i32
                                + (glyph.offset_x as f32 * glyph_scale).round() as i32,
                            y: baseline_y.round() as i32
                                + (glyph.offset_y as f32 * glyph_scale).round() as i32,
                            w: (glyph.width as f32 * glyph_scale).round().max(1.0) as i32,
                            h: (glyph.height as f32 * glyph_scale).round().max(1.0) as i32,
                        };
                        SDL_RenderCopy(
                            self.renderer,
                            glyph.texture,
                            std::ptr::null(),
                            &dest,
                        );
                    }
                }
            }
            pen_x += info.advance_logical * physical_scale;
        }
    }
}

#[derive(Default)]
struct Swipe {
    tracking: bool,
    horizontal: bool,
    vertical: bool,
    start_x: f32,
    start_y: f32,
    last_steps: i32,
}

impl Swipe {
    fn down(&mut self, x: f32, y: f32) {
        self.tracking = true;
        self.horizontal = false;
        self.vertical = false;
        self.start_x = x;
        self.start_y = y;
        self.last_steps = 0;
    }

    fn movement(&mut self, x: f32, y: f32, actions: &mut Vec<ClientAction>) {
        if !self.tracking {
            return;
        }
        let dx = x - self.start_x;
        let dy = y - self.start_y;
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
            let dx = x - self.start_x;
            if dx.abs() >= SWIPE_STEP {
                actions.push(if dx > 0.0 {
                    ClientAction::Good
                } else {
                    ClientAction::Bad
                });
            }
        }
        let _ = y;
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
    sync_editor_from_state(
        &result.state,
        editor,
        bridge,
        ime_active,
        ime_dirty,
    );
    *dirty = true;
    result.state.quit
}

fn map_key(scancode: i32) -> Option<ClientAction> {
    match scancode {
        SDL_SCANCODE_RETURN | SDL_SCANCODE_RIGHT | SDL_SCANCODE_D | SDL_SCANCODE_L => {
            Some(ClientAction::Good)
        }
        SDL_SCANCODE_ESCAPE | SDL_SCANCODE_LEFT | SDL_SCANCODE_BACKSPACE | SDL_SCANCODE_A
        | SDL_SCANCODE_H => Some(ClientAction::Bad),
        SDL_SCANCODE_DOWN | SDL_SCANCODE_S | SDL_SCANCODE_J => {
            Some(ClientAction::SelectBy { delta: 1 })
        }
        SDL_SCANCODE_UP | SDL_SCANCODE_W | SDL_SCANCODE_K => {
            Some(ClientAction::SelectBy { delta: -1 })
        }
        _ => None,
    }
}

pub fn run_native(program: Program, options: NativeOptions) -> Result<(), String> {
    run_with_session(Session::new(program), options)
}

pub fn run_with_session(mut session: Session, options: NativeOptions) -> Result<(), String> {
    let context = SdlContext::new(&options)?;
    let scale = options.scale.max(1);
    let mut physical_width = options.width as i32;
    let mut physical_height = options.height as i32;
    let (mut width, mut height) = logical_size(physical_width, physical_height, scale);
    let mut glyphs = GlyphCache::new(context.renderer);
    let mut swipe = Swipe::default();
    let mut dirty = true;
    let mut actions = Vec::new();
    let mut quit = false;
    let mut editor: Option<Editor> = None;
    let mut bridge = MaliitBridge::new();
    let mut ime_active = false;
    let mut ime_dirty = false;
    sync_platform(&session);

    while !quit {
        let frame_start = std::time::Instant::now();
        loop {
            let mut event: SdlEvent = unsafe { std::mem::zeroed() };
            if unsafe { SDL_PollEvent(&mut event) } == 0 {
                break;
            }
            match event.type_ {
                SDL_QUIT => quit = true,
                SDL_WINDOWEVENT => {
                    let window: SdlWindowEvent = unsafe { cast_event(&event) };
                    match window.event {
                        SDL_WINDOWEVENT_RESIZED | SDL_WINDOWEVENT_SIZE_CHANGED => {
                            physical_width = window.data1.max(1);
                            physical_height = window.data2.max(1);
                            let (next_width, next_height) =
                                logical_size(physical_width, physical_height, scale);
                            width = next_width;
                            height = next_height;
                            dirty = true;
                        }
                        SDL_WINDOWEVENT_CLOSE => quit = true,
                        _ => {}
                    }
                }
                SDL_KEYDOWN => {
                    let key: SdlKeyboardEvent = unsafe { cast_event(&event) };
                    if let Some(ed) = editor.as_mut() {
                        let mut edited = false;
                        match key.keysym.scancode {
                            SDL_SCANCODE_ESCAPE => actions.push(ClientAction::Bad),
                            SDL_SCANCODE_BACKSPACE => {
                                if ed.backspace() {
                                    edited = true;
                                }
                            }
                            SDL_SCANCODE_DELETE => {
                                if ed.delete() {
                                    edited = true;
                                }
                            }
                            SDL_SCANCODE_LEFT => ed.move_left(),
                            SDL_SCANCODE_RIGHT => ed.move_right(),
                            SDL_SCANCODE_HOME => ed.cursor = 0,
                            SDL_SCANCODE_END => ed.cursor = ed.text.len(),
                            SDL_SCANCODE_RETURN if ed.multiline => {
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
                    } else if let Some(action) = map_key(key.keysym.scancode) {
                        actions.push(action);
                    }
                }
                SDL_TEXTINPUT => {
                    if let Some(ed) = editor.as_mut() {
                        let input: SdlTextInputEvent = unsafe { cast_event(&event) };
                        let text = unsafe { CStr::from_ptr(input.text.as_ptr() as *const c_char) }
                            .to_string_lossy()
                            .into_owned();
                        if ed.insert(&text) {
                            send_editor(&mut session, ed);
                            ime_dirty = true;
                            dirty = true;
                        }
                    }
                }
                SDL_MOUSEBUTTONDOWN => {
                    let button: SdlMouseButtonEvent = unsafe { cast_event(&event) };
                    if button.button == SDL_BUTTON_LEFT {
                        swipe.down(
                            button.x as f32 * width as f32 / physical_width.max(1) as f32,
                            button.y as f32 * height as f32 / physical_height.max(1) as f32,
                        );
                    }
                }
                SDL_MOUSEMOTION => {
                    let motion: SdlMouseMotionEvent = unsafe { cast_event(&event) };
                    if swipe.tracking {
                        swipe.movement(
                            motion.x as f32 * width as f32 / physical_width.max(1) as f32,
                            motion.y as f32 * height as f32 / physical_height.max(1) as f32,
                            &mut actions,
                        );
                    }
                }
                SDL_MOUSEBUTTONUP => {
                    let button: SdlMouseButtonEvent = unsafe { cast_event(&event) };
                    if button.button == SDL_BUTTON_LEFT {
                        swipe.up(
                            button.x as f32 * width as f32 / physical_width.max(1) as f32,
                            button.y as f32 * height as f32 / physical_height.max(1) as f32,
                            &mut actions,
                        );
                    }
                }
                SDL_MOUSEWHEEL => {
                    let wheel: SdlMouseWheelEvent = unsafe { cast_event(&event) };
                    if wheel.y != 0 {
                        actions.push(ClientAction::SelectBy { delta: -wheel.y });
                    }
                }
                SDL_FINGERDOWN => {
                    let finger: SdlTouchFingerEvent = unsafe { cast_event(&event) };
                    swipe.down(finger.x * width as f32, finger.y * height as f32);
                }
                SDL_FINGERMOTION => {
                    let finger: SdlTouchFingerEvent = unsafe { cast_event(&event) };
                    swipe.movement(
                        finger.x * width as f32,
                        finger.y * height as f32,
                        &mut actions,
                    );
                }
                SDL_FINGERUP => {
                    let finger: SdlTouchFingerEvent = unsafe { cast_event(&event) };
                    swipe.up(
                        finger.x * width as f32,
                        finger.y * height as f32,
                        &mut actions,
                    );
                }
                _ => {}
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

        update_ime(&editor, &mut bridge, &mut ime_active, &mut ime_dirty);

        if dirty && !quit {
            let state = session.state();
            let caret = editor.as_ref().map(|ed| Caret {
                id: ed.id.clone(),
                byte: ed.cursor,
            });
            let mut canvas = SdlCanvas {
                renderer: unsafe { &mut *context.renderer },
                scale: scale as i32,
                glyphs: &mut glyphs,
            };
            unsafe {
                SDL_SetRenderDrawColor(context.renderer, 0, 0, 0, 255);
                SDL_RenderClear(context.renderer);
            }
            draw_ui_with_caret(&mut canvas, &state, width, height, caret.as_ref());
            unsafe {
                SDL_RenderPresent(context.renderer);
            }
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
                unsafe { SDL_Delay(remaining.as_millis().max(1) as u32) };
            }
        } else {
            unsafe { SDL_Delay(POLL_DELAY_MS) };
        }
    }
    glyphs.clear();
    bridge.stop();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn maps_keyboard_and_logical_scaling() {
        assert_eq!(map_key(SDL_SCANCODE_RETURN), Some(ClientAction::Good));
        assert_eq!(map_key(SDL_SCANCODE_ESCAPE), Some(ClientAction::Bad));
        assert_eq!(
            map_key(SDL_SCANCODE_DOWN),
            Some(ClientAction::SelectBy { delta: 1 })
        );
        assert_eq!(logical_size(720, 1280, 3), (240, 426));
        assert_eq!(logical_size(480, 800, 1), (480, 800));
        assert_eq!(logical_size(0, 0, 0), (1, 1));
    }

}
