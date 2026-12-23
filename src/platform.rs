//! Choose the PC or Sailfish runtime preset by build target, mirroring the
//! rust-glass template. No environment variables or phone-side hacks.

use quick_ui_backend::RuntimeOptions;

#[cfg(target_arch = "aarch64")]
const DCONF_PROGRAM: &str = "dconf";
#[cfg(target_arch = "aarch64")]
const PRIMARY_COLOR_KEY: &str = "/desktop/jolla/theme/color/primary";
#[cfg(target_arch = "aarch64")]
const COLOR_SCHEME_KEY: &str = "/desktop/jolla/theme/colorScheme";
#[cfg(target_arch = "aarch64")]
const COLOR_SCHEME_LIGHT_VALUE: &str = "1";
#[cfg(target_arch = "aarch64")]
const COLOR_SCHEME_DARK_VALUE: &str = "0";
#[cfg(target_arch = "aarch64")]
const LUMINANCE_THRESHOLD: f32 = 0.5;
#[cfg(target_arch = "aarch64")]
const RGB_CHANNEL_MAX: f32 = 255.0;
#[cfg(target_arch = "aarch64")]
const HEX_CHANNEL_LEN: usize = 2;
#[cfg(target_arch = "aarch64")]
const HEX_RGB_LEN: usize = 6;
#[cfg(target_arch = "aarch64")]
const HEX_RGB_WITH_ALPHA_LEN: usize = 8;
#[cfg(target_arch = "aarch64")]
const HEX_ALPHA_PREFIX_LEN: usize = 2;

pub fn options() -> RuntimeOptions {
    #[cfg(target_arch = "aarch64")]
    {
        let mut options = RuntimeOptions::sailfish();
        if let Some(dark) = dark_mode() {
            options.dark = dark;
        }
        options
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        RuntimeOptions::desktop()
    }
}

/// Detect Sailfish ambience scheme. Returns `Some(true)` for dark.
#[cfg(target_arch = "aarch64")]
fn dark_mode() -> Option<bool> {
    if let Ok(output) = std::process::Command::new(DCONF_PROGRAM)
        .args(["read", PRIMARY_COLOR_KEY])
        .output()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        if let Some(rgb) = parse_dconf_color(&text) {
            let luminance = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
            return Some(luminance > LUMINANCE_THRESHOLD);
        }
    }
    if let Ok(output) = std::process::Command::new(DCONF_PROGRAM)
        .args(["read", COLOR_SCHEME_KEY])
        .output()
    {
        let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if value == COLOR_SCHEME_LIGHT_VALUE {
            return Some(false);
        }
        if value == COLOR_SCHEME_DARK_VALUE {
            return Some(true);
        }
    }
    None
}

#[cfg(target_arch = "aarch64")]
fn parse_dconf_color(text: &str) -> Option<[f32; 3]> {
    let text = text.trim().trim_matches('\'').trim_matches('"');
    let hex = text.strip_prefix('#')?;
    if hex.len() < HEX_RGB_LEN {
        return None;
    }
    let hex = if hex.len() == HEX_RGB_WITH_ALPHA_LEN {
        &hex[HEX_ALPHA_PREFIX_LEN..]
    } else {
        hex
    };
    let red = u8::from_str_radix(&hex[0..HEX_CHANNEL_LEN], 16).ok()? as f32 / RGB_CHANNEL_MAX;
    let green =
        u8::from_str_radix(&hex[HEX_CHANNEL_LEN..HEX_RGB_LEN], 16).ok()? as f32 / RGB_CHANNEL_MAX;
    let blue =
        u8::from_str_radix(&hex[HEX_RGB_LEN..HEX_RGB_LEN + HEX_CHANNEL_LEN], 16).ok()?
            as f32
            / RGB_CHANNEL_MAX;
    Some([red, green, blue])
}
