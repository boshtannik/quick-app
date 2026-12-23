//! Sailfish vibration through the ngfd non-graphical feedback D-Bus service.

use std::sync::Mutex;

use zbus::zvariant::Value;

const VIBRATION_SUPPORTED: bool = cfg!(target_arch = "aarch64");
const SERVICE_NAME: &str = "com.nokia.NonGraphicFeedback1.Backend";
const SERVER_PATH: &str = "/com/nokia/NonGraphicFeedback1";
const SERVER_IFACE: &str = "com.nokia.NonGraphicFeedback1";
const METHOD_PLAY: &str = "Play";

const EVENT_PRESS: &str = "feedback_press";
const PROPERTY_HAPTIC_EFFECT: &str = "haptic.effect";
const EFFECT_WEAK: &str = "touch_weak";
const EFFECT_NORMAL: &str = "short";
const EFFECT_STRONG: &str = "strong";

/// Strength of a vibration pulse.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VibrationStrength {
    Weak,
    #[default]
    Normal,
    Strong,
}

impl VibrationStrength {
    const fn effect_name(self) -> &'static str {
        match self {
            Self::Weak => EFFECT_WEAK,
            Self::Normal => EFFECT_NORMAL,
            Self::Strong => EFFECT_STRONG,
        }
    }
}

/// Vibration configuration passed at application initialization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VibrationConfig {
    pub enabled: bool,
    pub strength: VibrationStrength,
}

impl Default for VibrationConfig {
    fn default() -> Self {
        Self { enabled: true, strength: VibrationStrength::Normal }
    }
}

static VIBRATION_CONFIG: Mutex<VibrationConfig> = Mutex::new(VibrationConfig {
    enabled: true,
    strength: VibrationStrength::Normal,
});

static CONNECTION: Mutex<Option<zbus::blocking::Connection>> = Mutex::new(None);

pub(crate) fn configure(config: VibrationConfig) {
    if let Ok(mut guard) = VIBRATION_CONFIG.lock() {
        *guard = config;
    }
}

pub(crate) fn set_enabled(enabled: bool) {
    if let Ok(mut guard) = VIBRATION_CONFIG.lock() {
        guard.enabled = enabled;
    }
}

pub(crate) fn set_strength(strength: VibrationStrength) {
    if let Ok(mut guard) = VIBRATION_CONFIG.lock() {
        guard.strength = strength;
    }
}

pub(crate) fn vibrate() {
    if !VIBRATION_SUPPORTED {
        return;
    }
    let Ok(config) = VIBRATION_CONFIG.lock().map(|guard| *guard) else { return };
    if !config.enabled {
        return;
    }
    let Ok(mut connection_guard) = CONNECTION.lock() else { return };
    if connection_guard.is_none() {
        match zbus::blocking::Connection::system() {
            Ok(connection) => *connection_guard = Some(connection),
            Err(_) => return,
        }
    }
    let Some(connection) = connection_guard.as_ref() else { return };
    let properties: Vec<(String, Value<'static>)> = vec![(
        PROPERTY_HAPTIC_EFFECT.to_string(),
        Value::from(config.strength.effect_name().to_string()),
    )];
    let _ = connection.call_method(
        Some(SERVICE_NAME),
        SERVER_PATH,
        Some(SERVER_IFACE),
        METHOD_PLAY,
        &(EVENT_PRESS, properties),
    );
}
