//! Minimal semantic bridge for Quick App: shared protocol types, session
//! state machine, and an HTTP server for the HTML client prototype.

pub mod protocol;
pub mod server;
mod session;

pub use protocol::{
    ActionResult, ChoiceOptionState, ClientAction, ItemState, MultiOptionState, OverlayState,
    SoundCue, SoundName, UiState,
};
pub use server::serve;
pub use session::Session;
