//! Standalone Slint platform backend for Quick UI on Sailfish OS and PC.
//!
//! SDL2 owns the host window, OpenGL context, audio device, and input devices.
//! Slint's FemtoVG renderer draws directly to the GPU framebuffer. On aarch64,
//! the Maliit bridge provides the Sailfish virtual keyboard.

pub use quick_ui_platform::{Sound, SoundConfig, VibrationConfig, VibrationStrength};
use quick_ui_platform::{audio, feedback};
mod ime;
mod sdl;
mod window;

use i_slint_core::platform::PlatformError;
use sdl::SdlHost;
use window::SdlPlatform;

const WINDOW_TITLE: &str = "Qui example";

const DESKTOP_WINDOW_WIDTH: u32 = 480;
const DESKTOP_WINDOW_HEIGHT: u32 = 800;
const DESKTOP_SCALE_FACTOR: f32 = 1.0;
const DESKTOP_TEXT_SCALE: f32 = 1.0;

const SAILFISH_WINDOW_WIDTH: u32 = 720;
const SAILFISH_WINDOW_HEIGHT: u32 = 1280;
const SAILFISH_SCALE_FACTOR: f32 = 3.0;
/// Raise Slint's 12px default rem enough for comfortable phone reading.
const SAILFISH_TEXT_SCALE: f32 = 1.25;
/// Default software frame cap; the UI offers 5/15/30/60/120/Not limited at
/// runtime. On a 60Hz display vsync still limits presentation.
const DEFAULT_MAX_FPS: u32 = 30;

const DEFAULT_DARK: bool = true;
const DESKTOP_REDUCE_MOTION: bool = false;
const SAILFISH_REDUCE_MOTION: bool = true;

/// Platform-neutral runtime policy for the template, mirroring rust-glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RuntimeOptions {
    pub window_width: u32,
    pub window_height: u32,
    pub scale_factor: f32,
    /// Passed to the Slint UI as the root font-size multiplier.
    pub text_scale: f32,
    pub max_fps: Option<u32>,
    pub reduce_motion: bool,
    pub dark: bool,
    /// Sound effects configuration passed at application initialization.
    pub sound: SoundConfig,
    /// Vibration/haptics configuration passed at application initialization.
    pub vibration: VibrationConfig,
}

impl RuntimeOptions {
    pub fn desktop() -> Self {
        Self {
            window_width: DESKTOP_WINDOW_WIDTH,
            window_height: DESKTOP_WINDOW_HEIGHT,
            scale_factor: DESKTOP_SCALE_FACTOR,
            text_scale: DESKTOP_TEXT_SCALE,
            max_fps: Some(DEFAULT_MAX_FPS),
            reduce_motion: DESKTOP_REDUCE_MOTION,
            dark: DEFAULT_DARK,
            sound: SoundConfig::default(),
            vibration: VibrationConfig::default(),
        }
    }

    pub fn sailfish() -> Self {
        Self {
            window_width: SAILFISH_WINDOW_WIDTH,
            window_height: SAILFISH_WINDOW_HEIGHT,
            scale_factor: SAILFISH_SCALE_FACTOR,
            text_scale: SAILFISH_TEXT_SCALE,
            max_fps: Some(DEFAULT_MAX_FPS),
            reduce_motion: SAILFISH_REDUCE_MOTION,
            dark: DEFAULT_DARK,
            sound: SoundConfig::default(),
            vibration: VibrationConfig::default(),
        }
    }
}

/// Maliit is a Sailfish device service. PC development uses SDL2 text input.
pub(crate) const MALIIT_ENABLED: bool = cfg!(target_arch = "aarch64");

/// Install the backend with the selected desktop/Sailfish runtime preset.
/// Call this before creating any Slint component.
pub fn install(options: RuntimeOptions) -> Result<(), PlatformError> {
    audio::configure(options.sound);
    feedback::configure(options.vibration);
    let host = SdlHost::new(options)
        .map_err(|error| PlatformError::Other(format!("SDL2 host: {error}")))?;
    slint::platform::set_platform(Box::new(SdlPlatform::new(host)))
        .map_err(PlatformError::SetPlatformError)
}

/// Update the runtime frame-rate cap. `None` or zero disables the software cap
/// and lets vsync control presentation. Safe to call from the UI thread while
/// the event loop is running.
pub fn set_max_fps(max_fps: Option<u32>) {
    sdl::set_max_fps(max_fps);
}

/// Play one of the embedded procedural sounds.
pub fn play_sound(sound: Sound) {
    audio::play(sound);
}

/// Enable or disable sound effects while the app is running.
pub fn set_sound_enabled(enabled: bool) {
    audio::set_enabled(enabled);
}

/// Set the sound effects volume in the range 0.0..=1.0.
pub fn set_sound_volume(volume: f32) {
    audio::set_volume(volume);
}

/// Enable or disable vibration while the app is running.
pub fn set_vibration_enabled(enabled: bool) {
    feedback::set_enabled(enabled);
}

/// Change the vibration strength while the app is running.
pub fn set_vibration_strength(strength: VibrationStrength) {
    feedback::set_strength(strength);
}

/// Trigger one configured vibration pulse on supported Sailfish devices.
pub fn vibrate() {
    feedback::vibrate();
}
