//! Tiny fixed-size bitmap font helpers for the native scaffold.

pub use crate::font_data::{GLYPHS, GLYPH_HEIGHT, GLYPH_WIDTH};

pub fn glyph(character: char) -> &'static [u8; GLYPH_HEIGHT as usize] {
    let character = match character {
        '·' | '•' => '.',
        '—' | '–' => '-',
        '‘' | '’' => '\'',
        '“' | '”' => '"',
        '…' => '.',
        other => other,
    };
    let code = character as u32;
    let index = if (32..=126).contains(&code) {
        (code - 32) as usize
    } else {
        ('?' as u32 - 32) as usize
    };
    &GLYPHS[index]
}

pub fn text_width(text: &str, scale: i32) -> i32 {
    text.chars().count() as i32 * GLYPH_WIDTH * scale.max(1)
}

pub fn text_height(scale: i32) -> i32 {
    GLYPH_HEIGHT * scale.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_ascii_text() {
        assert_eq!(text_width("AB", 2), 32);
        assert_eq!(text_height(2), 24);
        assert_eq!(glyph('?'), glyph('é'));
        assert_eq!(glyph('·'), glyph('.'));
    }
}
