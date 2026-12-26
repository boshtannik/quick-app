//! SDL2-native renderer for Quick App.
//!
//! Draws the shared `quick_ui_bridge::UiState` directly with SDL2 primitives
//! and feeds normalized `ClientAction`s back into the session state machine.

pub mod canvas;
pub mod draw;
pub mod font;
pub mod native;
pub mod sdl;

pub use canvas::{Canvas, Color, Rect, TextAlign, BLACK, TRANSPARENT, WHITE};
pub use draw::{draw_ui, draw_ui_with_caret, draw_ui_with_metrics, Caret, Metrics};
pub use native::{run_with_host, NativeEvent, NativeHost, NativeKey, NativeOptions};
pub use sdl::{run_native, run_with_session};
