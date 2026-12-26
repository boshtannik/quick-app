//! Minimal semantic bridge for Quick App: shared protocol types, session
//! state machine, and an HTTP server for the HTML client prototype.

pub mod ansi;
pub mod protocol;
pub mod server;
mod session;
pub mod tui;

pub use protocol::{
    ActionResult, ChoiceOptionState, ClientAction, ItemState, MultiOptionState, OverlayState,
    SoundCue, SoundName, UiState,
};
pub use server::{serve, serve_mesh, serve_mesh_on};
pub use session::Session;
pub use tui::{parse_size, serve_tui, TuiOptions};
