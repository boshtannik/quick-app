//! Platform services shared by Quick App native backends.
//!
//! Kept free of Slint and UI toolkit types so the old Slint backend and the
//! Slint-free SDL2 renderer can use the same audio, vibration and (later) IME
//! implementation during the migration.

pub mod audio;
pub mod feedback;
pub mod ime;

pub use audio::{Sound, SoundConfig};
pub use feedback::{VibrationConfig, VibrationStrength};
pub use ime::{ImeEvent, ImeInputType, ImeKey, ImeProperties, KeyboardArea, MaliitBridge};
