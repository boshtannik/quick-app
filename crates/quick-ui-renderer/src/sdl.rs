//! Experimental SDL2-native window, input loop and canvas (no Slint).

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::time::Duration;

use quick_ui_bridge::{ClientAction, ItemState, Session, UiState};
use quick_ui_compiler::Program;

use crate::canvas::{Canvas, Color, Rect};
use crate::draw::draw_ui;

type SdlWindow = c_void;
type SdlRenderer = c_void;

const SDL_INIT_VIDEO: u32 = 0x0000_0020;
const SDL_WINDOWPOS_CENTERED: c_int = 0x2FFF_0000;
const SDL_WINDOW_SHOWN: u32 = 0x0000_0004;
const SDL_WINDOW_RESIZABLE: u32 = 0x0000_0020;
const SDL_RENDERER_ACCELERATED: u32 = 0x0000_0002;
const SDL_RENDERER_PRESENTVSYNC: u32 = 0x0000_0004;
const SDL_BLENDMODE_BLEND: c_int = 1;

const SDL_QUIT: u32 = 0x100;
const SDL_WINDOWEVENT: u32 = 0x200;
const SDL_KEYDOWN: u32 = 0x300;
const SDL_TEXTINPUT: u32 = 0x303;
const SDL_MOUSEMOTION: u32 = 0x400;
const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
const SDL_MOUSEBUTTONUP: u32 = 0x402;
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
const SDL_SCANCODE_RIGHT: i32 = 79;
const SDL_SCANCODE_LEFT: i32 = 80;
const SDL_SCANCODE_DOWN: i32 = 81;
const SDL_SCANCODE_UP: i32 = 82;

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
    fn SDL_RenderPresent(renderer: *mut SdlRenderer);
    fn SDL_PollEvent(event: *mut SdlEvent) -> c_int;
    fn SDL_Delay(ms: u32);
}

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

#[derive(Clone, Debug)]
pub struct NativeOptions {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub max_fps: Option<u32>,
}

impl Default for NativeOptions {
    fn default() -> Self {
        Self {
            title: "Quick App (SDL2)".to_string(),
            width: 480,
            height: 800,
            max_fps: Some(30),
        }
    }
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
            if SDL_Init(SDL_INIT_VIDEO) != 0 {
                return Err(sdl_error("SDL_Init failed"));
            }
            SDL_SetHint(hint.as_ptr(), disabled.as_ptr());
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

struct SdlCanvas<'a> {
    renderer: &'a mut SdlRenderer,
}

impl Canvas for SdlCanvas<'_> {
    fn fill_rect(&mut self, rect: Rect, color: Color) {
        if rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let rect = SdlRect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
        };
        unsafe {
            SDL_SetRenderDrawColor(self.renderer, color.r, color.g, color.b, color.a);
            SDL_RenderFillRect(self.renderer, &rect);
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

fn editing_text(state: &UiState, id: &str) -> String {
    state
        .items
        .iter()
        .find_map(|item| match item {
            ItemState::Input { id: item_id, text, .. } if item_id == id =>
            {
                Some(text.clone())
            }
            _ => None,
        })
        .unwrap_or_default()
}

fn append_edit(session: &mut Session, text: &str) {
    let state = session.state();
    let Some(id) = state.editing_id.clone() else {
        return;
    };
    let mut value = editing_text(&state, &id);
    value.push_str(text);
    let _ = session.apply(ClientAction::TextEdit { id, text: value });
}

fn backspace_edit(session: &mut Session) {
    let state = session.state();
    let Some(id) = state.editing_id.clone() else {
        return;
    };
    let mut value = editing_text(&state, &id);
    value.pop();
    let _ = session.apply(ClientAction::TextEdit { id, text: value });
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
    let mut width = options.width as i32;
    let mut height = options.height as i32;
    let mut swipe = Swipe::default();
    let mut dirty = true;
    let mut actions = Vec::new();
    let mut quit = false;
    let frame_interval = options
        .max_fps
        .filter(|fps| *fps > 0)
        .map(|fps| Duration::from_secs_f64(1.0 / f64::from(fps)));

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
                            width = window.data1.max(1);
                            height = window.data2.max(1);
                            dirty = true;
                        }
                        SDL_WINDOWEVENT_CLOSE => quit = true,
                        _ => {}
                    }
                }
                SDL_KEYDOWN => {
                    let key: SdlKeyboardEvent = unsafe { cast_event(&event) };
                    if session.state().editing_id.is_some() {
                        match key.keysym.scancode {
                            SDL_SCANCODE_BACKSPACE => backspace_edit(&mut session),
                            SDL_SCANCODE_ESCAPE => actions.push(ClientAction::Bad),
                            _ => {}
                        }
                    } else if let Some(action) = map_key(key.keysym.scancode) {
                        actions.push(action);
                    }
                }
                SDL_TEXTINPUT => {
                    if session.state().editing_id.is_some() {
                        let input: SdlTextInputEvent = unsafe { cast_event(&event) };
                        let text = unsafe { CStr::from_ptr(input.text.as_ptr() as *const c_char) }
                            .to_string_lossy()
                            .into_owned();
                        append_edit(&mut session, &text);
                    }
                }
                SDL_MOUSEBUTTONDOWN => {
                    let button: SdlMouseButtonEvent = unsafe { cast_event(&event) };
                    if button.button == SDL_BUTTON_LEFT {
                        swipe.down(button.x as f32, button.y as f32);
                    }
                }
                SDL_MOUSEMOTION => {
                    let motion: SdlMouseMotionEvent = unsafe { cast_event(&event) };
                    if swipe.tracking {
                        swipe.movement(motion.x as f32, motion.y as f32, &mut actions);
                    }
                }
                SDL_MOUSEBUTTONUP => {
                    let button: SdlMouseButtonEvent = unsafe { cast_event(&event) };
                    if button.button == SDL_BUTTON_LEFT {
                        swipe.up(button.x as f32, button.y as f32, &mut actions);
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

        for action in actions.drain(..) {
            let result = session.apply(action);
            dirty = true;
            if result.state.quit {
                quit = true;
                break;
            }
        }

        if dirty && !quit {
            let state = session.state();
            let mut canvas = SdlCanvas {
                renderer: unsafe { &mut *context.renderer },
            };
            unsafe {
                SDL_SetRenderDrawColor(context.renderer, 0, 0, 0, 255);
                SDL_RenderClear(context.renderer);
            }
            draw_ui(&mut canvas, &state, width, height);
            unsafe {
                SDL_RenderPresent(context.renderer);
            }
            dirty = false;
        }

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
    Ok(())
}
