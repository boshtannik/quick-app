//! Embedded TrueType font metrics and antialiased glyph rasterization.
//!
//! The font file is read at compile time (`include_bytes!`) and rasterized on
//! demand with the pure-Rust `ab_glyph` crate, so the native app has no runtime
//! fontconfig/FreeType/SDL_ttf dependency and renders identically on PC and
//! Sailfish OS.

use std::sync::OnceLock;

use ab_glyph::{point, Font, FontRef, ScaleFont};

const FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/DejaVuSansCondensed.ttf");
const SMALL_PX: f32 = 15.0;
const BODY_PX: f32 = 18.0;
const TITLE_PX: f32 = 30.0;
const LINE_SPACING_PX: i32 = 3;

static FONT: OnceLock<FontRef<'static>> = OnceLock::new();

/// Return the embedded UI font.
pub fn font() -> &'static FontRef<'static> {
    FONT.get_or_init(|| FontRef::try_from_slice(FONT_BYTES).expect("embedded font is valid"))
}

/// Map the renderer's logical type scale to a font pixel size.
pub fn pixel_size(scale: i32) -> f32 {
    match scale {
        1 => SMALL_PX,
        2 => BODY_PX,
        3 => TITLE_PX,
        other => BODY_PX * other.max(1) as f32 / 2.0,
    }
}

/// Logical line height for a type scale.
pub fn text_height(scale: i32) -> i32 {
    pixel_size(scale).ceil() as i32
}

/// Vertical distance between wrapped text lines.
pub fn line_step(scale: i32) -> i32 {
    text_height(scale) + LINE_SPACING_PX
}

fn line_width(line: &str, scale: i32) -> f32 {
    let scaled = font().as_scaled(pixel_size(scale));
    let mut width = 0.0;
    let mut previous = None;
    for ch in line.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(previous) = previous {
            width += scaled.kern(previous, id);
        }
        width += scaled.h_advance(id);
        previous = Some(id);
    }
    width
}

/// Width of text in logical pixels. Newlines report the widest line.
pub fn text_width_f32(text: &str, scale: i32) -> f32 {
    text.split('\n')
        .map(|line| line_width(line, scale))
        .fold(0.0_f32, f32::max)
}

/// Width of text in logical pixels, rounded up.
pub fn text_width(text: &str, scale: i32) -> i32 {
    text_width_f32(text, scale).ceil() as i32
}

/// Rasterized glyph coverage bitmap relative to the baseline origin.
pub struct RasterGlyph {
    pub width: i32,
    pub height: i32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub coverage: Vec<u8>,
}

/// Rasterize one character at `px_size` physical pixels.
pub fn rasterize(character: char, px_size: f32) -> Option<RasterGlyph> {
    let font = font();
    let glyph = font
        .glyph_id(character)
        .with_scale_and_position(px_size, point(0.0, 0.0));
    let outlined = font.outline_glyph(glyph)?;
    let bounds = outlined.px_bounds();
    let width = (bounds.max.x - bounds.min.x).round() as i32;
    let height = (bounds.max.y - bounds.min.y).round() as i32;
    if width <= 0 || height <= 0 {
        return None;
    }
    let mut coverage = vec![0u8; (width * height) as usize];
    outlined.draw(|x, y, value| {
        let index = y as usize * width as usize + x as usize;
        if let Some(slot) = coverage.get_mut(index) {
            *slot = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    });
    Some(RasterGlyph {
        width,
        height,
        offset_x: bounds.min.x.round() as i32,
        offset_y: bounds.min.y.round() as i32,
        coverage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_proportional_text() {
        assert!(text_width("AB", 2) > 0);
        assert!(text_width("i", 2) < text_width("W", 2));
        assert_eq!(text_height(2), 18);
    }

    #[test]
    fn rasterizes_antialiased_glyph() {
        let glyph = rasterize('A', 48.0).expect("glyph outline");
        assert!(glyph.width > 0 && glyph.height > 0);
        assert!(glyph.coverage.iter().any(|value| *value > 0));
        assert!(glyph.coverage.iter().any(|value| *value < 255));
        assert!(rasterize(' ', 48.0).is_none());
    }
}
