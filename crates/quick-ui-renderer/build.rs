//! Build-time font atlas generator.
//!
//! Rasterizes the embedded TrueType font into an antialiased alpha atlas for
//! the target device pixel scale. Results are content-hash checked and cached
//! in Cargo's OUT_DIR so unchanged fonts are not rasterized again.

use std::env;
use std::fs;
use std::path::PathBuf;

use ab_glyph::{point, Font, FontRef, ScaleFont};

const FONT_RELATIVE_PATH: &str = "../../assets/fonts/DejaVuSansCondensed.ttf";
const ATLAS_MAGIC: &[u8; 4] = b"QFA1";
const GENERATOR_VERSION: u32 = 1;
const LOGICAL_SIZES: [(u32, f32); 3] = [(1, 15.0), (2, 18.0), (3, 30.0)];
const LINE_SPACING: i32 = 3;

const fn fnv_offset() -> u64 {
    0xcbf29ce484222325
}
const fn fnv_prime() -> u64 {
    0x100000001b3
}

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(fnv_prime());
    }
}

fn hash_u32(hash: &mut u64, value: u32) {
    hash_bytes(hash, &value.to_le_bytes());
}

fn hash_f32(hash: &mut u64, value: f32) {
    hash_bytes(hash, &value.to_le_bytes());
}

fn charset() -> Vec<char> {
    let mut chars = Vec::new();
    let ranges = [
        (0x0020_u32, 0x007E_u32), // printable ASCII
        (0x00A0, 0x00FF),         // Latin-1 supplement (incl. middle dot)
        (0x0400, 0x04FF),         // Cyrillic
        (0x2010, 0x2027),         // dashes/quotes/ellipsis
        (0x20AC, 0x20AC),         // euro
    ];
    for (start, end) in ranges {
        for code in start..=end {
            if let Some(ch) = char::from_u32(code) {
                if !chars.contains(&ch) {
                    chars.push(ch);
                }
            }
        }
    }
    chars
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_i16(out: &mut Vec<u8>, value: i16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

struct Glyph {
    codepoint: u32,
    advance_logical: f32,
    offset_x: i16,
    offset_y: i16,
    width: u16,
    height: u16,
    coverage: Vec<u8>,
}

fn build_atlas(font: &FontRef<'static>, device_scale: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(ATLAS_MAGIC);
    push_u32(&mut out, device_scale);
    push_u32(&mut out, LOGICAL_SIZES.len() as u32);
    let chars = charset();

    for (scale_index, logical_px) in LOGICAL_SIZES {
        let physical_px = logical_px * device_scale as f32;
        let scaled = font.as_scaled(physical_px);
        let ascent_physical = scaled.ascent();
        let logical_height = logical_px.ceil() as i32;
        let mut glyphs = Vec::new();
        for &character in &chars {
            let id = scaled.glyph_id(character);
            if id.0 == 0 {
                continue;
            }
            let advance_logical = scaled.h_advance(id) / device_scale as f32;
            let glyph = id.with_scale_and_position(physical_px, point(0.0, 0.0));
            let mut width = 0_u16;
            let mut height = 0_u16;
            let mut offset_x = 0_i16;
            let mut offset_y = 0_i16;
            let mut coverage = Vec::new();
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                let w = (bounds.max.x - bounds.min.x).round() as i32;
                let h = (bounds.max.y - bounds.min.y).round() as i32;
                if w > 0 && h > 0 && w <= u16::MAX as i32 && h <= u16::MAX as i32 {
                    width = w as u16;
                    height = h as u16;
                    offset_x = bounds.min.x.round() as i16;
                    offset_y = bounds.min.y.round() as i16;
                    coverage = vec![0u8; (w * h) as usize];
                    outlined.draw(|x, y, value| {
                        let index = y as usize * w as usize + x as usize;
                        if let Some(slot) = coverage.get_mut(index) {
                            *slot = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                        }
                    });
                }
            }
            glyphs.push(Glyph {
                codepoint: character as u32,
                advance_logical,
                offset_x,
                offset_y,
                width,
                height,
                coverage,
            });
        }

        push_u32(&mut out, scale_index);
        push_i32(&mut out, logical_height);
        push_f32(&mut out, logical_px);
        push_f32(&mut out, ascent_physical);
        push_u32(&mut out, glyphs.len() as u32);
        for glyph in &glyphs {
            push_u32(&mut out, glyph.codepoint);
            push_f32(&mut out, glyph.advance_logical);
            push_i16(&mut out, glyph.offset_x);
            push_i16(&mut out, glyph.offset_y);
            push_u16(&mut out, glyph.width);
            push_u16(&mut out, glyph.height);
        }
        for glyph in &glyphs {
            out.extend_from_slice(&glyph.coverage);
        }
    }
    out
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let font_path = manifest_dir.join(FONT_RELATIVE_PATH);
    println!("cargo:rerun-if-changed={}", font_path.display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_ARCH");

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let device_scale = if target_arch == "aarch64" { 3_u32 } else { 1_u32 };
    let font_bytes: &'static [u8] = Box::leak(
        fs::read(&font_path)
            .expect("embedded font must exist")
            .into_boxed_slice(),
    );

    let mut hash = fnv_offset();
    hash_u32(&mut hash, GENERATOR_VERSION);
    hash_u32(&mut hash, device_scale);
    hash_u32(&mut hash, LINE_SPACING as u32);
    for (scale_index, logical_px) in LOGICAL_SIZES {
        hash_u32(&mut hash, scale_index);
        hash_f32(&mut hash, logical_px);
    }
    for character in charset() {
        hash_u32(&mut hash, character as u32);
    }
    hash_bytes(&mut hash, font_bytes);
    let hash_text = format!("{hash:016x}");

    let atlas_path = out_dir.join("font_atlas.bin");
    let hash_path = out_dir.join("font_atlas.hash");
    let cached = fs::read_to_string(&hash_path)
        .map(|stored| stored == hash_text)
        .unwrap_or(false)
        && atlas_path.metadata().map(|m| m.len()).unwrap_or(0) > 16;
    if cached {
        return;
    }

    let font = FontRef::try_from_slice(font_bytes).expect("embedded font must parse");
    let atlas = build_atlas(&font, device_scale);
    fs::write(&atlas_path, atlas).expect("write font atlas");
    fs::write(&hash_path, hash_text).expect("write font atlas hash");
}
