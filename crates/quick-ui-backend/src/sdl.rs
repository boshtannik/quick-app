//! SDL2 host for the standalone Slint platform: window, OpenGL context, input,
//! and clipboard. SDL2 owns the host window; Slint's FemtoVG GPU renderer draws
//! directly to the OpenGL framebuffer.

use crate::{
    ime::{ImeEvent, KeyboardArea, MaliitBridge},
    window::{ProxyEvent, SdlWindowAdapter},
    RuntimeOptions,
};
use i_slint_core::{
    animations::Instant as SlintInstant,
    api::{LogicalPosition, LogicalSize, PhysicalSize},
    input::{InternalKeyEvent, KeyEventType, TouchPhase},
    items::KeyEvent,
    lengths::LogicalPoint,
    platform::{InternalEvent, WindowEvent},
    window::WindowInner,
};
use slint::{
    platform::{femtovg_renderer::OpenGLInterface, Key},
    SharedString,
};
use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_int, c_void, CStr, CString},
    num::NonZeroU32,
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};

type SdlWindow = c_void;
type SdlGlContext = c_void;

const SDL_INIT_VIDEO: u32 = 0x0000_0020;
const SDL_WINDOWPOS_CENTERED: c_int = 0x2FFF_0000;
const SDL_WINDOW_OPENGL: u32 = 0x0000_0002;
const SDL_WINDOW_ALLOW_HIGHDPI: u32 = 0x0000_2000;
const SDL_WINDOW_SHOWN: u32 = 0x0000_0004;

const SDL_GL_DOUBLEBUFFER: c_int = 5;
const SDL_GL_DOUBLEBUFFER_ENABLED: c_int = 1;
const SDL_GL_VSYNC_INTERVAL: c_int = 1;

#[cfg(target_arch = "aarch64")]
const SDL_GL_CONTEXT_MAJOR_VERSION: c_int = 17;
#[cfg(target_arch = "aarch64")]
const SDL_GL_CONTEXT_MINOR_VERSION: c_int = 18;
#[cfg(target_arch = "aarch64")]
const SDL_GL_CONTEXT_PROFILE_MASK: c_int = 21;
#[cfg(target_arch = "aarch64")]
const SDL_GL_CONTEXT_PROFILE_ES: c_int = 0x0004;
#[cfg(target_arch = "aarch64")]
const SAILFISH_GLES_MAJOR: c_int = 2;
#[cfg(target_arch = "aarch64")]
const SAILFISH_GLES_MINOR: c_int = 0;

const SDL_QUIT: u32 = 0x100;
const SDL_WINDOWEVENT: u32 = 0x200;
const SDL_KEYDOWN: u32 = 0x300;
const SDL_KEYUP: u32 = 0x301;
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
const SDL_WINDOWEVENT_FOCUS_GAINED: u8 = 12;
const SDL_WINDOWEVENT_FOCUS_LOST: u8 = 13;
const SDL_WINDOWEVENT_CLOSE: u8 = 14;

const SDL_BUTTON_LEFT: u8 = 1;
const SDL_SCANCODE_RETURN: i32 = 40;
const SDL_SCANCODE_ESCAPE: i32 = 41;
const SDL_SCANCODE_BACKSPACE: i32 = 42;
const SDL_SCANCODE_TAB: i32 = 43;
const SDL_SCANCODE_DELETE: i32 = 76;
const SDL_SCANCODE_HOME: i32 = 74;
const SDL_SCANCODE_PAGEUP: i32 = 75;
const SDL_SCANCODE_END: i32 = 77;
const SDL_SCANCODE_RIGHT: i32 = 79;
const SDL_SCANCODE_LEFT: i32 = 80;
const SDL_SCANCODE_DOWN: i32 = 81;
const SDL_SCANCODE_UP: i32 = 82;
const SDL_SCANCODE_PAGEDOWN: i32 = 78;

/// Logical distance per mouse-wheel notch on desktop.
const MOUSE_WHEEL_STEP: f32 = 48.0;
const SDL_HINT_TOUCH_MOUSE_EVENTS: &str = "SDL_TOUCH_MOUSE_EVENTS";
const SDL_HINT_TOUCH_MOUSE_EVENTS_DISABLED: &str = "0";
const SDL_HINT_ENABLED: i32 = 1;

/// Stored in [`MAX_FPS`] when no software frame limiter is active; vsync still
/// gates presentation.
const UNLIMITED_MAX_FPS: u32 = 0;
static MAX_FPS: AtomicU32 = AtomicU32::new(UNLIMITED_MAX_FPS);

/// Change the software frame-rate cap while the platform is running.
pub(crate) fn set_max_fps(max_fps: Option<u32>) {
    let fps = max_fps.filter(|fps| *fps > 0).unwrap_or(UNLIMITED_MAX_FPS);
    MAX_FPS.store(fps, Ordering::Relaxed);
}

fn frame_interval_for_max_fps() -> Option<Duration> {
    let fps = MAX_FPS.load(Ordering::Relaxed);
    (fps != UNLIMITED_MAX_FPS).then(|| Duration::from_secs(1) / fps)
}

/// Idle wait on desktop, where SDL events wake the loop immediately.
const DESKTOP_IDLE_WAIT: Duration = Duration::from_millis(250);
/// Maliit callbacks enqueue events from the zbus thread, so poll them closely.
const SAILFISH_IME_POLL_WAIT: Duration = Duration::from_millis(16);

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

#[link(name = "SDL2")]
extern "C" {
    fn SDL_Init(flags: u32) -> c_int;
    fn SDL_Quit();
    fn SDL_GetError() -> *const c_char;
    fn SDL_CreateWindow(
        title: *const c_char,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        flags: u32,
    ) -> *mut SdlWindow;
    fn SDL_DestroyWindow(window: *mut SdlWindow);
    fn SDL_ShowWindow(window: *mut SdlWindow);
    fn SDL_HideWindow(window: *mut SdlWindow);
    fn SDL_SetWindowSize(window: *mut SdlWindow, w: c_int, h: c_int);
    fn SDL_SetHint(name: *const c_char, value: *const c_char) -> i32;
    fn SDL_GL_SetAttribute(attr: c_int, value: c_int) -> c_int;
    fn SDL_GL_CreateContext(window: *mut SdlWindow) -> *mut SdlGlContext;
    fn SDL_GL_DeleteContext(context: *mut SdlGlContext);
    fn SDL_GL_MakeCurrent(window: *mut SdlWindow, context: *mut SdlGlContext) -> c_int;
    fn SDL_GL_SwapWindow(window: *mut SdlWindow);
    fn SDL_GL_GetProcAddress(proc_name: *const c_char) -> *const c_void;
    fn SDL_GL_SetSwapInterval(interval: c_int) -> c_int;
    fn SDL_GL_GetDrawableSize(window: *mut SdlWindow, w: *mut c_int, h: *mut c_int);
    fn SDL_PollEvent(event: *mut SdlEvent) -> c_int;
    fn SDL_WaitEventTimeout(event: *mut SdlEvent, timeout: c_int) -> c_int;
    fn SDL_SetClipboardText(text: *const c_char) -> c_int;
    fn SDL_GetClipboardText() -> *mut c_char;
    fn SDL_free(memory: *mut c_void);
    fn SDL_RWFromConstMem(mem: *const c_void, size: c_int) -> *mut c_void;
    fn SDL_LoadBMP_RW(src: *mut c_void, freesrc: c_int) -> *mut c_void;
    fn SDL_SetWindowIcon(window: *mut SdlWindow, icon: *mut c_void);
    fn SDL_FreeSurface(surface: *mut c_void);
}

const WINDOW_ICON_BMP: &[u8] = include_bytes!("../../../assets/icons/quick-ui.bmp");

fn sdl_error(prefix: &str) -> String {
    unsafe {
        let pointer = SDL_GetError();
        if pointer.is_null() {
            return prefix.to_string();
        }
        let message = CStr::from_ptr(pointer).to_string_lossy().into_owned();
        format!("{prefix}: {message}")
    }
}

unsafe fn cast_event<T: Copy>(event: &SdlEvent) -> T {
    *(&*event as *const SdlEvent as *const T)
}

fn set_gl_attribute(attribute: c_int, value: c_int) -> Result<(), String> {
    if unsafe { SDL_GL_SetAttribute(attribute, value) } != 0 {
        Err(sdl_error("SDL_GL_SetAttribute failed"))
    } else {
        Ok(())
    }
}

fn configure_gl_attributes() -> Result<(), String> {
    set_gl_attribute(SDL_GL_DOUBLEBUFFER, SDL_GL_DOUBLEBUFFER_ENABLED)?;
    #[cfg(target_arch = "aarch64")]
    {
        // Sailfish exposes OpenGL ES; FemtoVG supports GLES 2.0.
        set_gl_attribute(SDL_GL_CONTEXT_PROFILE_MASK, SDL_GL_CONTEXT_PROFILE_ES)?;
        set_gl_attribute(SDL_GL_CONTEXT_MAJOR_VERSION, SAILFISH_GLES_MAJOR)?;
        set_gl_attribute(SDL_GL_CONTEXT_MINOR_VERSION, SAILFISH_GLES_MINOR)?;
    }
    Ok(())
}

/// OpenGL context wrapper passed to Slint's FemtoVG renderer. It stays alive
/// behind an `Rc` because the renderer may outlive a window shutdown.
pub(crate) struct SdlGlState {
    window: Cell<*mut SdlWindow>,
    context: Cell<*mut SdlGlContext>,
    alive: Cell<bool>,
}

impl SdlGlState {
    fn new(window: *mut SdlWindow, context: *mut SdlGlContext) -> Self {
        Self {
            window: Cell::new(window),
            context: Cell::new(context),
            alive: Cell::new(true),
        }
    }

    pub(crate) fn shutdown(&self) {
        if !self.alive.replace(false) {
            return;
        }
        let context = self.context.replace(std::ptr::null_mut());
        if !context.is_null() {
            unsafe { SDL_GL_DeleteContext(context) };
        }
        self.window.set(std::ptr::null_mut());
    }
}

unsafe impl OpenGLInterface for SdlGlState {
    fn ensure_current(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if !self.alive.get() {
            return Err("SDL OpenGL context is shut down".to_string().into());
        }
        let window = self.window.get();
        let context = self.context.get();
        if window.is_null() || context.is_null() {
            return Err("SDL OpenGL context is unavailable".to_string().into());
        }
        if unsafe { SDL_GL_MakeCurrent(window, context) } != 0 {
            return Err(sdl_error("SDL_GL_MakeCurrent failed").into());
        }
        Ok(())
    }

    fn swap_buffers(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.alive.get() {
            let window = self.window.get();
            if !window.is_null() {
                unsafe { SDL_GL_SwapWindow(window) };
            }
        }
        Ok(())
    }

    fn resize(
        &self,
        _width: NonZeroU32,
        _height: NonZeroU32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn get_proc_address(&self, name: &CStr) -> *const c_void {
        unsafe { SDL_GL_GetProcAddress(name.as_ptr()) }
    }
}

/// Cloneable handle passed to the renderer; `Rc` itself cannot implement the
/// foreign `OpenGLInterface` trait directly.
pub(crate) struct SdlGlHandle(Rc<SdlGlState>);

unsafe impl OpenGLInterface for SdlGlHandle {
    fn ensure_current(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.0.ensure_current()
    }

    fn swap_buffers(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.0.swap_buffers()
    }

    fn resize(
        &self,
        width: NonZeroU32,
        height: NonZeroU32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.0.resize(width, height)
    }

    fn get_proc_address(&self, name: &CStr) -> *const c_void {
        self.0.get_proc_address(name)
    }
}

/// Height of Maliit's keyboard that actually covers the window, in window
/// pixels. Maliit reports its area in display pixels, and the window is
/// treated as aligned with the top of the display with window pixels mapping
/// 1:1 onto display pixels. Sailfish shrinks the application window to the
/// space above the keyboard, which makes the overlap zero; hosts that keep the
/// window full screen get the full keyboard height.
fn keyboard_overlap_px(window_height_px: u32, area: KeyboardArea) -> f32 {
    if area.is_hidden() {
        return 0.0;
    }
    let window_height = window_height_px as f32;
    (window_height - area.top_px as f32).clamp(0.0, area.height_px as f32)
}

pub(crate) struct SdlHost {
    window: Cell<*mut SdlWindow>,
    gl_state: Rc<SdlGlState>,
    sdl_active: Cell<bool>,
    width: Cell<u32>,
    height: Cell<u32>,
    scale_factor: f32,
    options: RuntimeOptions,
    bridge: Rc<RefCell<MaliitBridge>>,
    adapter: RefCell<Weak<SdlWindowAdapter>>,
    proxy_events: Arc<Mutex<Vec<ProxyEvent>>>,
    quit: Arc<AtomicBool>,
    last_frame: Cell<Option<Instant>>,
    event_clock: Cell<Option<(u32, SlintInstant)>>,
    pointer_position: Cell<LogicalPosition>,
}

impl SdlHost {
    pub(crate) fn new(options: RuntimeOptions) -> Result<Rc<Self>, String> {
        set_max_fps(options.max_fps);
        let title = CString::new(crate::WINDOW_TITLE).map_err(|e| e.to_string())?;
        let disable_touch_mouse_synthesis = CString::new(SDL_HINT_TOUCH_MOUSE_EVENTS)
            .map_err(|e| e.to_string())?;
        let disabled = CString::new(SDL_HINT_TOUCH_MOUSE_EVENTS_DISABLED)
            .map_err(|e| e.to_string())?;
        unsafe {
            // We forward SDL touch events to Slint's native touch path; SDL's
            // synthetic mouse stream would otherwise fight Flickable's touch
            // panning on Sailfish.
            let hint_result = SDL_SetHint(
                disable_touch_mouse_synthesis.as_ptr(),
                disabled.as_ptr(),
            );
            if hint_result != SDL_HINT_ENABLED {
                eprintln!("SDL touch-to-mouse hint not applied");
            }
            if SDL_Init(SDL_INIT_VIDEO) != 0 {
                return Err(sdl_error("SDL_Init failed"));
            }
            if let Err(error) = configure_gl_attributes() {
                SDL_Quit();
                return Err(error);
            }
            let window = SDL_CreateWindow(
                title.as_ptr(),
                SDL_WINDOWPOS_CENTERED,
                SDL_WINDOWPOS_CENTERED,
                options.window_width as c_int,
                options.window_height as c_int,
                SDL_WINDOW_OPENGL | SDL_WINDOW_ALLOW_HIGHDPI | SDL_WINDOW_SHOWN,
            );
            if window.is_null() {
                let error = sdl_error("SDL_CreateWindow failed");
                SDL_Quit();
                return Err(error);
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

            let context = SDL_GL_CreateContext(window);
            if context.is_null() {
                let error = sdl_error("SDL_GL_CreateContext failed");
                SDL_DestroyWindow(window);
                SDL_Quit();
                return Err(error);
            }
            let _ = SDL_GL_SetSwapInterval(SDL_GL_VSYNC_INTERVAL);

            // Use the GPU drawable size, not SDL's logical window size. On
            // high-DPI Wayland these differ, and Slint needs actual pixels.
            let mut drawable_width = options.window_width as c_int;
            let mut drawable_height = options.window_height as c_int;
            SDL_GL_GetDrawableSize(window, &mut drawable_width, &mut drawable_height);
            let width = drawable_width.max(1) as u32;
            let height = drawable_height.max(1) as u32;

            let gl_state = Rc::new(SdlGlState::new(window, context));
            Ok(Rc::new(Self {
                window: Cell::new(window),
                gl_state,
                sdl_active: Cell::new(true),
                width: Cell::new(width),
                height: Cell::new(height),
                scale_factor: options.scale_factor,
                options,
                bridge: Rc::new(RefCell::new(MaliitBridge::new())),
                adapter: RefCell::new(Weak::new()),
                proxy_events: Arc::new(Mutex::new(Vec::new())),
                quit: Arc::new(AtomicBool::new(false)),
                last_frame: Cell::new(None),
                event_clock: Cell::new(None),
                pointer_position: Cell::new(LogicalPosition::new(0.0, 0.0)),
            }))
        }
    }

    pub(crate) fn options(&self) -> RuntimeOptions {
        self.options
    }

    pub(crate) fn gl_state(&self) -> SdlGlHandle {
        SdlGlHandle(self.gl_state.clone())
    }

    pub(crate) fn physical_size(&self) -> PhysicalSize {
        PhysicalSize::new(self.width.get(), self.height.get())
    }

    /// Height of the keyboard that actually covers this window, in window
    /// pixels. Sailfish resizes the application window to the space above the
    /// keyboard, so the overlap is normally zero there; hosts that keep the
    /// window full screen get the full keyboard height.
    pub(crate) fn keyboard_overlap_px(&self) -> f32 {
        let area = self.bridge.borrow().keyboard_area();
        keyboard_overlap_px(self.height.get(), area)
    }

    pub(crate) fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    pub(crate) fn bridge(&self) -> Rc<RefCell<MaliitBridge>> {
        self.bridge.clone()
    }

    pub(crate) fn show_window(&self) {
        let window = self.window.get();
        if !window.is_null() {
            unsafe { SDL_ShowWindow(window) };
        }
    }

    pub(crate) fn hide_window(&self) {
        let window = self.window.get();
        if !window.is_null() {
            unsafe { SDL_HideWindow(window) };
        }
    }

    /// Explicit teardown because Slint owns the platform in a process-global
    /// slot, so `Drop` for `SdlHost` is not guaranteed before `main` returns.
    pub(crate) fn shutdown(&self) {
        self.bridge.borrow_mut().stop();
        self.gl_state.shutdown();
        unsafe {
            let window = self.window.replace(std::ptr::null_mut());
            if !window.is_null() {
                SDL_DestroyWindow(window);
            }
            if self.sdl_active.replace(false) {
                SDL_Quit();
            }
        }
    }

    pub(crate) fn set_window_size(&self, size: PhysicalSize) {
        let window = self.window.get();
        if !window.is_null() {
            unsafe {
                SDL_SetWindowSize(window, size.width as c_int, size.height as c_int);
            }
        }
    }

    pub(crate) fn proxy_events(&self) -> Arc<Mutex<Vec<ProxyEvent>>> {
        self.proxy_events.clone()
    }

    pub(crate) fn quit_flag(&self) -> Arc<AtomicBool> {
        self.quit.clone()
    }

    pub(crate) fn set_adapter(&self, adapter: &Rc<SdlWindowAdapter>) {
        *self.adapter.borrow_mut() = Rc::downgrade(adapter);
    }

    fn adapter(&self) -> Option<Rc<SdlWindowAdapter>> {
        self.adapter.borrow().upgrade()
    }

    pub(crate) fn request_quit(&self) {
        self.quit.store(true, Ordering::Relaxed);
    }

    fn resize(&self, _width: i32, _height: i32) {
        let window = self.window.get();
        if window.is_null() {
            return;
        }
        let mut width = 0;
        let mut height = 0;
        unsafe { SDL_GL_GetDrawableSize(window, &mut width, &mut height) };
        let width = width.max(1) as u32;
        let height = height.max(1) as u32;
        if width == self.width.get() && height == self.height.get() {
            return;
        }
        self.width.set(width);
        self.height.set(height);
        if let Some(adapter) = self.adapter() {
            adapter.window().dispatch_event(WindowEvent::Resized {
                size: LogicalSize::new(
                    width as f32 / self.scale_factor,
                    height as f32 / self.scale_factor,
                ),
            });
            // The compositor resizes the window around the keyboard, so the
            // keyboard/window overlap changes with every resize.
            adapter.update_safe_area();
        }
    }

    /// Map an SDL millisecond timestamp onto Slint's animation clock so
    /// batched touch moves keep accurate velocity for Flickable fling.
    fn slint_event_time(&self, adapter: &SdlWindowAdapter, sdl_timestamp_ms: u32) -> SlintInstant {
        let now = SlintInstant::now(WindowInner::from_pub(adapter.window()).context());
        let (base_sdl, base_slint) = match self.event_clock.get() {
            Some(base) => base,
            None => {
                let base = (sdl_timestamp_ms, now);
                self.event_clock.set(Some(base));
                base
            }
        };
        let elapsed_ms = u64::from(sdl_timestamp_ms.wrapping_sub(base_sdl));
        base_slint + Duration::from_millis(elapsed_ms)
    }

    fn maybe_reactivate(&self, adapter: &SdlWindowAdapter) {
        let mut bridge = self.bridge.borrow_mut();
        if bridge.take_reactivation() {
            if let Some(props) = adapter.last_props.borrow().clone() {
                bridge.show(&props);
            }
        }
    }

    fn handle_event(&self, event: &SdlEvent) {
        let Some(adapter) = self.adapter() else {
            return;
        };
        match event.type_ {
            SDL_QUIT => self.request_quit(),
            SDL_WINDOWEVENT => {
                let window: SdlWindowEvent = unsafe { cast_event(event) };
                match window.event {
                    SDL_WINDOWEVENT_RESIZED | SDL_WINDOWEVENT_SIZE_CHANGED => {
                        self.resize(window.data1, window.data2)
                    }
                    SDL_WINDOWEVENT_FOCUS_GAINED => adapter
                        .window()
                        .dispatch_event(WindowEvent::WindowActiveChanged(true)),
                    SDL_WINDOWEVENT_FOCUS_LOST => adapter
                        .window()
                        .dispatch_event(WindowEvent::WindowActiveChanged(false)),
                    SDL_WINDOWEVENT_CLOSE => self.request_quit(),
                    _ => {}
                }
            }
            SDL_KEYDOWN | SDL_KEYUP => {
                let key: SdlKeyboardEvent = unsafe { cast_event(event) };
                if let Some(slint_key) = slint_key(key.keysym.scancode) {
                    let text: SharedString = slint_key.into();
                    if event.type_ == SDL_KEYDOWN {
                        adapter
                            .window()
                            .dispatch_event(WindowEvent::KeyPressed { text });
                    } else {
                        adapter
                            .window()
                            .dispatch_event(WindowEvent::KeyReleased { text });
                    }
                }
            }
            SDL_TEXTINPUT => {
                let text: SdlTextInputEvent = unsafe { cast_event(event) };
                let value = unsafe { CStr::from_ptr(text.text.as_ptr() as *const c_char) }
                    .to_string_lossy()
                    .into_owned();
                adapter
                    .window()
                    .dispatch_event(WindowEvent::KeyPressed { text: value.into() });
            }
            SDL_MOUSEMOTION => {
                let motion: SdlMouseMotionEvent = unsafe { cast_event(event) };
                let position = LogicalPosition::new(
                    motion.x as f32 / self.scale_factor,
                    motion.y as f32 / self.scale_factor,
                );
                self.pointer_position.set(position);
                adapter
                    .window()
                    .dispatch_event(WindowEvent::PointerMoved { position });
            }
            SDL_MOUSEBUTTONDOWN | SDL_MOUSEBUTTONUP => {
                let button: SdlMouseButtonEvent = unsafe { cast_event(event) };
                if button.button != SDL_BUTTON_LEFT {
                    return;
                }
                self.maybe_reactivate(&adapter);
                let x = button.x as f32;
                let y = button.y as f32;
                let position = LogicalPosition::new(x / self.scale_factor, y / self.scale_factor);
                self.pointer_position.set(position);
                adapter
                    .window()
                    .dispatch_event(WindowEvent::PointerMoved { position });
                adapter.window().dispatch_event(if event.type_ == SDL_MOUSEBUTTONDOWN {
                    WindowEvent::PointerPressed {
                        position,
                        button: i_slint_core::platform::PointerEventButton::Left,
                    }
                } else {
                    WindowEvent::PointerReleased {
                        position,
                        button: i_slint_core::platform::PointerEventButton::Left,
                    }
                });
            }
            SDL_MOUSEWHEEL => {
                let wheel: SdlMouseWheelEvent = unsafe { cast_event(event) };
                let delta_x = if wheel.precise_x != 0.0 {
                    wheel.precise_x
                } else {
                    wheel.x as f32 * MOUSE_WHEEL_STEP
                };
                let delta_y = if wheel.precise_y != 0.0 {
                    wheel.precise_y
                } else {
                    wheel.y as f32 * MOUSE_WHEEL_STEP
                };
                adapter.window().dispatch_event(WindowEvent::PointerScrolled {
                    position: self.pointer_position.get(),
                    delta_x,
                    delta_y,
                });
            }
            SDL_FINGERDOWN | SDL_FINGERUP | SDL_FINGERMOTION => {
                let touch: SdlTouchFingerEvent = unsafe { cast_event(event) };
                let phase = match event.type_ {
                    SDL_FINGERDOWN => TouchPhase::Started,
                    SDL_FINGERUP => TouchPhase::Ended,
                    SDL_FINGERMOTION => TouchPhase::Moved,
                    _ => return,
                };
                if phase != TouchPhase::Moved {
                    self.maybe_reactivate(&adapter);
                }
                let position = LogicalPoint::new(
                    touch.x * self.width.get() as f32 / self.scale_factor,
                    touch.y * self.height.get() as f32 / self.scale_factor,
                );
                adapter
                    .window()
                    .dispatch_event(WindowEvent::internal(InternalEvent::Touch {
                        id: (touch.finger_id & i64::from(i32::MAX)) as i32,
                        position,
                        phase,
                        event_time: Some(self.slint_event_time(&adapter, touch.timestamp)),
                        history: Default::default(),
                    }));
            }
            _ => {}
        }
    }

    fn drain_ime(&self, adapter: &SdlWindowAdapter) {
        let events = self.bridge.borrow_mut().drain_events();
        for event in events {
            match event {
                ImeEvent::Commit {
                    text,
                    replacement,
                    cursor,
                } => {
                    let mut key_event = KeyEvent::default();
                    key_event.text = text.into();
                    let internal = InternalKeyEvent {
                        key_event,
                        event_type: KeyEventType::CommitComposition,
                        replacement_range: replacement,
                        cursor_position: cursor,
                        ..Default::default()
                    };
                    adapter
                        .window()
                        .dispatch_event(WindowEvent::internal(internal));
                }
                ImeEvent::Key(text) => {
                    adapter
                        .window()
                        .dispatch_event(WindowEvent::KeyPressed { text });
                }
                ImeEvent::Area(area_top, area_height) => {
                    self.bridge
                        .borrow_mut()
                        .set_keyboard_area(area_top, area_height);
                    adapter.update_safe_area();
                }
                ImeEvent::ActivationLost => {
                    self.bridge.borrow_mut().mark_activation_lost();
                    adapter.update_safe_area();
                }
            }
        }
    }

    fn drain_proxy(&self) {
        let events: Vec<ProxyEvent> = lock(&self.proxy_events).drain(..).collect();
        for event in events {
            match event {
                ProxyEvent::Invoke(callback) => callback(),
                ProxyEvent::Quit => self.request_quit(),
            }
        }
    }

    fn frame_interval(&self) -> Option<Duration> {
        frame_interval_for_max_fps()
    }

    fn frame_due(&self) -> bool {
        match (self.frame_interval(), self.last_frame.get()) {
            (Some(interval), Some(last)) => last.elapsed() >= interval,
            _ => true,
        }
    }

    fn wait_timeout(&self, adapter: &SdlWindowAdapter) -> u32 {
        let needs_frame =
            adapter.window().has_active_animations() || adapter.needs_redraw();
        if needs_frame {
            let mut wait = Duration::ZERO;
            if let (Some(interval), Some(last)) = (self.frame_interval(), self.last_frame.get()) {
                wait = interval.saturating_sub(last.elapsed());
            }
            if crate::MALIIT_ENABLED {
                wait = wait.min(SAILFISH_IME_POLL_WAIT);
            }
            return wait.as_millis().min(u128::from(u32::MAX)) as u32;
        }
        let mut wait = if crate::MALIIT_ENABLED {
            SAILFISH_IME_POLL_WAIT
        } else {
            DESKTOP_IDLE_WAIT
        };
        if let Some(next_timer) = slint::platform::duration_until_next_timer_update() {
            wait = wait.min(next_timer);
        }
        wait.as_millis().min(u128::from(u32::MAX)) as u32
    }

    fn drain_sdl_events(&self, event: &mut SdlEvent) {
        while unsafe { SDL_PollEvent(event) } == 1 {
            self.handle_event(event);
        }
    }

    pub(crate) fn run(&self) -> Result<(), slint::PlatformError> {
        let mut event = SdlEvent {
            type_: 0,
            padding: [0; 56],
        };
        while !self.quit.load(Ordering::Relaxed) {
            slint::platform::update_timers_and_animations();
            let Some(adapter) = self.adapter() else {
                break;
            };
            // Process every queued input event first so a fast finger drag
            // cannot fall behind the frame cap.
            self.drain_sdl_events(&mut event);
            self.drain_ime(&adapter);
            self.drain_proxy();
            if self.frame_due() && adapter.draw_if_needed() {
                self.last_frame.set(Some(Instant::now()));
            }
            if self.quit.load(Ordering::Relaxed) {
                break;
            }
            let timeout = self.wait_timeout(&adapter);
            if unsafe { SDL_WaitEventTimeout(&mut event, timeout as c_int) } == 1 {
                self.handle_event(&event);
                self.drain_sdl_events(&mut event);
            }
        }
        Ok(())
    }

    pub(crate) fn set_clipboard_text(&self, text: &str) -> Result<(), String> {
        let text = CString::new(text).map_err(|e| e.to_string())?;
        let result = unsafe { SDL_SetClipboardText(text.as_ptr()) };
        if result != 0 {
            return Err(sdl_error("SDL_SetClipboardText failed"));
        }
        Ok(())
    }

    pub(crate) fn clipboard_text(&self) -> Option<String> {
        unsafe {
            let pointer = SDL_GetClipboardText();
            if pointer.is_null() {
                return None;
            }
            let text = CStr::from_ptr(pointer).to_string_lossy().into_owned();
            SDL_free(pointer as *mut c_void);
            Some(text)
        }
    }
}

impl Drop for SdlHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn slint_key(scancode: i32) -> Option<Key> {
    match scancode {
        SDL_SCANCODE_ESCAPE => Some(Key::Escape),
        SDL_SCANCODE_BACKSPACE => Some(Key::Backspace),
        SDL_SCANCODE_TAB => Some(Key::Tab),
        SDL_SCANCODE_RETURN => Some(Key::Return),
        SDL_SCANCODE_DELETE => Some(Key::Delete),
        SDL_SCANCODE_HOME => Some(Key::Home),
        SDL_SCANCODE_END => Some(Key::End),
        SDL_SCANCODE_LEFT => Some(Key::LeftArrow),
        SDL_SCANCODE_RIGHT => Some(Key::RightArrow),
        SDL_SCANCODE_DOWN => Some(Key::DownArrow),
        SDL_SCANCODE_UP => Some(Key::UpArrow),
        SDL_SCANCODE_PAGEUP => Some(Key::PageUp),
        SDL_SCANCODE_PAGEDOWN => Some(Key::PageDown),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Xperia 10 IV panel height in display pixels.
    const DISPLAY_HEIGHT_PX: u32 = 2520;
    /// Maliit reports the keyboard as the bottom band of the display.
    const KEYBOARD_TOP_PX: i32 = 1660;
    const KEYBOARD_HEIGHT_PX: i32 = 860;
    /// Sailfish shrinks the window to the space above the keyboard.
    const RESIZED_WINDOW_HEIGHT_PX: u32 = 1660;
    /// A window that is only partly covered by the keyboard.
    const PARTLY_COVERED_WINDOW_HEIGHT_PX: u32 = 2000;

    fn open_keyboard() -> KeyboardArea {
        KeyboardArea {
            top_px: KEYBOARD_TOP_PX,
            height_px: KEYBOARD_HEIGHT_PX,
        }
    }

    #[test]
    fn full_screen_window_reserves_the_whole_keyboard() {
        assert_eq!(
            keyboard_overlap_px(DISPLAY_HEIGHT_PX, open_keyboard()),
            KEYBOARD_HEIGHT_PX as f32
        );
    }

    #[test]
    fn compositor_resized_window_reserves_nothing() {
        assert_eq!(keyboard_overlap_px(RESIZED_WINDOW_HEIGHT_PX, open_keyboard()), 0.0);
    }

    #[test]
    fn partly_covered_window_reserves_only_the_overlap() {
        let expected = (PARTLY_COVERED_WINDOW_HEIGHT_PX as i32 - KEYBOARD_TOP_PX) as f32;
        assert_eq!(
            keyboard_overlap_px(PARTLY_COVERED_WINDOW_HEIGHT_PX, open_keyboard()),
            expected
        );
    }

    #[test]
    fn hidden_keyboard_reserves_nothing() {
        assert_eq!(keyboard_overlap_px(DISPLAY_HEIGHT_PX, KeyboardArea::hidden()), 0.0);
    }

    #[test]
    fn runtime_frame_cap_updates_interval() {
        const LOW_FPS: u32 = 30;
        const DEFAULT_FPS: u32 = crate::DEFAULT_MAX_FPS;

        set_max_fps(Some(LOW_FPS));
        assert_eq!(frame_interval_for_max_fps(), Some(Duration::from_secs(1) / LOW_FPS));
        set_max_fps(Some(0));
        assert_eq!(frame_interval_for_max_fps(), None);
        set_max_fps(Some(DEFAULT_FPS));
        assert_eq!(frame_interval_for_max_fps(), Some(Duration::from_secs(1) / DEFAULT_FPS));
    }
}
