//! SDL2-native renderer scaffold for Quick App.
//!
//! This crate deliberately has no Slint dependency. It draws the shared
//! `quick_ui_bridge::UiState` directly with SDL2 primitives and feeds normalized
//! `ClientAction`s back into the session state machine.

pub mod canvas;
pub mod draw;
pub mod font;
mod font_data;
pub mod sdl;

pub use canvas::{Canvas, Color, Rect, TextAlign, BLACK, TRANSPARENT, WHITE};
pub use draw::{draw_ui, draw_ui_with_caret, draw_ui_with_metrics, Caret, Metrics};
pub use sdl::{run_native, run_with_session, NativeOptions};
