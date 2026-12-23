//! Server-side ANSI renderer for the semantic bridge state.
//!
//! The renderer turns `UiState` into full-width terminal lines with the same
//! monochrome styling and hierarchy as the Quick UI components. The terminal
//! client only draws the emitted ANSI stream and returns keystrokes.

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::protocol::{ItemState, OverlayState, UiState};

const MARGIN: usize = 2;
const MIN_WIDTH: usize = 20;
const MIN_HEIGHT: usize = 6;
const CARET: char = '▌';

#[derive(Debug, Clone)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct EditorRender<'a> {
    pub id: &'a str,
    pub chars: &'a [char],
    pub cursor: usize,
}

#[derive(Debug, Clone, Copy, Default)]
struct Style {
    selected: bool,
    fixed_selected: bool,
    bold: bool,
    dim: bool,
    fg: Option<(u8, u8, u8)>,
}

impl Style {
    fn normal() -> Self {
        Self::default()
    }

    fn selected(self) -> Self {
        Self {
            selected: true,
            ..self
        }
    }

    fn bold(self) -> Self {
        Self {
            bold: true,
            ..self
        }
    }

    fn dim(self) -> Self {
        Self {
            dim: true,
            ..self
        }
    }

    fn fg(self, red: u8, green: u8, blue: u8) -> Self {
        Self {
            fg: Some((red, green, blue)),
            ..self
        }
    }

    fn with_selected(self, selected: bool) -> Self {
        if selected {
            self.selected()
        } else {
            self
        }
    }

    fn fixed(self) -> Self {
        Self {
            fixed_selected: true,
            ..self
        }
    }
}

#[derive(Debug, Clone)]
struct Span {
    text: String,
    style: Style,
}

impl Span {
    fn new(text: impl Into<String>, style: Style) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }
}

#[derive(Debug, Clone)]
struct StyledLine {
    base: Style,
    spans: Vec<Span>,
}

impl StyledLine {
    fn blank() -> Self {
        Self {
            base: Style::normal(),
            spans: Vec::new(),
        }
    }

    fn from_spans(base: Style, spans: Vec<Span>) -> Self {
        Self { base, spans }
    }
}

pub fn render_frame(
    state: &UiState,
    width: usize,
    height: usize,
    editor: Option<EditorRender<'_>>,
) -> Frame {
    let width = width.max(MIN_WIDTH);
    let height = height.max(MIN_HEIGHT);
    let mut lines = Vec::new();
    let mut selected_range: Option<(usize, usize)> = None;

    if state.quit {
        let style = Style::normal().bold();
        lines.push(centered_line("Application quit.", width, style));
    } else {
        if state.show_back_dot {
            lines.push(dot_line(width));
        }
        if let Some(overlay) = &state.overlay {
            append_overlay_lines(&mut lines, overlay, width);
        } else {
            if !state.show_back_dot {
                lines.push(blank_line(width));
            }
            let inner = inner_width(width);
            for item in &state.items {
                let start = lines.len();
                let item_lines = item_lines(item, width, inner, editor);
                let selected = matches!(
                    item,
                    ItemState::Action { selected: true, .. }
                        | ItemState::Toggle { selected: true, .. }
                        | ItemState::Slider { selected: true, .. }
                        | ItemState::Input { selected: true, .. }
                        | ItemState::Choice { selected: true, .. }
                        | ItemState::Multi { selected: true, .. }
                        | ItemState::Time { selected: true, .. }
                        | ItemState::Date { selected: true, .. }
                        | ItemState::Color { selected: true, .. }
                );
                let count = item_lines.len();
                lines.extend(item_lines);
                if selected {
                    selected_range = Some((start, start + count));
                }
            }
        }
    }

    let offset = if state.overlay.is_none() && lines.len() > height {
        selected_range
            .map(|(start, end)| {
                let center = (start + end) / 2;
                let desired = center.saturating_sub(height / 2);
                desired.min(lines.len().saturating_sub(height))
            })
            .unwrap_or(0)
    } else {
        0
    };
    let view: Vec<&StyledLine> = lines.iter().skip(offset).take(height).collect();
    let mut rendered: Vec<String> = view
        .iter()
        .map(|line| line_to_ansi(line, width, state.inverted))
        .collect();
    while rendered.len() < height {
        rendered.push(line_to_ansi(&StyledLine::blank(), width, state.inverted));
    }
    Frame {
        width,
        height,
        lines: rendered,
    }
}

fn item_lines(
    item: &ItemState,
    width: usize,
    inner: usize,
    editor: Option<EditorRender<'_>>,
) -> Vec<StyledLine> {
    match item {
        ItemState::Header { text, .. } => vec![right_aligned_line(text, width, Style::normal().bold())],
        ItemState::Label { text, .. } => wrap_text(text, inner)
            .into_iter()
            .map(|line| padded_line(&line, width, Style::normal().dim()))
            .collect(),
        ItemState::Action {
            label,
            submenu,
            selected,
            ..
        } => {
            let right = if *submenu { "●" } else { "" };
            vec![justify_line(
                label,
                vec![Span::new(right, Style::normal())],
                *selected,
                width,
            )]
        }
        ItemState::Toggle {
            label,
            checked,
            selected,
            ..
        } => vec![justify_line(
            label,
            vec![Span::new(if *checked { "ON" } else { "OFF" }, Style::normal().bold())],
            *selected,
            width,
        )],
        ItemState::Slider {
            label,
            value,
            minimum,
            maximum,
            selected,
            ..
        } => slider_lines(
            label,
            *value,
            *minimum,
            *maximum,
            *selected,
            width,
            inner,
        ),
        ItemState::Progress {
            label,
            value,
            minimum,
            maximum,
            unit,
            ..
        } => {
            let value_text = format!("{}{unit}", value.round() as i64);
            let ratio = ratio(*value, *minimum, *maximum);
            let mut lines = vec![justify_line(
                label,
                vec![Span::new(value_text, Style::normal().bold())],
                false,
                width,
            )];
            lines.push(track_line(ratio, width, inner, false));
            lines
        }
        ItemState::Input {
            id,
            label,
            placeholder,
            text,
            numeric: _,
            max_length: _,
            selected,
            ..
        } => {
            let editing = editor.as_ref().filter(|view| view.id == id.as_str());
            let content = if let Some(view) = editing {
                Some(text_with_caret(view.chars, view.cursor))
            } else if text.is_empty() {
                None
            } else {
                Some(text.clone())
            };
            input_lines(label, content, placeholder, *selected, width, inner)
        }
        ItemState::Choice {
            label,
            value_text,
            selected,
            ..
        }
        | ItemState::Multi {
            label,
            value_text,
            selected,
            ..
        }
        | ItemState::Time {
            label,
            value_text,
            selected,
            ..
        }
        | ItemState::Date {
            label,
            value_text,
            selected,
            ..
        } => {
            let right = format!("{value_text} ●");
            vec![justify_line(
                label,
                vec![Span::new(right, Style::normal().bold())],
                *selected,
                width,
            )]
        }
        ItemState::Color {
            label,
            red,
            green,
            blue,
            selected,
            ..
        } => vec![justify_line(
            label,
            vec![Span::new(
                "██",
                Style::normal().fg(*red as u8, *green as u8, *blue as u8),
            )],
            *selected,
            width,
        )],
    }
}

fn input_lines(
    label: &str,
    content: Option<String>,
    placeholder: &str,
    selected: bool,
    width: usize,
    inner: usize,
) -> Vec<StyledLine> {
    let prefix = format!("{label}: ");
    let placeholder_mode = content.is_none() && !placeholder.is_empty();
    let body = match content {
        Some(content) => content,
        None if placeholder_mode => placeholder.to_string(),
        None => String::new(),
    };
    let continuation = "  ";
    let prefix_width = display_width(&prefix);
    let wrap_width = inner.saturating_sub(prefix_width.max(2)).max(4);
    let wrapped = wrap_text(&body, wrap_width);
    let mut lines = Vec::new();
    for (index, segment) in wrapped.into_iter().enumerate() {
        let mut spans = Vec::new();
        if index == 0 {
            spans.push(Span::new(prefix.clone(), Style::normal().bold()));
        } else {
            spans.push(Span::new(continuation, Style::normal()));
        }
        let body_style = if placeholder_mode {
            Style::normal().dim()
        } else {
            Style::normal()
        };
        spans.push(Span::new(segment, body_style));
        lines.push(row_line(spans, selected, width));
    }
    if lines.is_empty() {
        lines.push(row_line(
            vec![Span::new(prefix, Style::normal().bold())],
            selected,
            width,
        ));
    }
    lines
}

fn slider_lines(
    label: &str,
    value: f64,
    minimum: f64,
    maximum: f64,
    selected: bool,
    width: usize,
    inner: usize,
) -> Vec<StyledLine> {
    let value_text = format!("{}", value.round() as i64);
    let head = justify_line(
        label,
        vec![Span::new(value_text, Style::normal().bold())],
        selected,
        width,
    );
    let track_width = inner.saturating_sub(2).max(1);
    let filled = ((ratio(value, minimum, maximum) * track_width as f64).round() as usize)
        .min(track_width);
    let track = format!(
        "[{}{}]",
        "#".repeat(filled),
        "-".repeat(track_width - filled)
    );
    let track_line = row_line(vec![Span::new(track, Style::normal())], selected, width);
    vec![head, track_line]
}

fn track_line(ratio: f64, width: usize, inner: usize, selected: bool) -> StyledLine {
    let track_width = inner.saturating_sub(2).max(1);
    let filled = ((ratio * track_width as f64).round() as usize).min(track_width);
    let track = format!(
        "[{}{}]",
        "#".repeat(filled),
        "-".repeat(track_width - filled)
    );
    row_line(vec![Span::new(track, Style::normal())], selected, width)
}

fn append_overlay_lines(lines: &mut Vec<StyledLine>, overlay: &OverlayState, width: usize) {
    match overlay {
        OverlayState::Slider {
            label,
            value,
            minimum,
            maximum,
        } => {
            let inner = inner_width(width);
            lines.extend(slider_lines(
                label, *value, *minimum, *maximum, true, width, inner,
            ));
        }
        OverlayState::Choice { label, options } => {
            lines.push(right_aligned_line(label, width, Style::normal().bold()));
            for option in options {
                let right = if option.current { "●" } else { "" };
                lines.push(justify_line(
                    &option.label,
                    vec![Span::new(right, Style::normal())],
                    option.selected,
                    width,
                ));
            }
        }
        OverlayState::Multi { label, options } => {
            lines.push(right_aligned_line(label, width, Style::normal().bold()));
            for option in options {
                lines.push(justify_line(
                    &option.label,
                    vec![Span::new(
                        if option.checked { "ON" } else { "OFF" },
                        Style::normal().bold(),
                    )],
                    option.selected,
                    width,
                ));
            }
        }
        OverlayState::Time {
            label,
            hour,
            minute,
            active_field,
        } => {
            let hour_style = if *active_field == 0 {
                Style::normal().fixed()
            } else {
                Style::normal()
            };
            let minute_style = if *active_field == 1 {
                Style::normal().fixed()
            } else {
                Style::normal()
            };
            let widgets = vec![
                Span::new(format!(" {:02} ", hour), hour_style),
                Span::new(":", Style::normal().selected()),
                Span::new(format!(" {:02} ", minute), minute_style),
            ];
            lines.push(justify_spans(
                label,
                widgets,
                true,
                width,
            ));
        }
        OverlayState::Date {
            label,
            year,
            month,
            day,
            active_field,
        } => {
            let style_for = |field: i32| {
                if *active_field == field {
                    Style::normal().fixed()
                } else {
                    Style::normal()
                }
            };
            let widgets = vec![
                Span::new(format!(" {year} "), style_for(0)),
                Span::new("-", Style::normal().selected()),
                Span::new(format!(" {month:02} "), style_for(1)),
                Span::new("-", Style::normal().selected()),
                Span::new(format!(" {day:02} "), style_for(2)),
            ];
            lines.push(justify_spans(label, widgets, true, width));
        }
        OverlayState::Color {
            label,
            red,
            green,
            blue,
            active_field,
        } => {
            let style_for = |field: i32| {
                if *active_field == field {
                    Style::normal().fixed()
                } else {
                    Style::normal()
                }
            };
            let widgets = vec![
                Span::new(
                    "██",
                    Style::normal().fg(*red as u8, *green as u8, *blue as u8),
                ),
                Span::new(format!(" {red:>3} "), style_for(0)),
                Span::new(format!(" {green:>3} "), style_for(1)),
                Span::new(format!(" {blue:>3} "), style_for(2)),
            ];
            lines.push(justify_spans(label, widgets, true, width));
        }
    }
}

fn text_with_caret(chars: &[char], cursor: usize) -> String {
    let cursor = cursor.min(chars.len());
    let mut out = String::with_capacity(chars.len() + 2);
    for (index, character) in chars.iter().enumerate() {
        if index == cursor {
            out.push(CARET);
        }
        out.push(*character);
    }
    if cursor >= chars.len() {
        out.push(CARET);
    }
    out
}

fn inner_width(width: usize) -> usize {
    width.saturating_sub(MARGIN * 2).max(1)
}

fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

fn char_width(character: char) -> usize {
    UnicodeWidthChar::width(character).unwrap_or(0)
}

fn blank_line(width: usize) -> StyledLine {
    StyledLine::from_spans(
        Style::normal(),
        vec![Span::new(" ".repeat(width), Style::normal())],
    )
}

fn dot_line(width: usize) -> StyledLine {
    let inner = inner_width(width);
    let mut spans = vec![Span::new(" ".repeat(MARGIN), Style::normal())];
    spans.push(Span::new("●", Style::normal()));
    spans.push(Span::new(" ".repeat(inner.saturating_sub(1)), Style::normal()));
    spans.push(Span::new(" ".repeat(MARGIN), Style::normal()));
    StyledLine::from_spans(Style::normal(), spans)
}

fn padded_line(text: &str, width: usize, style: Style) -> StyledLine {
    let inner = inner_width(width);
    let clipped = elide(text, inner);
    let used = display_width(&clipped);
    row_line(
        vec![
            Span::new(clipped, style),
            Span::new(" ".repeat(inner.saturating_sub(used)), style),
        ],
        false,
        width,
    )
}

fn right_aligned_line(text: &str, width: usize, style: Style) -> StyledLine {
    let inner = inner_width(width);
    let clipped = elide(text, inner);
    let used = display_width(&clipped);
    row_line(
        vec![
            Span::new(" ".repeat(inner.saturating_sub(used)), Style::normal()),
            Span::new(clipped, style),
        ],
        false,
        width,
    )
}

fn centered_line(text: &str, width: usize, style: Style) -> StyledLine {
    let inner = inner_width(width);
    let clipped = elide(text, inner);
    let used = display_width(&clipped);
    let left = inner.saturating_sub(used) / 2;
    row_line(
        vec![
            Span::new(" ".repeat(left), Style::normal()),
            Span::new(clipped, style),
            Span::new(
                " ".repeat(inner.saturating_sub(left + used)),
                Style::normal(),
            ),
        ],
        false,
        width,
    )
}

fn justify_line(label: &str, right: Vec<Span>, selected: bool, width: usize) -> StyledLine {
    justify_spans(label, right, selected, width)
}

fn justify_spans(label: &str, right: Vec<Span>, selected: bool, width: usize) -> StyledLine {
    let inner = inner_width(width);
    let right_width: usize = right.iter().map(|span| display_width(&span.text)).sum();
    let keep_left = inner.saturating_sub(right_width + 1).max(1);
    let label = elide(label, keep_left);
    let label_width = display_width(&label);
    let gap = inner.saturating_sub(label_width + right_width);
    let mut spans = vec![Span::new(label, Style::normal())];
    if gap > 0 {
        spans.push(Span::new(" ".repeat(gap), Style::normal()));
    }
    spans.extend(right);
    row_line(spans, selected, width)
}

fn row_line(spans: Vec<Span>, selected: bool, width: usize) -> StyledLine {
    let inner = inner_width(width);
    let mut inner_spans = Vec::new();
    let mut used = 0usize;
    for span in spans {
        if used >= inner {
            break;
        }
        let remaining = inner - used;
        let text = truncate_to_width(&span.text, remaining);
        let span_width = display_width(&text);
        if span_width > 0 {
            let style = if span.style.fixed_selected {
                span.style
            } else {
                span.style.with_selected(selected)
            };
            inner_spans.push(Span::new(text, style));
            used += span_width;
        }
    }
    if used < inner {
        inner_spans.push(Span::new(
            " ".repeat(inner - used),
            Style::normal().with_selected(selected),
        ));
    }
    let mut full = Vec::new();
    full.push(Span::new(" ".repeat(MARGIN), Style::normal()));
    full.extend(inner_spans);
    full.push(Span::new(" ".repeat(MARGIN), Style::normal()));
    StyledLine::from_spans(Style::normal(), full)
}

fn line_to_ansi(line: &StyledLine, width: usize, inverted: bool) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for span in &line.spans {
        if used >= width {
            break;
        }
        let remaining = width - used;
        let text = truncate_to_width(&span.text, remaining);
        let span_width = display_width(&text);
        if span_width == 0 {
            continue;
        }
        out.push_str(&style_sgr(span.style, inverted));
        out.push_str(&text);
        used += span_width;
    }
    if used < width {
        out.push_str(&style_sgr(line.base, inverted));
        out.push_str(&" ".repeat(width - used));
    }
    out.push_str("\x1b[0m");
    out
}

fn style_sgr(style: Style, inverted: bool) -> String {
    let (normal_fg, normal_bg, selected_fg, selected_bg) = if inverted {
        (30, 47, 37, 40)
    } else {
        (37, 40, 30, 47)
    };
    let (fg, bg) = if style.selected {
        (selected_fg, selected_bg)
    } else {
        (normal_fg, normal_bg)
    };
    let mut codes = vec!["0".to_string()];
    if let Some((red, green, blue)) = style.fg {
        codes.push(format!("38;2;{red};{green};{blue}"));
    } else {
        codes.push(fg.to_string());
    }
    codes.push(bg.to_string());
    if style.bold {
        codes.push("1".to_string());
    }
    if style.dim {
        codes.push("2".to_string());
    }
    format!("\x1b[{}m", codes.join(";"))
}

fn ratio(value: f64, minimum: f64, maximum: f64) -> f64 {
    if maximum > minimum {
        ((value - minimum) / (maximum - minimum)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn elide(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if display_width(text) <= width {
        return text.to_string();
    }
    if width == 1 {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for character in text.chars() {
        let character_width = char_width(character);
        if used + character_width + 1 > width {
            break;
        }
        out.push(character);
        used += character_width;
    }
    out.push('…');
    out
}

fn truncate_to_width(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for character in text.chars() {
        if character == '\n' || character == '\r' {
            continue;
        }
        let character_width = char_width(character);
        if used + character_width > width {
            break;
        }
        out.push(character);
        used += character_width;
    }
    out
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        let mut line_width = 0usize;
        for word in paragraph.split(' ') {
            let word_width = display_width(word);
            if line_width > 0 && line_width + 1 + word_width > width {
                out.push(std::mem::take(&mut line));
                line_width = 0;
            }
            if line_width > 0 {
                line.push(' ');
                line_width += 1;
            }
            if word_width <= width {
                line.push_str(word);
                line_width += word_width;
            } else {
                for character in word.chars() {
                    let character_width = char_width(character);
                    if line_width > 0 && line_width + character_width > width {
                        out.push(std::mem::take(&mut line));
                        line_width = 0;
                    }
                    line.push(character);
                    line_width += character_width;
                }
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use quick_ui_compiler::compile_file_with_version;

    use super::*;
    use crate::protocol::{ClientAction, OverlayState};
    use crate::session::Session;

    const UI: &str = "\
root main
menu main
  title heading \"Quick UI\"
  label hint \"Swipe up/down to select\"
  toggle invert \"Invert colors\" value=false
  slider volume \"Volume\" min=0 max=100 step=5 value=30
  input name \"Name\" placeholder=\"Type your name\" max-length=8 style=none invert-on-selected=true
  action playground \"Playground\" to=playground
  action quit \"Quit\"
menu playground
  title pg_heading \"Playground\"
  choice fps \"FPS limit\" options=\"5,15,30\" value=2
  time alarm \"Alarm\" value=\"07:30\"
  color accent \"Accent color\" value=\"#3a7bd5\"
";

    fn test_session() -> Session {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("ansi-test-{}-{id}.qui", std::process::id()));
        fs::write(&path, UI).unwrap();
        let program = compile_file_with_version(&path, "0.5.0").unwrap();
        let _ = fs::remove_file(&path);
        Session::new(program)
    }

    fn plain(frame: &Frame) -> Vec<String> {
        frame
            .lines
            .iter()
            .map(|line| {
                let mut out = String::new();
                let mut chars = line.chars();
                while let Some(character) = chars.next() {
                    if character == '\x1b' {
                        while let Some(next) = chars.next() {
                            if next.is_ascii_alphabetic() {
                                break;
                            }
                        }
                    } else {
                        out.push(character);
                    }
                }
                out
            })
            .collect()
    }

    #[test]
    fn renders_main_menu_components_and_selection() {
        let session = test_session();
        let frame = render_frame(&session.state(), 80, 24, None);
        assert_eq!(frame.lines.len(), 24);
        let text = plain(&frame);
        assert!(text.iter().any(|line| line.contains("Quick UI")));
        assert!(text.iter().any(|line| line.contains("Invert colors")));
        assert!(text.iter().any(|line| line.contains("OFF")));
        assert!(text.iter().any(|line| line.contains("Volume") && line.contains("30")));
        assert!(text.iter().any(|line| line.contains("Name: Type your name")));
        assert!(text.iter().any(|line| line.contains("Playground") && line.contains('●')));
        // Selected row uses swapped SGR colors (black on white in normal theme).
        let selected_line = frame
            .lines
            .iter()
            .find(|line| line.contains("Invert colors"))
            .unwrap();
        assert!(selected_line.contains("\x1b[0;30;47m"));
    }

    #[test]
    fn renders_choice_and_picker_overlays_and_editor_caret() {
        let mut session = test_session();
        // Enter playground: select ordinal 3 (invert, volume, name, playground).
        for _ in 0..3 {
            session.apply(ClientAction::SelectBy { delta: 1 });
        }
        session.apply(ClientAction::Good);
        // First selectable in playground is the FPS choice picker.
        let result = session.apply(ClientAction::Good);
        assert!(matches!(result.state.overlay, Some(OverlayState::Choice { .. })));
        let frame = render_frame(&result.state, 80, 24, None);
        let text = plain(&frame);
        assert!(text.iter().any(|line| line.contains("FPS limit")));
        assert!(text.iter().any(|line| line.contains('●')));
        assert!(text.iter().any(|line| line.contains("30") && line.contains('●')));

        // Cancel, open time and date/color via selecting alarm.
        session.apply(ClientAction::Bad);
        session.apply(ClientAction::SelectBy { delta: 1 });
        let result = session.apply(ClientAction::Good);
        assert!(matches!(result.state.overlay, Some(OverlayState::Time { .. })));
        let text = plain(&render_frame(&result.state, 80, 24, None));
        assert!(text.iter().any(|line| line.contains("Alarm")));
        assert!(text.iter().any(|line| line.contains("07") && line.contains("30")));
        session.apply(ClientAction::Bad);
        session.apply(ClientAction::SelectBy { delta: 1 });
        let result = session.apply(ClientAction::Good);
        assert!(matches!(result.state.overlay, Some(OverlayState::Color { .. })));
        let text = plain(&render_frame(&result.state, 80, 24, None));
        assert!(text.iter().any(|line| line.contains("Accent color")));
        assert!(text.iter().any(|line| line.contains("58") && line.contains("213")));

        // Main menu input editing with caret rendering.
        let mut session = test_session();
        session.apply(ClientAction::SelectBy { delta: 1 });
        session.apply(ClientAction::SelectBy { delta: 1 }); // Name
        let opened = session.apply(ClientAction::Good);
        assert_eq!(opened.state.editing_id.as_deref(), Some("name"));
        let chars: Vec<char> = "Bob".chars().collect();
        let frame = render_frame(
            &opened.state,
            80,
            24,
            Some(EditorRender {
                id: "name",
                chars: &chars,
                cursor: 1,
            }),
        );
        let text = plain(&frame);
        assert!(text.iter().any(|line| line.contains("Name: B▌ob")));
    }

    #[test]
    fn wraps_long_text_and_pads_to_terminal_width() {
        let session = test_session();
        let frame = render_frame(&session.state(), 30, 10, None);
        assert_eq!(frame.lines.len(), 10);
        let text = plain(&frame);
        assert!(text.iter().any(|line| line.contains("Playground")));
        assert!(text.iter().all(|line| display_width(line) <= 30));
    }
}
