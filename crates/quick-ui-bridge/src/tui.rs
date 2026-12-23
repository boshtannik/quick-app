//! Server-side ANSI terminal bridge over raw TCP or telnet.
//!
//! The client is a plain terminal: the server renders Quick UI state into
//! ANSI lines, streams them once on connect and then only changed lines, and
//! maps terminal key bytes back into normalized `ClientAction`s.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use quick_ui_compiler::Program;

use crate::ansi::{render_frame, EditorRender};
use crate::protocol::{ClientAction, ItemState, UiState};
use crate::session::Session;

const READ_TIMEOUT: Duration = Duration::from_millis(35);
const DEFAULT_WIDTH: usize = 80;
const DEFAULT_HEIGHT: usize = 24;
const MIN_WIDTH: usize = 20;
const MAX_WIDTH: usize = 500;
const MIN_HEIGHT: usize = 6;
const MAX_HEIGHT: usize = 200;
const IAC: u8 = 0xFF;
const TELNET_WILL: u8 = 0xFB;
const TELNET_DO: u8 = 0xFD;
const TELNET_SB: u8 = 0xFA;
const TELNET_SE: u8 = 0xF0;
const OPT_ECHO: u8 = 1;
const OPT_SUPPRESS_GO_AHEAD: u8 = 3;
const OPT_NAWS: u8 = 31;
const OPT_STATUS: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TuiOptions {
    pub raw: bool,
    pub width: usize,
    pub height: usize,
}

impl Default for TuiOptions {
    fn default() -> Self {
        Self {
            raw: false,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
        }
    }
}

pub fn parse_size(value: &str) -> Result<(usize, usize), String> {
    let Some((width, height)) = value.split_once('x').or_else(|| value.split_once('X')) else {
        return Err(format!("invalid size {value:?}; use COLSxROWS, e.g. 80x24"));
    };
    let width: usize = width
        .parse()
        .map_err(|_| format!("invalid terminal width in {value:?}"))?;
    let height: usize = height
        .parse()
        .map_err(|_| format!("invalid terminal height in {value:?}"))?;
    if !(MIN_WIDTH..=MAX_WIDTH).contains(&width) || !(MIN_HEIGHT..=MAX_HEIGHT).contains(&height) {
        return Err(format!(
            "terminal size out of range: width {MIN_WIDTH}..={MAX_WIDTH}, height {MIN_HEIGHT}..={MAX_HEIGHT}"
        ));
    }
    Ok((width, height))
}

pub fn serve_tui(program: Program, listen: &str, options: TuiOptions) -> Result<(), String> {
    let listener =
        TcpListener::bind(listen).map_err(|error| format!("bind {listen}: {error}"))?;
    let address = listener
        .local_addr()
        .map_err(|error| format!("listener address: {error}"))?;
    println!("ANSI terminal bridge listening on {address}");
    if options.raw {
        println!("  raw TCP mode; connect with: stty raw -echo; nc {} {}; stty sane", address.ip(), address.port());
    } else {
        println!("  telnet mode; connect with: telnet {} {}", address.ip(), address.port());
        println!("  (use './do tui --raw' for nc/socat without telnet negotiation)");
    }
    let _ = io::stdout().flush();
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(error) => {
                eprintln!("accept: {error}");
                continue;
            }
        };
        let program = program.clone();
        let spawned = thread::Builder::new()
            .name("quick-ui-tui-client".to_string())
            .spawn(move || {
                if let Err(error) = handle_client(stream, program, options) {
                    eprintln!("tui client: {error}");
                }
            });
        if let Err(error) = spawned {
            eprintln!("spawn tui client: {error}");
        }
    }
    Ok(())
}

fn handle_client(stream: TcpStream, program: Program, options: TuiOptions) -> Result<(), String> {
    stream
        .set_read_timeout(Some(READ_TIMEOUT))
        .map_err(|error| format!("set read timeout: {error}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|error| format!("set write timeout: {error}"))?;
    let _ = stream.set_nodelay(true);
    let mut writer = stream
        .try_clone()
        .map_err(|error| format!("clone stream: {error}"))?;
    let mut reader = stream;
    let telnet = !options.raw;
    if telnet {
        // WILL ECHO, WILL SUPPRESS-GO-AHEAD, DO NAWS, DO STATUS.
        let hello = [
            IAC, TELNET_WILL, OPT_ECHO,
            IAC, TELNET_WILL, OPT_SUPPRESS_GO_AHEAD,
            IAC, TELNET_DO, OPT_NAWS,
            IAC, TELNET_DO, OPT_STATUS,
        ];
        writer
            .write_all(&hello)
            .and_then(|()| writer.flush())
            .map_err(|error| format!("write telnet setup: {error}"))?;
    }

    let mut app = TerminalApp::new(program);
    let mut width = options.width;
    let mut height = options.height;
    let mut screen = ScreenWriter::new();
    let mut input = InputParser::new();
    let mut telnet_parser = TelnetParser::new();
    let mut dirty = true;
    let mut telnet_data = Vec::new();

    let outcome: Result<(), String> = 'client: loop {
        if dirty {
            let frame = app.render(width, height);
            if let Err(error) = screen.update(&mut writer, &frame, telnet) {
                break Err(error);
            }
            dirty = false;
        }
        let mut buffer = [0u8; 1024];
        match reader.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(count) => {
                let bytes = &buffer[..count];
                let keys = if telnet {
                    let mut resize = None;
                    telnet_data.clear();
                    telnet_parser.feed(bytes, &mut telnet_data, &mut resize);
                    if let Some((new_width, new_height)) = resize {
                        width = new_width.clamp(MIN_WIDTH, MAX_WIDTH);
                        height = new_height.clamp(MIN_HEIGHT, MAX_HEIGHT);
                        screen.invalidate();
                        dirty = true;
                    }
                    if telnet_data.is_empty() {
                        Vec::new()
                    } else {
                        input.feed(&telnet_data)
                    }
                } else {
                    input.feed(bytes)
                };
                for key in keys {
                    match app.handle_key(key) {
                        KeyOutcome::Changed => dirty = true,
                        KeyOutcome::Ignored => {}
                        KeyOutcome::Quit | KeyOutcome::Disconnect => break 'client Ok(()),
                    }
                }
            }
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock
                    || error.kind() == io::ErrorKind::TimedOut =>
            {
                if let Some(key) = input.flush_timeout() {
                    match app.handle_key(key) {
                        KeyOutcome::Changed => dirty = true,
                        KeyOutcome::Ignored => {}
                        KeyOutcome::Quit | KeyOutcome::Disconnect => break 'client Ok(()),
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => break Err(format!("read terminal: {error}")),
        }
    };
    let _ = write_client(&mut writer, b"\x1b[0m\x1b[?25h\x1b[?1049l", telnet);
    let _ = writer.flush();
    outcome
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyOutcome {
    Ignored,
    Changed,
    Quit,
    Disconnect,
}

#[derive(Debug, Clone)]
struct Editor {
    id: String,
    chars: Vec<char>,
    cursor: usize,
    numeric: bool,
    max_length: usize,
    multiline: bool,
}

impl Editor {
    fn text(&self) -> String {
        self.chars.iter().collect()
    }

    fn insert(&mut self, character: char) -> bool {
        if self.max_length > 0 && self.chars.len() >= self.max_length {
            return false;
        }
        if character == '\n' && !self.multiline {
            return false;
        }
        if self.numeric && !character.is_ascii_digit() {
            return false;
        }
        self.chars.insert(self.cursor, character);
        self.cursor += 1;
        true
    }

    fn backspace(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
        self.chars.remove(self.cursor);
        true
    }

    fn delete(&mut self) -> bool {
        if self.cursor >= self.chars.len() {
            return false;
        }
        self.chars.remove(self.cursor);
        true
    }
}

struct TerminalApp {
    session: Session,
    editor: Option<Editor>,
    quit: bool,
}

impl TerminalApp {
    fn new(program: Program) -> Self {
        Self {
            session: Session::new(program),
            editor: None,
            quit: false,
        }
    }

    fn render(&self, width: usize, height: usize) -> crate::ansi::Frame {
        let state = self.session.state();
        let editor = self.editor.as_ref().map(|editor| EditorRender {
            id: &editor.id,
            chars: &editor.chars,
            cursor: editor.cursor,
        });
        render_frame(&state, width, height, editor)
    }

    fn apply(&mut self, action: ClientAction) -> UiState {
        let result = self.session.apply(action);
        self.sync_editor(&result.state);
        if result.state.quit {
            self.quit = true;
        }
        result.state
    }

    fn sync_editor(&mut self, state: &UiState) {
        let Some(editing_id) = state.editing_id.as_deref() else {
            self.editor = None;
            return;
        };
        if self
            .editor
            .as_ref()
            .map(|editor| editor.id == editing_id)
            .unwrap_or(false)
        {
            return;
        }
        self.editor = state.items.iter().find_map(|item| match item {
            ItemState::Input {
                id,
                text,
                numeric,
                max_length,
                multiline,
                ..
            } if id == editing_id => {
                let chars: Vec<char> = text.chars().collect();
                Some(Editor {
                    id: id.clone(),
                    cursor: chars.len(),
                    chars,
                    numeric: *numeric,
                    max_length: usize::try_from((*max_length).max(0)).unwrap_or(0),
                    multiline: *multiline,
                })
            }
            _ => None,
        });
    }

    fn handle_key(&mut self, key: Key) -> KeyOutcome {
        if matches!(key, Key::CtrlC | Key::CtrlD) {
            return KeyOutcome::Disconnect;
        }
        if self.editor.is_some() {
            return self.handle_editor_key(key);
        }
        let action = match key {
            Key::Up | Key::Char('k') => Some(ClientAction::SelectBy { delta: -1 }),
            Key::Down | Key::Char('j') => Some(ClientAction::SelectBy { delta: 1 }),
            Key::Right | Key::Enter | Key::Char('l') => Some(ClientAction::Good),
            Key::Left | Key::Escape | Key::Backspace | Key::Char('h') => Some(ClientAction::Bad),
            _ => None,
        };
        let Some(action) = action else {
            return KeyOutcome::Ignored;
        };
        let state = self.apply(action);
        if state.quit {
            KeyOutcome::Quit
        } else {
            KeyOutcome::Changed
        }
    }

    fn handle_editor_key(&mut self, key: Key) -> KeyOutcome {
        let Some(editor) = self.editor.as_mut() else {
            return KeyOutcome::Ignored;
        };
        match key {
            Key::Escape => {
                self.editor = None;
                let state = self.apply(ClientAction::Bad);
                if state.quit {
                    KeyOutcome::Quit
                } else {
                    KeyOutcome::Changed
                }
            }
            Key::Enter => {
                if editor.multiline && editor.insert('\n') {
                    self.send_editor_text();
                    KeyOutcome::Changed
                } else {
                    KeyOutcome::Ignored
                }
            }
            Key::Backspace => {
                if editor.backspace() {
                    self.send_editor_text();
                    KeyOutcome::Changed
                } else {
                    KeyOutcome::Ignored
                }
            }
            Key::Delete => {
                if editor.delete() {
                    self.send_editor_text();
                    KeyOutcome::Changed
                } else {
                    KeyOutcome::Ignored
                }
            }
            Key::Left => {
                if editor.cursor > 0 {
                    editor.cursor -= 1;
                    KeyOutcome::Changed
                } else {
                    KeyOutcome::Ignored
                }
            }
            Key::Right => {
                if editor.cursor < editor.chars.len() {
                    editor.cursor += 1;
                    KeyOutcome::Changed
                } else {
                    KeyOutcome::Ignored
                }
            }
            Key::Home => {
                editor.cursor = 0;
                KeyOutcome::Changed
            }
            Key::End => {
                editor.cursor = editor.chars.len();
                KeyOutcome::Changed
            }
            Key::Char(character) => {
                if editor.insert(character) {
                    self.send_editor_text();
                    KeyOutcome::Changed
                } else {
                    KeyOutcome::Ignored
                }
            }
            Key::Tab | Key::Up | Key::Down => KeyOutcome::Ignored,
            Key::CtrlC | Key::CtrlD => KeyOutcome::Disconnect,
        }
    }

    fn send_editor_text(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let action = ClientAction::TextEdit {
            id: editor.id.clone(),
            text: editor.text(),
        };
        self.apply(action);
    }
}

struct ScreenWriter {
    started: bool,
    width: usize,
    height: usize,
    previous: Vec<String>,
}

impl ScreenWriter {
    fn new() -> Self {
        Self {
            started: false,
            width: 0,
            height: 0,
            previous: Vec::new(),
        }
    }

    fn invalidate(&mut self) {
        self.width = 0;
        self.height = 0;
        self.previous.clear();
    }

    fn update(&mut self, writer: &mut TcpStream, frame: &crate::ansi::Frame, telnet: bool) -> Result<(), String> {
        let mut output = String::new();
        if !self.started {
            output.push_str("\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H");
            self.started = true;
        }
        if self.width != frame.width || self.height != frame.height {
            output.push_str("\x1b[2J\x1b[H");
            self.width = frame.width;
            self.height = frame.height;
            self.previous = vec![String::new(); frame.height];
        }
        for (index, line) in frame.lines.iter().enumerate() {
            if self.previous.get(index) != Some(line) {
                output.push_str(&format!("\x1b[{};1H{}", index + 1, line));
                self.previous[index] = line.clone();
            }
        }
        if !output.is_empty() {
            write_client(writer, output.as_bytes(), telnet)?;
            writer
                .flush()
                .map_err(|error| format!("flush terminal: {error}"))?;
        }
        Ok(())
    }
}

fn write_client(stream: &mut TcpStream, bytes: &[u8], telnet: bool) -> Result<(), String> {
    let result = if telnet {
        let mut escaped = Vec::with_capacity(bytes.len());
        for byte in bytes {
            if *byte == IAC {
                escaped.push(IAC);
            }
            escaped.push(*byte);
        }
        stream.write_all(&escaped)
    } else {
        stream.write_all(bytes)
    };
    result.map_err(|error| format!("write terminal: {error}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Char(char),
    Enter,
    Escape,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Tab,
    CtrlC,
    CtrlD,
}

struct InputParser {
    pending: Vec<u8>,
    swallow_after_cr: bool,
}

impl InputParser {
    fn new() -> Self {
        Self {
            pending: Vec::new(),
            swallow_after_cr: false,
        }
    }

    fn feed(&mut self, bytes: &[u8]) -> Vec<Key> {
        self.pending.extend_from_slice(bytes);
        let mut keys = Vec::new();
        loop {
            if self.pending.is_empty() {
                break;
            }
            if self.swallow_after_cr {
                if matches!(self.pending[0], b'\n' | 0) {
                    self.pending.remove(0);
                    self.swallow_after_cr = false;
                    continue;
                }
                self.swallow_after_cr = false;
            }
            let first = self.pending[0];
            if first == 0x1b {
                let Some((key, consumed)) = parse_escape(&self.pending) else {
                    break;
                };
                self.pending.drain(..consumed);
                if let Some(key) = key {
                    keys.push(key);
                }
                continue;
            }
            if first == b'\r' || first == b'\n' {
                self.pending.remove(0);
                if first == b'\r' {
                    self.swallow_after_cr = true;
                }
                keys.push(Key::Enter);
                continue;
            }
            if first == b'\t' {
                self.pending.remove(0);
                keys.push(Key::Tab);
                continue;
            }
            if first == 0x7f || first == 0x08 {
                self.pending.remove(0);
                keys.push(Key::Backspace);
                continue;
            }
            if first == 0x03 {
                self.pending.remove(0);
                keys.push(Key::CtrlC);
                continue;
            }
            if first == 0x04 {
                self.pending.remove(0);
                keys.push(Key::CtrlD);
                continue;
            }
            if first < 0x20 {
                self.pending.remove(0);
                continue;
            }
            if first < 0x80 {
                self.pending.remove(0);
                keys.push(Key::Char(first as char));
                continue;
            }
            let expected = utf8_len(first);
            let Some(expected) = expected else {
                self.pending.remove(0);
                continue;
            };
            if self.pending.len() < expected {
                break;
            }
            let bytes = &self.pending[..expected];
            match std::str::from_utf8(bytes) {
                Ok(text) => {
                    if let Some(character) = text.chars().next() {
                        keys.push(Key::Char(character));
                    }
                    self.pending.drain(..expected);
                }
                Err(_) => {
                    self.pending.remove(0);
                }
            }
        }
        keys
    }

    fn flush_timeout(&mut self) -> Option<Key> {
        if self.pending.first() == Some(&0x1b) {
            self.pending.clear();
            Some(Key::Escape)
        } else if self.pending.is_empty() {
            None
        } else {
            self.pending.clear();
            None
        }
    }
}

fn utf8_len(first: u8) -> Option<usize> {
    match first {
        0xC2..=0xDF => Some(2),
        0xE0..=0xEF => Some(3),
        0xF0..=0xF4 => Some(4),
        _ => None,
    }
}

fn parse_escape(pending: &[u8]) -> Option<(Option<Key>, usize)> {
    if pending.len() == 1 {
        return None;
    }
    let second = pending[1];
    if second == b'[' || second == b'O' {
        let mut end = None;
        for (index, byte) in pending.iter().enumerate().skip(2) {
            if (0x40..=0x7E).contains(byte) {
                end = Some(index);
                break;
            }
        }
        let Some(end) = end else {
            return None;
        };
        let final_byte = pending[end];
        let parameters = &pending[2..end];
        let key = match final_byte {
            b'A' => Some(Key::Up),
            b'B' => Some(Key::Down),
            b'C' => Some(Key::Right),
            b'D' => Some(Key::Left),
            b'H' => Some(Key::Home),
            b'F' => Some(Key::End),
            b'~' => match parameters {
                b"1" | b"7" => Some(Key::Home),
                b"3" => Some(Key::Delete),
                b"4" | b"8" => Some(Key::End),
                _ => None,
            },
            _ => None,
        };
        return Some((key, end + 1));
    }
    // Esc followed by a printable key: emit Escape and leave the following
    // byte for normal processing.
    Some((Some(Key::Escape), 1))
}

struct TelnetParser {
    state: TelnetState,
    subneg: Vec<u8>,
}

enum TelnetState {
    Data,
    Iac,
    SkipOption,
    Subneg,
    SubnegIac,
}

impl TelnetParser {
    fn new() -> Self {
        Self {
            state: TelnetState::Data,
            subneg: Vec::new(),
        }
    }

    fn feed(&mut self, bytes: &[u8], data: &mut Vec<u8>, resize: &mut Option<(usize, usize)>) {
        for &byte in bytes {
            match self.state {
                TelnetState::Data => {
                    if byte == IAC {
                        self.state = TelnetState::Iac;
                    } else {
                        data.push(byte);
                    }
                }
                TelnetState::Iac => match byte {
                    IAC => {
                        data.push(IAC);
                        self.state = TelnetState::Data;
                    }
                    TELNET_SB => {
                        self.subneg.clear();
                        self.state = TelnetState::Subneg;
                    }
                    0xFB..=0xFE => {
                        self.state = TelnetState::SkipOption;
                    }
                    _ => {
                        self.state = TelnetState::Data;
                    }
                },
                TelnetState::SkipOption => {
                    self.state = TelnetState::Data;
                }
                TelnetState::Subneg => {
                    if byte == IAC {
                        self.state = TelnetState::SubnegIac;
                    } else {
                        self.subneg.push(byte);
                    }
                }
                TelnetState::SubnegIac => match byte {
                    TELNET_SE => {
                        process_subneg(&self.subneg, resize);
                        self.subneg.clear();
                        self.state = TelnetState::Data;
                    }
                    IAC => {
                        self.subneg.push(IAC);
                        self.state = TelnetState::Subneg;
                    }
                    _ => {
                        self.state = TelnetState::Subneg;
                    }
                },
            }
        }
    }
}

fn process_subneg(bytes: &[u8], resize: &mut Option<(usize, usize)>) {
    if bytes.len() >= 5 && bytes[0] == OPT_NAWS {
        let width = u16::from_be_bytes([bytes[1], bytes[2]]) as usize;
        let height = u16::from_be_bytes([bytes[3], bytes[4]]) as usize;
        if width >= MIN_WIDTH && height >= MIN_HEIGHT {
            *resize = Some((width, height));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_size_and_rejects_bad_sizes() {
        assert_eq!(parse_size("80x24").unwrap(), (80, 24));
        assert_eq!(parse_size("120X40").unwrap(), (120, 40));
        assert!(parse_size("10x24").is_err());
        assert!(parse_size("80").is_err());
    }

    #[test]
    fn parses_arrows_escape_and_editing_keys() {
        let mut parser = InputParser::new();
        assert_eq!(
            parser.feed(b"\x1b[A\x1b[B\x1b[C\x1b[D"),
            vec![Key::Up, Key::Down, Key::Right, Key::Left]
        );
        assert_eq!(
            parser.feed(b"\r\n\x7f\x08\x03\x04"),
            vec![Key::Enter, Key::Backspace, Key::Backspace, Key::CtrlC, Key::CtrlD]
        );
        assert_eq!(parser.feed(b"\x1b"), Vec::new());
        assert_eq!(parser.flush_timeout(), Some(Key::Escape));
        assert_eq!(parser.feed("é".as_bytes()), vec![Key::Char('é')]);
        assert_eq!(parser.feed(b"\x1b[3~"), vec![Key::Delete]);
        assert_eq!(parser.feed(b"\x1b[1;2C"), vec![Key::Right]);
    }

    #[test]
    fn telnet_parser_handles_naws_and_iac_escaping() {
        let mut parser = TelnetParser::new();
        let mut data = Vec::new();
        let mut resize = None;
        let input = [
            IAC, TELNET_WILL, OPT_NAWS,
            IAC, TELNET_SB, OPT_NAWS, 0, 100, 0, 30, IAC, TELNET_SE,
            b'a', IAC, 0xFF, b'b', b'j',
        ];
        parser.feed(&input, &mut data, &mut resize);
        assert_eq!(resize, Some((100, 30)));
        assert_eq!(data, vec![b'a', 0xFF, b'b', b'j']);
    }
}
