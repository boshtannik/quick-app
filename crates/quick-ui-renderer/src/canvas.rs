//! Minimal immediate-mode canvas used by the native renderer.

use crate::font;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

pub const BLACK: Color = Color::rgb(0, 0, 0);
pub const WHITE: Color = Color::rgb(255, 255, 255);
pub const TRANSPARENT: Color = Color::rgba(0, 0, 0, 0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub const fn inset(self, amount: i32) -> Self {
        Self {
            x: self.x + amount,
            y: self.y + amount,
            w: self.w - amount * 2,
            h: self.h - amount * 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

pub trait Canvas {
    fn fill_rect(&mut self, rect: Rect, color: Color);

    fn draw_text(&mut self, text: &str, x: i32, y: i32, scale: i32, color: Color, align: TextAlign) {
        let width = font::text_width(text, scale);
        let mut cursor = match align {
            TextAlign::Left => x,
            TextAlign::Center => x - width / 2,
            TextAlign::Right => x - width,
        };
        for character in text.chars() {
            let glyph = font::glyph(character);
            for (row, bits) in glyph.iter().enumerate() {
                for column in 0..font::GLYPH_WIDTH {
                    if bits & (1 << (7 - column)) != 0 {
                        self.fill_rect(
                            Rect::new(
                                cursor + column * scale,
                                y + row as i32 * scale,
                                scale,
                                scale,
                            ),
                            color,
                        );
                    }
                }
            }
            cursor += font::GLYPH_WIDTH * scale;
        }
    }

    fn fill_circle(&mut self, center_x: i32, center_y: i32, radius: i32, color: Color) {
        for dy in -radius..=radius {
            let span = ((radius * radius - dy * dy) as f64).sqrt() as i32;
            self.fill_rect(
                Rect::new(center_x - span, center_y + dy, span * 2 + 1, 1),
                color,
            );
        }
    }

    fn stroke_rect(&mut self, rect: Rect, thickness: i32, color: Color) {
        let thickness = thickness.max(1);
        self.fill_rect(Rect::new(rect.x, rect.y, rect.w, thickness), color);
        self.fill_rect(
            Rect::new(rect.x, rect.bottom() - thickness, rect.w, thickness),
            color,
        );
        self.fill_rect(
            Rect::new(rect.x, rect.y + thickness, thickness, rect.h - thickness * 2),
            color,
        );
        self.fill_rect(
            Rect::new(
                rect.right() - thickness,
                rect.y + thickness,
                thickness,
                rect.h - thickness * 2,
            ),
            color,
        );
    }
}
