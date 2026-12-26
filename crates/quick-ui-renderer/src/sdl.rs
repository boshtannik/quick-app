//! SDL2 window, input and canvas backend implementing [`NativeHost`].

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::time::Duration;

use quick_ui_bridge::{Session, UiState};
use quick_ui_compiler::Program;

use crate::canvas::{Canvas, Color, Rect, TextAlign};
use crate::draw::{draw_ui_with_caret, Caret};
use crate::font;
use crate::native::{self, NativeEvent, NativeHost, NativeKey, NativeOptions};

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

const WINDOW_ICON_BMP: &[u8] = include_bytes!("../../../assets/icons/quick-ui.bmp");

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
    fn SDL_CreateWindow(
        title: *const c_char,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        flags: u32,
    ) -> *mut SdlWindow;
    fn SDL_DestroyWindow(window: *mut SdlWindow);
    fn SDL_CreateRenderer(
        window: *mut SdlWindow,
        index: c_int,
        flags: u32,
    ) -> *mut SdlRenderer;
    fn SDL_DestroyRenderer(renderer: *mut SdlRenderer);
    fn SDL_SetRenderDrawBlendMode(renderer: *mut SdlRenderer, blend_mode: c_int) -> c_int;
    fn SDL_SetRenderDrawColor(
        renderer: *mut SdlRenderer,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    ) -> c_int;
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
    fn SDL_SetTextureScaleMode(texture: *mut SdlTexture, scale_mode: c_int) -> c_int;
    fn SDL_SetTextureColorMod(texture: *mut SdlTexture, r: u8, g: u8, b: u8) -> c_int;
    fn SDL_UpdateTexture(
        texture: *mut SdlTexture,
        rect: *const c_void,
        pixels: *const c_void,
        pitch: c_int,
    ) -> c_int;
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

fn logical_size(width: i32, height: i32, scale: f32) -> (i32, i32) {
    if width <= 0 || height <= 0 {
        return (1, 1);
    }
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    (
        ((width as f32 / scale).floor() as i32).max(1),
        ((height as f32 / scale).floor() as i32).max(1),
    )
}

fn map_scancode(scancode: i32) -> Option<NativeKey> {
    match scancode {
        SDL_SCANCODE_RETURN => Some(NativeKey::Return),
        SDL_SCANCODE_ESCAPE => Some(NativeKey::Escape),
        SDL_SCANCODE_BACKSPACE => Some(NativeKey::Backspace),
        SDL_SCANCODE_DELETE => Some(NativeKey::Delete),
        SDL_SCANCODE_HOME => Some(NativeKey::Home),
        SDL_SCANCODE_END => Some(NativeKey::End),
        SDL_SCANCODE_LEFT => Some(NativeKey::Left),
        SDL_SCANCODE_RIGHT => Some(NativeKey::Right),
        SDL_SCANCODE_UP => Some(NativeKey::Up),
        SDL_SCANCODE_DOWN => Some(NativeKey::Down),
        SDL_SCANCODE_A => Some(NativeKey::Character('a')),
        SDL_SCANCODE_D => Some(NativeKey::Character('d')),
        SDL_SCANCODE_H => Some(NativeKey::Character('h')),
        SDL_SCANCODE_J => Some(NativeKey::Character('j')),
        SDL_SCANCODE_K => Some(NativeKey::Character('k')),
        SDL_SCANCODE_L => Some(NativeKey::Character('l')),
        SDL_SCANCODE_S => Some(NativeKey::Character('s')),
        SDL_SCANCODE_W => Some(NativeKey::Character('w')),
        _ => None,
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
            SDL_SetTextureScaleMode(texture, 1);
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

struct SdlCanvas<'a> {
    renderer: &'a mut SdlRenderer,
    scale: f32,
    glyphs: &'a mut GlyphCache,
}

impl Canvas for SdlCanvas<'_> {
    fn fill_rect(&mut self, rect: Rect, color: Color) {
        if rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let scale = self.scale.max(0.01);
        let left = (rect.x as f32 * scale).round() as i32;
        let top = (rect.y as f32 * scale).round() as i32;
        let right = ((rect.x + rect.w) as f32 * scale).round() as i32;
        let bottom = ((rect.y + rect.h) as f32 * scale).round() as i32;
        let rect = SdlRect {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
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
        let physical_scale = self.scale.max(0.01);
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
                        SDL_RenderCopy(self.renderer, glyph.texture, std::ptr::null(), &dest);
                    }
                }
            }
            pen_x += info.advance_logical * physical_scale;
        }
    }
}

struct SdlHost {
    context: SdlContext,
    glyphs: GlyphCache,
    physical_width: i32,
    physical_height: i32,
    scale: u32,
    ui_scale: f32,
}

impl SdlHost {
    fn new(options: &NativeOptions) -> Result<Self, String> {
        let context = SdlContext::new(options)?;
        let glyphs = GlyphCache::new(context.renderer);
        Ok(Self {
            context,
            glyphs,
            physical_width: options.width as i32,
            physical_height: options.height as i32,
            scale: options.scale.max(1),
            ui_scale: 1.0,
        })
    }
}

impl Drop for SdlHost {
    fn drop(&mut self) {
        self.glyphs.clear();
    }
}

impl NativeHost for SdlHost {
    fn logical_size(&self) -> (i32, i32) {
        logical_size(
            self.physical_width,
            self.physical_height,
            self.scale as f32 * self.ui_scale,
        )
    }

    fn set_ui_scale(&mut self, scale: f32) {
        self.ui_scale = if scale.is_finite() && scale > 0.0 {
            scale.clamp(0.25, 4.0)
        } else {
            1.0
        };
    }

    fn poll_events(&mut self, events: &mut Vec<NativeEvent>) -> Result<(), String> {
        let (mut width, mut height) = self.logical_size();
        loop {
            let mut event: SdlEvent = unsafe { std::mem::zeroed() };
            if unsafe { SDL_PollEvent(&mut event) } == 0 {
                break;
            }
            match event.type_ {
                SDL_QUIT => events.push(NativeEvent::Quit),
                SDL_WINDOWEVENT => {
                    let window: SdlWindowEvent = unsafe { cast_event(&event) };
                    match window.event {
                        SDL_WINDOWEVENT_RESIZED | SDL_WINDOWEVENT_SIZE_CHANGED => {
                            self.physical_width = window.data1.max(1);
                            self.physical_height = window.data2.max(1);
                            let (next_width, next_height) = logical_size(
                                self.physical_width,
                                self.physical_height,
                                self.scale as f32 * self.ui_scale,
                            );
                            width = next_width;
                            height = next_height;
                            events.push(NativeEvent::Resize {
                                width: next_width,
                                height: next_height,
                            });
                        }
                        SDL_WINDOWEVENT_CLOSE => events.push(NativeEvent::Quit),
                        _ => {}
                    }
                }
                SDL_KEYDOWN => {
                    let key: SdlKeyboardEvent = unsafe { cast_event(&event) };
                    if let Some(key) = map_scancode(key.keysym.scancode) {
                        events.push(NativeEvent::Key(key));
                    }
                }
                SDL_TEXTINPUT => {
                    let input: SdlTextInputEvent = unsafe { cast_event(&event) };
                    let text = unsafe { CStr::from_ptr(input.text.as_ptr() as *const c_char) }
                        .to_string_lossy()
                        .into_owned();
                    if !text.is_empty() {
                        events.push(NativeEvent::Text(text));
                    }
                }
                SDL_MOUSEBUTTONDOWN => {
                    let button: SdlMouseButtonEvent = unsafe { cast_event(&event) };
                    if button.button == SDL_BUTTON_LEFT {
                        events.push(NativeEvent::PointerDown {
                            x: button.x as f32 * width as f32 / self.physical_width.max(1) as f32,
                            y: button.y as f32 * height as f32 / self.physical_height.max(1) as f32,
                        });
                    }
                }
                SDL_MOUSEMOTION => {
                    let motion: SdlMouseMotionEvent = unsafe { cast_event(&event) };
                    events.push(NativeEvent::PointerMove {
                        x: motion.x as f32 * width as f32 / self.physical_width.max(1) as f32,
                        y: motion.y as f32 * height as f32 / self.physical_height.max(1) as f32,
                    });
                }
                SDL_MOUSEBUTTONUP => {
                    let button: SdlMouseButtonEvent = unsafe { cast_event(&event) };
                    if button.button == SDL_BUTTON_LEFT {
                        events.push(NativeEvent::PointerUp {
                            x: button.x as f32 * width as f32 / self.physical_width.max(1) as f32,
                            y: button.y as f32 * height as f32 / self.physical_height.max(1) as f32,
                        });
                    }
                }
                SDL_MOUSEWHEEL => {
                    let wheel: SdlMouseWheelEvent = unsafe { cast_event(&event) };
                    if wheel.y != 0 {
                        events.push(NativeEvent::Wheel { notches: wheel.y });
                    }
                }
                SDL_FINGERDOWN => {
                    let finger: SdlTouchFingerEvent = unsafe { cast_event(&event) };
                    events.push(NativeEvent::PointerDown {
                        x: finger.x * width as f32,
                        y: finger.y * height as f32,
                    });
                }
                SDL_FINGERMOTION => {
                    let finger: SdlTouchFingerEvent = unsafe { cast_event(&event) };
                    events.push(NativeEvent::PointerMove {
                        x: finger.x * width as f32,
                        y: finger.y * height as f32,
                    });
                }
                SDL_FINGERUP => {
                    let finger: SdlTouchFingerEvent = unsafe { cast_event(&event) };
                    events.push(NativeEvent::PointerUp {
                        x: finger.x * width as f32,
                        y: finger.y * height as f32,
                    });
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn draw_frame(
        &mut self,
        state: &UiState,
        caret: Option<&Caret>,
        width: i32,
        height: i32,
    ) {
        let mut canvas = SdlCanvas {
            renderer: unsafe { &mut *self.context.renderer },
            scale: self.scale as f32 * self.ui_scale,
            glyphs: &mut self.glyphs,
        };
        unsafe {
            SDL_SetRenderDrawColor(self.context.renderer, 0, 0, 0, 255);
            SDL_RenderClear(self.context.renderer);
        }
        draw_ui_with_caret(&mut canvas, state, width, height, caret);
        unsafe {
            SDL_RenderPresent(self.context.renderer);
        }
    }

    fn sleep(&mut self, duration: Duration) {
        let ms = duration
            .as_millis()
            .min(u128::from(u32::MAX))
            .max(1) as u32;
        unsafe { SDL_Delay(ms) };
    }
}

pub fn run_native(program: Program, options: NativeOptions) -> Result<(), String> {
    let host = SdlHost::new(&options)?;
    native::run_with_host(Session::new(program), Box::new(host))
}

pub fn run_with_session(session: Session, options: NativeOptions) -> Result<(), String> {
    let host = SdlHost::new(&options)?;
    native::run_with_host(session, Box::new(host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_and_maps_sdl_input() {
        assert_eq!(logical_size(720, 1280, 3.0), (240, 426));
        assert_eq!(logical_size(480, 800, 1.0), (480, 800));
        assert_eq!(logical_size(720, 1280, 4.5), (160, 284));
        assert_eq!(logical_size(0, 0, 0.0), (1, 1));
        assert_eq!(map_scancode(SDL_SCANCODE_RETURN), Some(NativeKey::Return));
        assert_eq!(map_scancode(SDL_SCANCODE_DOWN), Some(NativeKey::Down));
        assert_eq!(map_scancode(SDL_SCANCODE_D), Some(NativeKey::Character('d')));
    }
}
