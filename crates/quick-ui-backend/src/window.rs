//! Standalone Slint platform and window adapter backed by the SDL2 host.

use crate::sdl::SdlHost;
use i_slint_core::{
    api::{EventLoopError, PhysicalSize, Window, WindowSize},
    context::MotionPreference,
    items::ColorScheme,
    lengths::PhysicalEdges,
    platform::{Clipboard, EventLoopProxy, Platform, PlatformError, Renderer, WindowEvent},
    window::{InputMethodRequest, WindowAdapter, WindowAdapterInternal, WindowInner},
    InternalToken,
};
use slint::platform::femtovg_renderer::FemtoVGRenderer;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

pub(crate) enum ProxyEvent {
    Invoke(Box<dyn FnOnce() + Send>),
    Quit,
}

struct SdlEventLoopProxy {
    events: Arc<Mutex<Vec<ProxyEvent>>>,
    quit: Arc<AtomicBool>,
}

impl SdlEventLoopProxy {
    fn new(host: &SdlHost) -> Self {
        Self {
            events: host.proxy_events(),
            quit: host.quit_flag(),
        }
    }
}

impl EventLoopProxy for SdlEventLoopProxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        self.quit.store(true, Ordering::Relaxed);
        lock(&self.events).push(ProxyEvent::Quit);
        Ok(())
    }

    fn invoke_from_event_loop(&self, event: Box<dyn FnOnce() + Send>) -> Result<(), EventLoopError> {
        lock(&self.events).push(ProxyEvent::Invoke(event));
        Ok(())
    }
}

pub(crate) struct SdlWindowAdapter {
    window: Window,
    renderer: FemtoVGRenderer,
    host: Rc<SdlHost>,
    needs_redraw: Cell<bool>,
    pub(crate) last_props: RefCell<Option<i_slint_core::window::InputMethodProperties>>,
}

impl SdlWindowAdapter {
    fn new(host: Rc<SdlHost>) -> Result<Rc<Self>, PlatformError> {
        let renderer = FemtoVGRenderer::new(host.gl_state())?;
        Ok(Rc::new_cyclic(|weak: &std::rc::Weak<Self>| Self {
            window: Window::new(weak.clone()),
            renderer,
            needs_redraw: Cell::new(false),
            last_props: RefCell::new(None),
            host,
        }))
    }

    pub(crate) fn window(&self) -> &Window {
        &self.window
    }

    pub(crate) fn needs_redraw(&self) -> bool {
        self.needs_redraw.get()
    }

    pub(crate) fn draw_if_needed(&self) -> bool {
        if self.needs_redraw.replace(false) || self.window.has_active_animations() {
            if let Err(error) = self.renderer.render() {
                eprintln!("FemtoVG render failed: {error}");
            }
            true
        } else {
            false
        }
    }

    /// Reports the keyboard through the window safe area, so the template's
    /// visible layout is the single authority over the scroll viewport.
    pub(crate) fn update_safe_area(&self) {
        let scale_factor = self.window.scale_factor();
        let inset = self.safe_area_inset().to_logical(scale_factor);
        WindowInner::from_pub(&self.window).set_window_item_safe_area(inset);
        self.request_redraw();
    }
}

impl WindowAdapter for SdlWindowAdapter {
    fn window(&self) -> &Window {
        &self.window
    }

    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }

    fn size(&self) -> PhysicalSize {
        self.host.physical_size()
    }

    fn set_size(&self, size: WindowSize) {
        let physical = size.to_physical(self.window.scale_factor());
        self.host.set_window_size(physical);
        self.window.dispatch_event(WindowEvent::Resized {
            size: size.to_logical(self.window.scale_factor()),
        });
    }

    fn request_redraw(&self) {
        self.needs_redraw.set(true);
    }

    fn set_visible(&self, visible: bool) -> Result<(), PlatformError> {
        if visible {
            self.host.show_window();
        } else {
            self.host.hide_window();
        }
        Ok(())
    }

    fn internal(&self, _: InternalToken) -> Option<&dyn WindowAdapterInternal> {
        Some(self)
    }
}

impl WindowAdapterInternal for SdlWindowAdapter {
    fn input_method_request(&self, request: InputMethodRequest) {
        let bridge_rc = self.host.bridge();
        let mut bridge = bridge_rc.borrow_mut();
        match request {
            InputMethodRequest::Enable(props) => {
                *self.last_props.borrow_mut() = Some(props.clone());
                bridge.show(&props);
            }
            InputMethodRequest::Update(props) => {
                *self.last_props.borrow_mut() = Some(props.clone());
                bridge.update(&props);
            }
            InputMethodRequest::Disable => {
                *self.last_props.borrow_mut() = None;
                bridge.hide();
            }
            _ => {}
        }
        drop(bridge);
        self.update_safe_area();
    }

    fn safe_area_inset(&self) -> PhysicalEdges {
        // Reserve only the part of the keyboard that actually covers this
        // window. Sailfish shrinks the window to the space above the keyboard,
        // which makes the overlap zero and keeps the footer flush against it.
        let bottom = self
            .host
            .keyboard_overlap_px()
            .clamp(0.0, self.host.physical_size().height as f32);
        PhysicalEdges {
            top: 0,
            right: 0,
            bottom: bottom.round() as i32,
            left: 0,
        }
    }

    fn bring_to_front(&self) -> Result<(), PlatformError> {
        Ok(())
    }
}

pub(crate) struct SdlPlatform {
    host: Rc<SdlHost>,
    adapter: RefCell<Option<Rc<SdlWindowAdapter>>>,
}

impl SdlPlatform {
    pub(crate) fn new(host: Rc<SdlHost>) -> Self {
        Self {
            host,
            adapter: RefCell::new(None),
        }
    }
}

impl Platform for SdlPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        if let Some(adapter) = self.adapter.borrow().clone() {
            return Ok(adapter);
        }
        let adapter = SdlWindowAdapter::new(self.host.clone())?;
        self.host.set_adapter(&adapter);
        let options = self.host.options();
        let context = WindowInner::from_pub(adapter.window()).context();
        context.set_color_scheme(if options.dark {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        });
        context.set_motion_preference(if options.reduce_motion {
            MotionPreference::Reduced
        } else {
            MotionPreference::NoPreference
        });
        adapter.window().dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: self.host.scale_factor(),
        });
        adapter.window().dispatch_event(WindowEvent::Resized {
            size: i_slint_core::api::LogicalSize::new(
                self.host.physical_size().width as f32 / self.host.scale_factor(),
                self.host.physical_size().height as f32 / self.host.scale_factor(),
            ),
        });
        *self.adapter.borrow_mut() = Some(adapter.clone());
        Ok(adapter)
    }

    fn run_event_loop(&self) -> Result<(), PlatformError> {
        let result = self.host.run();
        self.host.shutdown();
        result
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(SdlEventLoopProxy::new(&self.host)))
    }

    fn set_clipboard_text(&self, text: &str, clipboard: Clipboard) {
        if matches!(clipboard, Clipboard::DefaultClipboard) {
            if let Err(error) = self.host.set_clipboard_text(text) {
                eprintln!("clipboard: {error}");
            }
        }
    }

    fn clipboard_text(&self, clipboard: Clipboard) -> Option<String> {
        match clipboard {
            Clipboard::DefaultClipboard => self.host.clipboard_text(),
            Clipboard::SelectionClipboard => None,
            _ => None,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
