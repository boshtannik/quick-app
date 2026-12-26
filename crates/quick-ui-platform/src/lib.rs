//! Platform services shared by Quick App native frontends.
//!
//! Contains SDL audio playback, Sailfish ngfd vibration, and the Sailfish
//! Maliit D-Bus input-method bridge, kept independent of renderer types.

pub mod audio;
pub mod feedback;
pub mod ime;

pub use audio::{Sound, SoundConfig};
pub use feedback::{VibrationConfig, VibrationStrength};
pub use ime::{ImeEvent, ImeInputType, ImeKey, ImeProperties, KeyboardArea, MaliitBridge};
