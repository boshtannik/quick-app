//! Draw a `quick_ui_bridge::UiState` with basic monochrome primitives.

use quick_ui_bridge::{
    ChoiceOptionState, ItemState, MultiOptionState, OverlayState, UiState,
};

use crate::canvas::{Canvas, Color, Rect, TextAlign, BLACK, WHITE};
use crate::font;

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub padding: i32,
    pub row_padding: i32,
    pub row_spacing: i32,
    pub title_height: i32,
    pub label_height: i32,
    pub row_height: i32,
    pub input_height: i32,
    pub input_multiline_height: i32,
    pub slider_height: i32,
    pub progress_height: i32,
    pub body_scale: i32,
    pub small_scale: i32,
    pub title_scale: i32,
    pub dot_radius: i32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            padding: 16,
            row_padding: 12,
            row_spacing: 6,
            title_height: 64,
            label_height: 52,
            row_height: 44,
            input_height: 68,
            input_multiline_height: 140,
            slider_height: 68,
            progress_height: 60,
            body_scale: 2,
            small_scale: 1,
            title_scale: 3,
            dot_radius: 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caret {
    pub id: String,
    pub byte: usize,
}

fn theme(state: &UiState) -> (Color, Color) {
    if state.inverted {
        (WHITE, BLACK)
    } else {
        (BLACK, WHITE)
    }
}

fn text_center_y(canvas: &mut impl Canvas, text: &str, x: i32, center_y: i32, scale: i32, color: Color, align: TextAlign) {
    let y = center_y - font::text_height(scale) / 2;
    canvas.draw_text(text, x, y, scale, color, align);
}

fn fit_text(text: &str, max_width: i32, scale: i32) -> String {
    if max_width <= 0 {
        return String::new();
    }
    if font::text_width(text, scale) <= max_width {
        return text.to_string();
    }
    let ellipsis = "...";
    let ellipsis_width = font::text_width(ellipsis, scale);
    if ellipsis_width > max_width {
        return ".".repeat((max_width / font::text_width(".", scale).max(1)).max(0) as usize);
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        let width = font::text_width(&candidate, scale);
        if width + ellipsis_width > max_width {
            break;
        }
        out = candidate;
        used += 1;
    }
    if used == 0 && !text.is_empty() {
        return ellipsis.to_string();
    }
    out.push_str(ellipsis);
    out
}

fn wrap_text(text: &str, max_width: i32, scale: i32) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if font::text_width(&candidate, scale) <= max_width {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if font::text_width(word, scale) <= max_width {
                current.push_str(word);
                continue;
            }
            for ch in word.chars() {
                let mut candidate = current.clone();
                candidate.push(ch);
                if font::text_width(&candidate, scale) > max_width && !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                current.push(ch);
            }
        }
        if !current.is_empty() || paragraph.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn draw_wrapped_centered(
    canvas: &mut impl Canvas,
    text: &str,
    rect: Rect,
    scale: i32,
    color: Color,
    max_lines: usize,
) {
    let line_height = font::line_step(scale);
    let lines = wrap_text(text, rect.w, scale);
    let visible = lines.len().min(max_lines.max(1));
    let total = visible as i32 * line_height - 3;
    let mut y = rect.y + (rect.h - total).max(0) / 2;
    for line in lines.iter().take(visible) {
        canvas.draw_text(line, rect.x, y, scale, color, TextAlign::Left);
        y += line_height;
    }
}

fn item_height(item: &ItemState, m: &Metrics) -> i32 {
    match item {
        ItemState::Header { .. } => m.title_height,
        ItemState::Label { .. } => m.label_height,
        ItemState::Slider { .. } => m.slider_height,
        ItemState::Progress { .. } => m.progress_height,
        ItemState::Input { multiline: true, .. } => m.input_multiline_height,
        ItemState::Input { .. } => m.input_height,
        _ => m.row_height,
    }
}

fn selected_y(items: &[ItemState], selected: usize, m: &Metrics) -> (i32, i32) {
    let mut y = m.padding;
    for (index, item) in items.iter().enumerate() {
        let h = item_height(item, m);
        if index == selected {
            return (y, h);
        }
        y += h + m.row_spacing;
    }
    (m.padding, m.row_height)
}

fn dot(canvas: &mut impl Canvas, x: i32, y: i32, color: Color, m: &Metrics) {
    canvas.fill_circle(x, y, m.dot_radius, color);
}

pub fn draw_ui(canvas: &mut impl Canvas, state: &UiState, width: i32, height: i32) {
    draw_ui_with_caret(canvas, state, width, height, None);
}

pub fn draw_ui_with_caret(
    canvas: &mut impl Canvas,
    state: &UiState,
    width: i32,
    height: i32,
    caret: Option<&Caret>,
) {
    draw_ui_with_metrics_and_caret(canvas, state, width, height, &Metrics::default(), caret);
}

pub fn draw_ui_with_metrics(
    canvas: &mut impl Canvas,
    state: &UiState,
    width: i32,
    height: i32,
    m: &Metrics,
) {
    draw_ui_with_metrics_and_caret(canvas, state, width, height, m, None);
}

pub fn draw_ui_with_metrics_and_caret(
    canvas: &mut impl Canvas,
    state: &UiState,
    width: i32,
    height: i32,
    m: &Metrics,
    caret: Option<&Caret>,
) {
    let (bg, fg) = theme(state);
    canvas.fill_rect(Rect::new(0, 0, width, height), bg);

    if let Some(overlay) = &state.overlay {
        draw_overlay(canvas, overlay, width, height, m, bg, fg);
    } else {
        draw_menu(canvas, state, width, height, m, bg, fg, caret);
    }

    if state.show_back_dot {
        canvas.fill_circle(
            m.padding + m.dot_radius,
            m.padding + m.dot_radius,
            m.dot_radius,
            fg,
        );
    }
}

fn draw_menu(
    canvas: &mut impl Canvas,
    state: &UiState,
    width: i32,
    height: i32,
    m: &Metrics,
    bg: Color,
    fg: Color,
    caret: Option<&Caret>,
) {
    let items = &state.items;
    let selected = items
        .iter()
        .position(|item| item_selected(item))
        .unwrap_or(0);
    let total = m.padding * 2
        + items.iter().map(|item| item_height(item, m)).sum::<i32>()
        + m.row_spacing * (items.len().saturating_sub(1) as i32);
    let (selected_row_y, selected_row_h) = selected_y(items, selected, m);
    let desired_scroll = (selected_row_y - (height - selected_row_h) / 2)
        .clamp(0, (total - height).max(0));
    let mut y = m.padding - desired_scroll;
    let row_width = width - m.padding * 2;

    for item in items {
        let h = item_height(item, m);
        if y + h >= 0 && y <= height {
            let rect = Rect::new(m.padding, y, row_width, h);
            draw_item(canvas, item, rect, m, bg, fg, caret);
        }
        y += h + m.row_spacing;
    }
}

fn item_selected(item: &ItemState) -> bool {
    match item {
        ItemState::Action { selected, .. }
        | ItemState::Toggle { selected, .. }
        | ItemState::Slider { selected, .. }
        | ItemState::Input { selected, .. }
        | ItemState::Choice { selected, .. }
        | ItemState::Multi { selected, .. }
        | ItemState::Time { selected, .. }
        | ItemState::Date { selected, .. }
        | ItemState::Color { selected, .. } => *selected,
        _ => false,
    }
}

fn draw_item(
    canvas: &mut impl Canvas,
    item: &ItemState,
    rect: Rect,
    m: &Metrics,
    bg: Color,
    fg: Color,
    caret: Option<&Caret>,
) {
    match item {
        ItemState::Header { text, .. } => {
            let text = fit_text(text, rect.w - m.row_padding * 2, m.title_scale);
            text_center_y(
                canvas,
                &text,
                rect.right() - m.row_padding,
                rect.y + rect.h / 2,
                m.title_scale,
                fg,
                TextAlign::Right,
            );
        }
        ItemState::Label { text, .. } => {
            draw_wrapped_centered(
                canvas,
                text,
                Rect::new(
                    rect.x + m.row_padding,
                    rect.y + 2,
                    rect.w - m.row_padding * 2,
                    rect.h - 4,
                ),
                m.small_scale,
                fg,
                3,
            );
        }
        ItemState::Slider {
            label,
            value,
            minimum,
            maximum,
            selected,
            ..
        } => {
            let (ink, surface) = if *selected {
                (bg, fg)
            } else {
                (fg, bg)
            };
            if *selected {
                canvas.fill_rect(rect, surface);
            }
            let ratio = if maximum > minimum {
                ((*value - *minimum) / (*maximum - *minimum)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let label = fit_text(label, rect.w - m.row_padding * 2 - 60, m.body_scale);
            text_center_y(
                canvas,
                &label,
                rect.x + m.row_padding,
                rect.y + 18,
                m.body_scale,
                ink,
                TextAlign::Left,
            );
            let value_text = format!("{}", value.round() as i32);
            text_center_y(
                canvas,
                &value_text,
                rect.right() - m.row_padding,
                rect.y + 18,
                m.body_scale,
                ink,
                TextAlign::Right,
            );
            let track = Rect::new(
                rect.x + m.row_padding,
                rect.y + 40,
                rect.w - m.row_padding * 2,
                6,
            );
            let muted = Color::rgba(ink.r, ink.g, ink.b, 96);
            canvas.fill_rect(track, muted);
            let fill_w = (track.w as f64 * ratio) as i32;
            canvas.fill_rect(Rect::new(track.x, track.y, fill_w, track.h), ink);
        }
        ItemState::Progress {
            label,
            value,
            minimum,
            maximum,
            unit,
            ..
        } => {
            let ratio = if maximum > minimum {
                ((*value - *minimum) / (*maximum - *minimum)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let label = fit_text(label, rect.w - m.row_padding * 2 - 72, m.body_scale);
            text_center_y(
                canvas,
                &label,
                rect.x + m.row_padding,
                rect.y + 18,
                m.body_scale,
                fg,
                TextAlign::Left,
            );
            let value_text = format!("{}{}", value.round() as i32, unit);
            text_center_y(
                canvas,
                &value_text,
                rect.right() - m.row_padding,
                rect.y + 18,
                m.body_scale,
                fg,
                TextAlign::Right,
            );
            let track = Rect::new(
                rect.x + m.row_padding,
                rect.y + 40,
                rect.w - m.row_padding * 2,
                6,
            );
            let muted = Color::rgba(fg.r, fg.g, fg.b, 96);
            canvas.fill_rect(track, muted);
            let fill_w = (track.w as f64 * ratio) as i32;
            canvas.fill_rect(Rect::new(track.x, track.y, fill_w, track.h), fg);
        }
        ItemState::Input { .. } => draw_input(canvas, item, rect, m, bg, fg, caret),
        ItemState::Color {
            label,
            red,
            green,
            blue,
            selected,
            ..
        } => {
            let (ink, surface) = if *selected { (bg, fg) } else { (fg, bg) };
            if *selected {
                canvas.fill_rect(rect, surface);
            }
            let swatch_size = 22;
            let text_width = rect.w - m.row_padding * 2 - swatch_size - 12;
            let label = fit_text(label, text_width, m.body_scale);
            text_center_y(
                canvas,
                &label,
                rect.x + m.row_padding,
                rect.y + rect.h / 2,
                m.body_scale,
                ink,
                TextAlign::Left,
            );
            let swatch = Rect::new(
                rect.right() - m.row_padding - swatch_size,
                rect.y + (rect.h - swatch_size) / 2,
                swatch_size,
                swatch_size,
            );
            canvas.fill_rect(
                swatch,
                Color::rgb((*red).clamp(0, 255) as u8, (*green).clamp(0, 255) as u8, (*blue).clamp(0, 255) as u8),
            );
            canvas.stroke_rect(swatch, 1, ink);
        }
        ItemState::Action {
            label,
            submenu,
            selected,
            ..
        } => draw_text_row(canvas, rect, m, bg, fg, label, None, *selected, *submenu),
        ItemState::Toggle {
            label,
            checked,
            selected,
            ..
        } => draw_text_row(
            canvas,
            rect,
            m,
            bg,
            fg,
            label,
            Some(if *checked { "ON" } else { "OFF" }),
            *selected,
            false,
        ),
        ItemState::Choice {
            label,
            value_text,
            selected,
            ..
        } => draw_text_row(canvas, rect, m, bg, fg, label, Some(value_text), *selected, true),
        ItemState::Multi {
            label,
            value_text,
            selected,
            ..
        } => draw_text_row(canvas, rect, m, bg, fg, label, Some(value_text), *selected, true),
        ItemState::Time {
            label,
            value_text,
            selected,
            ..
        } => draw_text_row(canvas, rect, m, bg, fg, label, Some(value_text), *selected, true),
        ItemState::Date {
            label,
            value_text,
            selected,
            ..
        } => draw_text_row(canvas, rect, m, bg, fg, label, Some(value_text), *selected, true),
    }
}

fn draw_text_row(
    canvas: &mut impl Canvas,
    rect: Rect,
    m: &Metrics,
    bg: Color,
    fg: Color,
    label: &str,
    value: Option<&str>,
    selected: bool,
    dot_visible: bool,
) {
    let (ink, surface) = if selected { (bg, fg) } else { (fg, bg) };
    if selected {
        canvas.fill_rect(rect, surface);
    }
    let right_reserved = m.row_padding + if dot_visible { 12 } else { 0 };
    let value_width = match value {
        Some(text) => font::text_width(text, m.small_scale).min(rect.w / 2),
        None => 0,
    };
    let label_max = rect.w - m.row_padding * 2 - right_reserved - value_width - 8;
    let label = fit_text(label, label_max.max(16), m.body_scale);
    text_center_y(
        canvas,
        &label,
        rect.x + m.row_padding,
        rect.y + rect.h / 2,
        m.body_scale,
        ink,
        TextAlign::Left,
    );
    if let Some(value) = value {
        let value = fit_text(value, rect.w / 2, m.small_scale);
        text_center_y(
            canvas,
            &value,
            rect.right() - right_reserved,
            rect.y + rect.h / 2,
            m.small_scale,
            ink,
            TextAlign::Right,
        );
    }
    if dot_visible {
        dot(
            canvas,
            rect.right() - m.row_padding - m.dot_radius,
            rect.y + rect.h / 2,
            ink,
            m,
        );
    }
}

fn clamp_boundary(text: &str, mut byte: usize) -> usize {
    byte = byte.min(text.len());
    while !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

fn draw_input(
    canvas: &mut impl Canvas,
    item: &ItemState,
    rect: Rect,
    m: &Metrics,
    bg: Color,
    fg: Color,
    caret: Option<&Caret>,
) {
    let ItemState::Input {
        id,
        label,
        placeholder,
        text,
        multiline,
        selected,
        style,
        invert_on_selected,
        ..
    } = item
    else {
        return;
    };
    let inverted = *selected && *invert_on_selected;
    let surface = if inverted { fg } else { bg };
    let ink = if inverted { bg } else { fg };
    if inverted {
        canvas.fill_rect(rect, surface);
    }
    if *selected {
        canvas.fill_rect(Rect::new(rect.x, rect.y, 4, rect.h), ink);
    }
    let inset = m.row_padding.max(8);
    let label_text = fit_text(label, rect.w - inset * 2, m.small_scale);
    text_center_y(
        canvas,
        &label_text,
        rect.x + inset,
        rect.y + 12,
        m.small_scale,
        ink,
        TextAlign::Left,
    );
    let box_rect = Rect::new(rect.x + inset, rect.y + 24, rect.w - inset * 2, rect.h - 30);
    if style == "bordered" && *selected {
        canvas.stroke_rect(box_rect, 2, ink);
    }
    let text_width = (box_rect.w - 12).max(0);
    let caret_active = caret.is_some_and(|caret| caret.id == id.as_str());
    if *multiline {
        let lines = if text.is_empty() {
            wrap_text(placeholder, text_width, m.body_scale)
        } else {
            wrap_text(text, text_width, m.body_scale)
        };
        let line_height = font::text_height(m.body_scale) + 4;
        let mut y = box_rect.y + 6;
        for line in lines
            .iter()
            .take(((box_rect.h - 6).max(0) / line_height.max(1)) as usize)
        {
            canvas.draw_text(
                line,
                box_rect.x + 6,
                y,
                m.body_scale,
                if text.is_empty() {
                    Color::rgba(ink.r, ink.g, ink.b, 140)
                } else {
                    ink
                },
                TextAlign::Left,
            );
            y += line_height;
        }
    } else {
        let placeholder_active = text.is_empty();
        let shown = if placeholder_active { placeholder.as_str() } else { text.as_str() };
        let shown = fit_text(shown, text_width, m.body_scale);
        text_center_y(
            canvas,
            &shown,
            box_rect.x + 6,
            box_rect.y + box_rect.h / 2,
            m.body_scale,
            if placeholder_active {
                Color::rgba(ink.r, ink.g, ink.b, 140)
            } else {
                ink
            },
            TextAlign::Left,
        );
        if let Some(caret) = caret.filter(|caret| caret.id == id.as_str()) {
            let max_bytes = text.len().min(caret.byte);
            let prefix = &text[..clamp_boundary(text, max_bytes)];
            let caret_x = box_rect.x + 6 + font::text_width(prefix, m.body_scale);
            let caret_height = box_rect.h - 12;
            canvas.fill_rect(
                Rect::new(
                    caret_x.min(box_rect.right() - 4),
                    box_rect.y + 6,
                    2,
                    caret_height.max(8),
                ),
                ink,
            );
        }
    }
    if *multiline && caret_active {
        let prefix = &text[..clamp_boundary(text, caret.map(|c| c.byte).unwrap_or(text.len()))];
        let lines = wrap_text(prefix, text_width, m.body_scale);
        let line_index = lines.len().saturating_sub(1) as i32;
        let column = font::text_width(lines.last().map(String::as_str).unwrap_or(""), m.body_scale);
        let line_height = font::text_height(m.body_scale) + 4;
        let max_line = ((box_rect.h - 30) / line_height.max(1)).max(0);
        let line = line_index.min(max_line);
        let caret_y = box_rect.y + 6 + line * line_height;
        canvas.fill_rect(
            Rect::new(
                (box_rect.x + 6 + column).min(box_rect.right() - 4),
                caret_y,
                2,
                font::text_height(m.body_scale),
            ),
            ink,
        );
    }
    if style == "underlined" && *selected {
        let underline_y = box_rect.y + box_rect.h - 2;
        canvas.fill_rect(Rect::new(box_rect.x, underline_y, box_rect.w, 2), ink);
    }
}

fn draw_overlay(
    canvas: &mut impl Canvas,
    overlay: &OverlayState,
    width: i32,
    height: i32,
    m: &Metrics,
    bg: Color,
    fg: Color,
) {
    match overlay {
        OverlayState::Slider { label, value, minimum, maximum } => {
            let label = fit_text(label, width - m.padding * 2, m.title_scale);
            text_center_y(canvas, &label, width / 2, height / 2 - 80, m.title_scale, fg, TextAlign::Center);
            let value_text = format!("{}", value.round() as i32);
            text_center_y(canvas, &value_text, width / 2, height / 2 - 20, m.title_scale, fg, TextAlign::Center);
            let ratio = if maximum > minimum {
                ((*value - *minimum) / (*maximum - *minimum)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let track = Rect::new(m.padding * 2, height / 2 + 40, width - m.padding * 4, 6);
            let muted = Color::rgba(fg.r, fg.g, fg.b, 96);
            canvas.fill_rect(track, muted);
            canvas.fill_rect(
                Rect::new(track.x, track.y, (track.w as f64 * ratio) as i32, track.h),
                fg,
            );
        }
        OverlayState::Choice { label, options } => {
            draw_choice_options(canvas, label, options, width, m, bg, fg);
        }
        OverlayState::Multi { label, options } => {
            draw_multi_options(canvas, label, options, width, m, bg, fg);
        }
        OverlayState::Time { label, hour, minute, active_field } => {
            draw_picker_label(canvas, label, width, m, fg);
            let box_y = height / 2 - 40;
            let fields = [format!("{:02}", hour), format!("{:02}", minute)];
            draw_picker_fields(canvas, width / 2, &fields, &[-36, 36], 48, box_y, *active_field, m, bg, fg);
            text_center_y(canvas, ":", width / 2, box_y + 24, m.title_scale, fg, TextAlign::Center);
        }
        OverlayState::Date { label, year, month, day, active_field } => {
            draw_picker_label(canvas, label, width, m, fg);
            let box_y = height / 2 - 40;
            let fields = [format!("{}", year), format!("{:02}", month), format!("{:02}", day)];
            draw_picker_fields(canvas, width / 2, &fields, &[-82, 0, 82], 64, box_y, *active_field, m, bg, fg);
            text_center_y(canvas, "-", width / 2, box_y + 24, m.title_scale, fg, TextAlign::Center);
        }
        OverlayState::Color { label, red, green, blue, active_field } => {
            draw_picker_label(canvas, label, width, m, fg);
            let swatch = Rect::new(width / 2 - 56, height / 2 - 100, 44, 44);
            canvas.fill_rect(
                swatch,
                Color::rgb((*red).clamp(0, 255) as u8, (*green).clamp(0, 255) as u8, (*blue).clamp(0, 255) as u8),
            );
            canvas.stroke_rect(swatch, 2, fg);
            let fields = [format!("{}", red), format!("{}", green), format!("{}", blue)];
            let box_y = height / 2 - 40;
            draw_picker_fields(canvas, width / 2, &fields, &[-72, 0, 72], 48, box_y, *active_field, m, bg, fg);
        }
    }
}

fn draw_choice_options(
    canvas: &mut impl Canvas,
    label: &str,
    options: &[ChoiceOptionState],
    width: i32,
    m: &Metrics,
    bg: Color,
    fg: Color,
) {
    let label = fit_text(label, width - m.padding * 2, m.title_scale);
    text_center_y(canvas, &label, width / 2, m.padding + 24, m.title_scale, fg, TextAlign::Center);
    let mut y = m.padding + m.title_height + m.row_spacing;
    for option in options {
        let rect = Rect::new(m.padding, y, width - m.padding * 2, m.row_height);
        draw_text_row(
            canvas,
            rect,
            m,
            bg,
            fg,
            &option.label,
            None,
            option.selected,
            option.current,
        );
        y += m.row_height + m.row_spacing;
    }
}

fn draw_multi_options(
    canvas: &mut impl Canvas,
    label: &str,
    options: &[MultiOptionState],
    width: i32,
    m: &Metrics,
    bg: Color,
    fg: Color,
) {
    let label = fit_text(label, width - m.padding * 2, m.title_scale);
    text_center_y(canvas, &label, width / 2, m.padding + 24, m.title_scale, fg, TextAlign::Center);
    let mut y = m.padding + m.title_height + m.row_spacing;
    for option in options {
        let rect = Rect::new(m.padding, y, width - m.padding * 2, m.row_height);
        draw_text_row(
            canvas,
            rect,
            m,
            bg,
            fg,
            &option.label,
            Some(if option.checked { "ON" } else { "OFF" }),
            option.selected,
            false,
        );
        y += m.row_height + m.row_spacing;
    }
}

fn draw_picker_label(canvas: &mut impl Canvas, label: &str, width: i32, m: &Metrics, fg: Color) {
    let label = fit_text(label, width - m.padding * 2, m.title_scale);
    text_center_y(canvas, &label, width / 2, m.padding + 24, m.title_scale, fg, TextAlign::Center);
}

#[allow(clippy::too_many_arguments)]
fn draw_picker_fields(
    canvas: &mut impl Canvas,
    center_x: i32,
    fields: &[String],
    offsets: &[i32],
    field_width: i32,
    y: i32,
    active_field: i32,
    m: &Metrics,
    bg: Color,
    fg: Color,
) {
    for (index, (field, offset)) in fields.iter().zip(offsets).enumerate() {
        let active = index as i32 == active_field;
        let x = center_x + offset - field_width / 2;
        let rect = Rect::new(x, y, field_width, 48);
        if active {
            canvas.fill_rect(rect, fg);
        }
        text_center_y(
            canvas,
            field,
            x + field_width / 2,
            y + 24,
            m.body_scale,
            if active { bg } else { fg },
            TextAlign::Center,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quick_ui_bridge::{ClientAction, Session};
    use quick_ui_compiler::compile_file_with_version;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct MockCanvas {
        rects: Vec<(Rect, Color)>,
        texts: Vec<String>,
    }

    impl Canvas for MockCanvas {
        fn fill_rect(&mut self, rect: Rect, color: Color) {
            self.rects.push((rect, color));
        }

        fn draw_text(&mut self, text: &str, _x: i32, _y: i32, _scale: i32, _color: Color, _align: TextAlign) {
            self.texts.push(text.to_string());
        }
    }

    fn session() -> Session {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "quick-ui-renderer-test-{}-{id}.qui",
            std::process::id()
        ));
        fs::write(
            &path,
            "root main\nmenu main\n  title heading \"Quick UI\"\n  toggle invert \"Invert colors\" value=false\n  slider volume \"Volume\" min=0 max=100 step=5 value=30\n  action about \"About\"\n",
        )
        .unwrap();
        let program = compile_file_with_version(&path, "0.5.0").unwrap();
        let _ = fs::remove_file(path);
        Session::new(program)
    }

    #[test]
    fn active_slider_overlay_uses_muted_track_and_active_line() {
        let overlay = OverlayState::Slider {
            label: "Volume".to_string(),
            value: 50.0,
            minimum: 0.0,
            maximum: 100.0,
        };
        let mut canvas = MockCanvas {
            rects: Vec::new(),
            texts: Vec::new(),
        };
        draw_overlay(
            &mut canvas,
            &overlay,
            240,
            426,
            &Metrics::default(),
            BLACK,
            WHITE,
        );
        assert!(
            canvas
                .rects
                .iter()
                .any(|(rect, color)| rect.h == 6 && color.a == 96),
            "missing muted slider track"
        );
        assert!(
            canvas
                .rects
                .iter()
                .any(|(rect, color)| rect.h == 6 && *color == WHITE),
            "missing active slider line"
        );
        let border_like = canvas
            .rects
            .iter()
            .filter(|(rect, color)| *color == WHITE && (rect.w == 2 || rect.h == 2))
            .count();
        assert_eq!(border_like, 0, "slider overlay must not be bordered");
    }

    #[test]
    fn draws_menu_and_selected_row_from_ui_state() {
        let mut session = session();
        let mut canvas = MockCanvas { rects: Vec::new(), texts: Vec::new() };
        draw_ui(&mut canvas, &session.state(), 480, 800);
        assert!(!canvas.rects.is_empty());
        assert!(canvas.texts.iter().any(|text| text == "Quick UI"));
        assert!(canvas.texts.iter().any(|text| text.contains("Invert colors")));

        let before = canvas.rects.len();
        let result = session.apply(ClientAction::Good);
        assert!(result.state.inverted);
        draw_ui(&mut canvas, &result.state, 480, 800);
        assert!(canvas.rects.len() > before);
    }
}
