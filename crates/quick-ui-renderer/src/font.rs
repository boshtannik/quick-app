//! Build-time generated font atlas metrics and glyph bitmaps.
//!
//! `build.rs` rasterizes the bundled DejaVu Sans Condensed font into an
//! antialiased alpha atlas for the target device scale and caches it in
//! Cargo's OUT_DIR keyed by a content hash of the font/codepoints. The runtime
//! only parses that compact atlas; no font parser or system font library is
//! linked into the app.

use std::sync::OnceLock;

const ATLAS_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/font_atlas.bin"));
const ATLAS_MAGIC: &[u8; 4] = b"QFA1";
const LINE_SPACING_PX: i32 = 3;

#[derive(Clone, Copy, Debug)]
struct Glyph {
    codepoint: u32,
    advance_logical: f32,
    offset_x: i16,
    offset_y: i16,
    width: u16,
    height: u16,
    bitmap_start: usize,
}

#[derive(Debug)]
struct Face {
    logical_height: i32,
    logical_px: f32,
    ascent_physical: f32,
    glyphs: Vec<Glyph>,
}

#[derive(Debug)]
struct Atlas {
    device_scale: u32,
    faces: [Face; 3],
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, len: usize) -> &'a [u8] {
        let end = self.pos + len;
        assert!(end <= self.bytes.len(), "truncated font atlas");
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        slice
    }

    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.take(2).try_into().unwrap())
    }

    fn i16(&mut self) -> i16 {
        i16::from_le_bytes(self.take(2).try_into().unwrap())
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }

    fn i32(&mut self) -> i32 {
        i32::from_le_bytes(self.take(4).try_into().unwrap())
    }

    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.take(4).try_into().unwrap())
    }
}

fn parse_atlas(bytes: &[u8]) -> Atlas {
    let mut reader = Reader::new(bytes);
    assert_eq!(reader.take(4), ATLAS_MAGIC, "invalid font atlas magic");
    let device_scale = reader.u32();
    let size_count = reader.u32();
    assert_eq!(size_count, 3, "unexpected font atlas size count");
    let mut faces = Vec::with_capacity(3);
    for _ in 0..3 {
        let _scale_index = reader.u32();
        let logical_height = reader.i32();
        let logical_px = reader.f32();
        let ascent_physical = reader.f32();
        let glyph_count = reader.u32() as usize;
        let mut glyphs = Vec::with_capacity(glyph_count);
        for _ in 0..glyph_count {
            glyphs.push(Glyph {
                codepoint: reader.u32(),
                advance_logical: reader.f32(),
                offset_x: reader.i16(),
                offset_y: reader.i16(),
                width: reader.u16(),
                height: reader.u16(),
                bitmap_start: 0,
            });
        }
        for glyph in &mut glyphs {
            glyph.bitmap_start = reader.pos;
            let len = usize::from(glyph.width) * usize::from(glyph.height);
            reader.take(len);
        }
        faces.push(Face {
            logical_height,
            logical_px,
            ascent_physical,
            glyphs,
        });
    }
    let faces: Vec<Face> = faces;
    let faces: [Face; 3] = faces.try_into().expect("three font faces");
    Atlas {
        device_scale,
        faces,
    }
}

fn atlas() -> &'static Atlas {
    static ATLAS: OnceLock<Atlas> = OnceLock::new();
    ATLAS.get_or_init(|| parse_atlas(ATLAS_BYTES))
}

fn face(scale: i32) -> &'static Face {
    let index = match scale {
        1 => 0,
        2 => 1,
        3 => 2,
        other => (other.max(1) as usize - 1).min(2),
    };
    &atlas().faces[index]
}

fn find_glyph(face: &Face, character: char) -> Option<&Glyph> {
    face.glyphs
        .binary_search_by_key(&(character as u32), |glyph| glyph.codepoint)
        .ok()
        .map(|index| &face.glyphs[index])
}

fn glyph_with_fallback(face: &Face, character: char) -> Option<&Glyph> {
    find_glyph(face, character).or_else(|| find_glyph(face, '?'))
}

/// Device pixel scale used when the atlas was generated.
pub fn device_scale() -> u32 {
    atlas().device_scale
}

/// Logical line height for a type scale.
pub fn text_height(scale: i32) -> i32 {
    face(scale).logical_height
}

/// Vertical distance between wrapped text lines.
pub fn line_step(scale: i32) -> i32 {
    text_height(scale) + LINE_SPACING_PX
}

/// Physical baseline ascent for a type scale.
pub fn ascent_physical(scale: i32) -> f32 {
    face(scale).ascent_physical
}

/// Logical font pixel size for a type scale.
pub fn pixel_size(scale: i32) -> f32 {
    face(scale).logical_px
}

fn line_width(line: &str, scale: i32) -> f32 {
    let face = face(scale);
    line.chars()
        .filter_map(|ch| glyph_with_fallback(face, ch))
        .map(|glyph| glyph.advance_logical)
        .sum()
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

/// One glyph from the atlas plus its layout metrics.
#[derive(Clone, Copy)]
pub struct GlyphInfo {
    pub advance_logical: f32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub width: i32,
    pub height: i32,
    pub coverage: &'static [u8],
}

/// Look up a glyph, falling back to `?` for characters outside the atlas.
pub fn glyph(character: char, scale: i32) -> Option<GlyphInfo> {
    let glyph = glyph_with_fallback(face(scale), character)?;
    let len = usize::from(glyph.width) * usize::from(glyph.height);
    let coverage = &ATLAS_BYTES[glyph.bitmap_start..glyph.bitmap_start + len];
    Some(GlyphInfo {
        advance_logical: glyph.advance_logical,
        offset_x: i32::from(glyph.offset_x),
        offset_y: i32::from(glyph.offset_y),
        width: i32::from(glyph.width),
        height: i32::from(glyph.height),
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
        assert_eq!(line_step(2), 21);
    }

    #[test]
    fn generated_atlas_has_antialiased_glyphs() {
        assert_eq!(device_scale(), if cfg!(target_arch = "aarch64") { 3 } else { 1 });
        let glyph_a = glyph('A', 2).expect("glyph A");
        assert!(glyph_a.width > 0 && glyph_a.height > 0);
        assert_eq!(
            glyph_a.coverage.len(),
            (glyph_a.width * glyph_a.height) as usize
        );
        assert!(glyph_a.coverage.iter().any(|value| *value > 0));
        assert!(glyph_a.coverage.iter().any(|value| *value < 255));
        let fallback = glyph('🦀', 2).expect("fallback glyph");
        let question = glyph('?', 2).expect("question glyph");
        assert_eq!(fallback.advance_logical, question.advance_logical);
        let space = glyph(' ', 2).expect("space");
        assert!(space.width == 0 && space.advance_logical > 0.0);
    }
}
