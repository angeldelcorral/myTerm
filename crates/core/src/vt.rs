//! A VT/ANSI escape-sequence parser that drives a [`Grid`].

use crate::cell::{Attrs, Color};
use crate::grid::Grid;
use crate::modes::TermModes;
use crate::mouse::MouseModes;

/// Most parameters kept for one CSI sequence; extras are ignored. xterm keeps 16,
/// and without a cap a stream of `;` grows the vector without bound.
const MAX_PARAMS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    Charset,
    Csi,
    Osc,
    OscEscape,
    Utf8,
}

/// Incremental VT parser. Feed it the bytes read from a PTY.
#[derive(Debug)]
pub struct VtParser {
    grid: Grid,
    state: State,
    private: char,
    params: Vec<u32>,
    cur: u32,
    cur_active: bool,
    utf8_buf: [u8; 4],
    utf8_have: usize,
    utf8_len: usize,
    osc: Vec<u8>,
    /// Window title set by the program with OSC 0 or 2.
    title: Option<String>,
    /// Working directory reported with OSC 7.
    cwd: Option<String>,
    mouse: MouseModes,
    modes: TermModes,
    /// Number of BEL characters seen (useful for notifications).
    pub bell_count: u64,
    /// Answers to the program's queries, waiting to be written to the PTY.
    replies: Vec<u8>,
}

impl VtParser {
    /// Create a parser over a freshly allocated grid.
    pub fn new(cols: usize, rows: usize, scrollback: usize) -> Self {
        Self {
            grid: Grid::new(cols, rows, scrollback),
            state: State::Ground,
            private: '\0',
            params: Vec::new(),
            cur: 0,
            cur_active: false,
            utf8_buf: [0; 4],
            utf8_have: 0,
            utf8_len: 0,
            osc: Vec::new(),
            title: None,
            cwd: None,
            mouse: MouseModes::default(),
            modes: TermModes::default(),
            bell_count: 0,
            replies: Vec::new(),
        }
    }

    /// Take the answers to the queries seen so far (cursor position, device
    /// attributes). They must be written back to the child: ConPTY and many
    /// shells wait for them before printing anything.
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies)
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    pub fn grid_mut(&mut self) -> &mut Grid {
        &mut self.grid
    }

    /// The other modes the running program asked for.
    pub fn modes(&self) -> TermModes {
        self.modes
    }

    /// The mouse reporting the running program asked for.
    pub fn mouse_modes(&self) -> MouseModes {
        self.mouse
    }

    /// Feed a chunk of bytes. Sequences may span chunk boundaries.
    pub fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.byte(byte);
        }
    }

    fn byte(&mut self, byte: u8) {
        match self.state {
            State::Ground => self.ground(byte),
            State::Escape => self.escape(byte),
            State::Charset => self.state = State::Ground,
            State::Csi => self.csi(byte),
            State::Osc => self.osc(byte),
            State::OscEscape => self.osc_escape(byte),
            State::Utf8 => self.utf8(byte),
        }
    }

    fn ground(&mut self, byte: u8) {
        match byte {
            0x1b => self.state = State::Escape,
            0x07 => self.bell_count += 1,
            0x08 => self.grid.backspace(),
            0x09 => self.grid.tab(),
            0x0a..=0x0c => self.grid.line_feed(),
            0x0d => self.grid.carriage_return(),
            0x00..=0x1f | 0x7f => {}
            0x20..=0x7e => self.grid.put_char(byte as char),
            _ => self.start_utf8(byte),
        }
    }

    fn start_utf8(&mut self, byte: u8) {
        let len = match byte {
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => 0,
        };
        if len == 0 {
            return;
        }
        self.utf8_buf[0] = byte;
        self.utf8_have = 1;
        self.utf8_len = len;
        self.state = State::Utf8;
    }

    fn utf8(&mut self, byte: u8) {
        // A truncated sequence must not eat the next byte: drop the partial
        // character and handle this byte normally (it may be an ESC).
        if !(0x80..=0xbf).contains(&byte) {
            self.state = State::Ground;
            self.ground(byte);
            return;
        }
        if self.utf8_have < 4 {
            self.utf8_buf[self.utf8_have] = byte;
            self.utf8_have += 1;
        }
        if self.utf8_have >= self.utf8_len {
            if let Ok(text) = std::str::from_utf8(&self.utf8_buf[..self.utf8_have]) {
                for ch in text.chars() {
                    self.grid.put_char(ch);
                }
            }
            self.state = State::Ground;
        }
    }

    fn escape(&mut self, byte: u8) {
        match byte {
            b'[' => {
                self.state = State::Csi;
                self.params.clear();
                self.private = '\0';
                self.cur = 0;
                self.cur_active = false;
            }
            b']' | b'P' => {
                // OSC and DCS are captured/discarded until BEL or ST.
                self.state = State::Osc;
                self.osc.clear();
            }
            b'7' => {
                self.grid.save_cursor();
                self.state = State::Ground;
            }
            b'8' => {
                self.grid.restore_cursor();
                self.state = State::Ground;
            }
            b'D' => {
                self.grid.line_feed();
                self.state = State::Ground;
            }
            b'E' => {
                self.grid.newline();
                self.state = State::Ground;
            }
            b'M' => {
                self.grid.reverse_index();
                self.state = State::Ground;
            }
            b'c' => {
                self.grid.reset();
                self.modes = TermModes::default();
                self.mouse = MouseModes::default();
                self.state = State::Ground;
            }
            b'(' | b')' | b'*' | b'+' | b'-' | b'/' | b'#' => self.state = State::Charset,
            _ => self.state = State::Ground,
        }
    }

    fn csi(&mut self, byte: u8) {
        match byte {
            b'0'..=b'9' => {
                self.cur = self
                    .cur
                    .saturating_mul(10)
                    .saturating_add((byte - b'0') as u32);
                self.cur_active = true;
            }
            b';' | b':' => {
                if self.params.len() < MAX_PARAMS {
                    self.params.push(self.cur);
                }
                self.cur = 0;
                self.cur_active = false;
            }
            b'?' | b'>' | b'<' | b'=' => {
                if self.params.is_empty() && !self.cur_active {
                    self.private = byte as char;
                }
            }
            0x20..=0x2f => {}
            0x40..=0x7e => {
                if self.cur_active && self.params.len() < MAX_PARAMS {
                    self.params.push(self.cur);
                }
                self.dispatch_csi(byte as char);
                self.state = State::Ground;
            }
            _ => self.state = State::Ground,
        }
    }

    fn dispatch_csi(&mut self, final_byte: char) {
        let params = std::mem::take(&mut self.params);
        // Sequences with a private marker (`>`, `<`, `=`, `?`) mean something
        // different from their plain forms (`ESC[>4;2m` is not SGR). Only the
        // mouse modes of `CSI ? Pm h/l` are implemented; the rest are ignored.
        if self.private != '\0' {
            if self.private == '?' && matches!(final_byte, 'h' | 'l') {
                for mode in &params {
                    self.private_mode(*mode, final_byte == 'h');
                }
            }
            return;
        }
        let count = |i: usize| -> usize {
            let value = params.get(i).copied().unwrap_or(0);
            if value == 0 {
                1
            } else {
                value as usize
            }
        };
        match final_byte {
            'm' => self.apply_sgr(&params),
            'H' | 'f' => self.grid.set_cursor(count(0), count(1)),
            'A' => self.grid.move_up(count(0)),
            'B' => self.grid.move_down(count(0)),
            'C' => self.grid.move_right(count(0)),
            'D' => self.grid.move_left(count(0)),
            'E' => {
                self.grid.move_down(count(0));
                self.grid.carriage_return();
            }
            'F' => {
                self.grid.move_up(count(0));
                self.grid.carriage_return();
            }
            'G' => self.grid.set_cursor_col(count(0)),
            'd' => self.grid.set_cursor_row(count(0)),
            'J' => self
                .grid
                .erase_in_display(params.first().copied().unwrap_or(0) as u8),
            'K' => self
                .grid
                .erase_in_line(params.first().copied().unwrap_or(0) as u8),
            'L' => self.grid.insert_lines(count(0)),
            'M' => self.grid.delete_lines(count(0)),
            'P' => self.grid.delete_chars(count(0)),
            '@' => self.grid.insert_chars(count(0)),
            'X' => self.grid.erase_chars(count(0)),
            'S' => self.grid.scroll_up(count(0)),
            'T' => self.grid.scroll_down(count(0)),
            'r' => {
                let margin = |i: usize| params.get(i).copied().unwrap_or(0) as usize;
                self.grid.set_scroll_region(margin(0), margin(1));
            }
            'n' => match params.first().copied().unwrap_or(0) {
                5 => self.replies.extend_from_slice(b"\x1b[0n"),
                6 => {
                    let (row, col) = self.grid.cursor();
                    let report = format!("\x1b[{};{}R", row + 1, col + 1);
                    self.replies.extend_from_slice(report.as_bytes());
                }
                _ => {}
            },
            // Primary device attributes: a VT100 with advanced video.
            'c' if params.first().copied().unwrap_or(0) == 0 => {
                self.replies.extend_from_slice(b"\x1b[?1;2c");
            }
            // Ansi modes and tab stops are TODO.
            'h' | 'l' | 'c' | 'g' => {}
            _ => {}
        }
    }

    /// `CSI ? <mode> h` (`on`) or `l`. Modes not listed here are ignored.
    fn private_mode(&mut self, mode: u32, on: bool) {
        match mode {
            // 1049 also saves the cursor on the way in and restores it on the way out.
            1049 if on => {
                if !self.grid.is_alt() {
                    self.grid.save_cursor();
                }
                self.grid.enter_alt();
            }
            1049 => {
                if self.grid.leave_alt() {
                    self.grid.restore_cursor();
                }
            }
            47 | 1047 if on => self.grid.enter_alt(),
            47 | 1047 => {
                self.grid.leave_alt();
            }
            _ => {
                if !self.modes.set(mode, on) {
                    self.mouse.set(mode, on);
                }
            }
        }
    }

    fn apply_sgr(&mut self, params: &[u32]) {
        if params.is_empty() {
            self.grid.attrs = Attrs::default();
            return;
        }
        let mut attrs = self.grid.attrs;
        let mut i = 0;
        while i < params.len() {
            let value = params[i];
            match value {
                0 => attrs = Attrs::default(),
                1 => attrs.bold = true,
                2 => attrs.dim = true,
                3 => attrs.italic = true,
                4 => attrs.underline = true,
                5 | 6 => attrs.blink = true,
                7 => attrs.reverse = true,
                8 => attrs.hidden = true,
                9 => attrs.strikethrough = true,
                22 => {
                    attrs.bold = false;
                    attrs.dim = false;
                }
                23 => attrs.italic = false,
                24 => attrs.underline = false,
                25 => attrs.blink = false,
                27 => attrs.reverse = false,
                28 => attrs.hidden = false,
                29 => attrs.strikethrough = false,
                30..=37 => attrs.fg = Color::Indexed((value - 30) as u8),
                39 => attrs.fg = Color::Default,
                40..=47 => attrs.bg = Color::Indexed((value - 40) as u8),
                49 => attrs.bg = Color::Default,
                90..=97 => attrs.fg = Color::Indexed((value - 90 + 8) as u8),
                100..=107 => attrs.bg = Color::Indexed((value - 100 + 8) as u8),
                38 => {
                    if let Some((color, next)) = parse_extended_color(params, i) {
                        attrs.fg = color;
                        i = next;
                    }
                }
                48 => {
                    if let Some((color, next)) = parse_extended_color(params, i) {
                        attrs.bg = color;
                        i = next;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        self.grid.attrs = attrs;
    }

    fn osc(&mut self, byte: u8) {
        match byte {
            0x07 => {
                self.finish_osc();
                self.state = State::Ground;
            }
            // CAN and SUB abort a control string.
            0x18 | 0x1a => {
                self.osc.clear();
                self.state = State::Ground;
            }
            0x1b => self.state = State::OscEscape,
            _ => {
                if self.osc.len() < 4096 {
                    self.osc.push(byte);
                }
            }
        }
    }

    fn osc_escape(&mut self, byte: u8) {
        if byte == b'\\' {
            self.finish_osc();
            self.state = State::Ground;
        } else {
            // ESC not followed by `\` aborts the string and starts a new sequence.
            self.osc.clear();
            self.state = State::Escape;
            self.escape(byte);
        }
    }

    fn finish_osc(&mut self) {
        let payload = String::from_utf8_lossy(&self.osc).into_owned();
        self.osc.clear();
        let Some((code, value)) = payload.split_once(';') else {
            return;
        };
        match code {
            "0" | "2" => self.title = Some(value.trim().to_string()).filter(|t| !t.is_empty()),
            "7" => self.cwd = path_from_uri(value),
            _ => {}
        }
    }

    /// The title the running program set, if any.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The working directory the shell reported with OSC 7, if any.
    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }
}

/// The path in a `file://host/path` URI, with `%XX` escapes decoded.
fn path_from_uri(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let path = &rest[rest.find('/')?..];
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    Some(String::from_utf8_lossy(&out).into_owned()).filter(|p| !p.is_empty())
}

fn parse_extended_color(params: &[u32], i: usize) -> Option<(Color, usize)> {
    match params.get(i + 1).copied()? {
        5 => {
            let index = params.get(i + 2).copied()? as u8;
            Some((Color::Indexed(index), i + 2))
        }
        2 => {
            let r = params.get(i + 2).copied()? as u8;
            let g = params.get(i + 3).copied()? as u8;
            let b = params.get(i + 4).copied()? as u8;
            Some((Color::Rgb(r, g, b), i + 4))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::Color;

    fn parser() -> VtParser {
        VtParser::new(10, 4, 100)
    }

    #[test]
    fn prints_ascii() {
        let mut p = parser();
        p.feed(b"hello");
        assert_eq!(p.grid().cell(0, 0).ch, 'h');
        assert_eq!(p.grid().cell(0, 4).ch, 'o');
        assert_eq!(p.grid().cursor(), (0, 5));
    }

    #[test]
    fn crlf_moves_to_next_line() {
        let mut p = parser();
        p.feed(b"ab\r\ncd");
        assert_eq!(p.grid().cell(0, 0).ch, 'a');
        assert_eq!(p.grid().cell(1, 0).ch, 'c');
    }

    #[test]
    fn wraps_at_width() {
        let mut p = VtParser::new(3, 3, 10);
        p.feed(b"abcd");
        assert_eq!(p.grid().cell(0, 0).ch, 'a');
        assert_eq!(p.grid().cell(1, 0).ch, 'd');
    }

    #[test]
    fn sgr_basic_colors() {
        let mut p = parser();
        p.feed(b"\x1b[31mR\x1b[0mN");
        assert_eq!(p.grid().cell(0, 0).attrs.fg, Color::Indexed(1));
        assert_eq!(p.grid().cell(0, 1).attrs.fg, Color::Default);
    }

    #[test]
    fn sgr_truecolor() {
        let mut p = parser();
        p.feed(b"\x1b[38;2;10;20;30mX");
        assert_eq!(p.grid().cell(0, 0).attrs.fg, Color::Rgb(10, 20, 30));
    }

    #[test]
    fn cursor_position() {
        let mut p = parser();
        p.feed(b"\x1b[2;3HX");
        assert_eq!(p.grid().cell(1, 2).ch, 'X');
    }

    #[test]
    fn cursor_position_report_answers_with_one_based_row_and_column() {
        let mut p = parser();
        p.feed(b"\x1b[2;3H\x1b[6n");
        assert_eq!(p.take_replies(), b"\x1b[2;3R");
    }

    #[test]
    fn cursor_position_report_at_the_origin() {
        let mut p = parser();
        p.feed(b"\x1b[6n");
        assert_eq!(p.take_replies(), b"\x1b[1;1R");
    }

    #[test]
    fn status_report_says_the_terminal_is_fine() {
        let mut p = parser();
        p.feed(b"\x1b[5n");
        assert_eq!(p.take_replies(), b"\x1b[0n");
    }

    #[test]
    fn primary_device_attributes_identify_a_vt100_with_options() {
        let mut p = parser();
        p.feed(b"\x1b[c");
        assert_eq!(p.take_replies(), b"\x1b[?1;2c");
        p.feed(b"\x1b[0c");
        assert_eq!(p.take_replies(), b"\x1b[?1;2c");
    }

    #[test]
    fn replies_are_taken_once_and_split_chunks_still_answer() {
        let mut p = parser();
        p.feed(b"\x1b[6");
        assert!(p.take_replies().is_empty());
        p.feed(b"n");
        assert_eq!(p.take_replies(), b"\x1b[1;1R");
        assert!(p.take_replies().is_empty());
    }

    #[test]
    fn private_and_unknown_reports_get_no_answer() {
        let mut p = parser();
        // `CSI ? 6 n` (DECXCPR) and `CSI > c` are not answered.
        p.feed(b"\x1b[?6n\x1b[>c\x1b[7n");
        assert!(p.take_replies().is_empty());
    }

    #[test]
    fn erase_line_to_end() {
        let mut p = parser();
        p.feed(b"abcdef\x1b[3G\x1b[K");
        assert_eq!(p.grid().cell(0, 1).ch, 'b');
        assert_eq!(p.grid().cell(0, 2).ch, ' ');
        assert_eq!(p.grid().cell(0, 5).ch, ' ');
    }

    #[test]
    fn scrolls_into_scrollback() {
        let mut p = VtParser::new(5, 2, 10);
        p.feed(b"1\r\n2\r\n3");
        assert_eq!(p.grid().scrollback_len(), 1);
        assert_eq!(p.grid().cell(0, 0).ch, '2');
        assert_eq!(p.grid().cell(1, 0).ch, '3');
    }

    #[test]
    fn utf8_multibyte() {
        let mut p = parser();
        p.feed("ñ".as_bytes());
        assert_eq!(p.grid().cell(0, 0).ch, 'ñ');
        assert_eq!(p.grid().cursor().1, 1);
    }

    #[test]
    fn tab_advances_to_stop() {
        let mut p = VtParser::new(20, 2, 10);
        p.feed(b"a\tb");
        assert_eq!(p.grid().cell(0, 0).ch, 'a');
        assert_eq!(p.grid().cell(0, 8).ch, 'b');
    }

    #[test]
    fn sequence_split_across_chunks() {
        let mut p = parser();
        p.feed(b"\x1b[3");
        p.feed(b"1mZ");
        assert_eq!(p.grid().cell(0, 0).ch, 'Z');
        assert_eq!(p.grid().cell(0, 0).attrs.fg, Color::Indexed(1));
    }
}

#[cfg(test)]
mod hardening_tests {
    use super::*;
    use crate::cell::Color;
    use std::time::{Duration, Instant};

    #[test]
    fn csi_parameters_are_capped() {
        let mut p = VtParser::new(80, 24, 0);
        p.feed(b"\x1b[");
        p.feed(&vec![b';'; 100_000]);
        assert!(
            p.params.len() <= 32,
            "{} parameters were stored",
            p.params.len()
        );
    }

    #[test]
    fn a_large_insert_char_sequence_does_not_stall_the_parser() {
        let mut p = VtParser::new(80, 24, 0);
        let start = Instant::now();
        p.feed(b"\x1b[100000@");
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "took {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn the_largest_csi_count_is_handled_instantly() {
        let mut p = VtParser::new(80, 24, 0);
        let start = Instant::now();
        p.feed(b"\x1b[4294967295@\x1b[4294967295P\x1b[4294967295X\x1b[4294967295L\x1b[4294967295M\x1b[4294967295S\x1b[4294967295T");
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "took {:?}",
            start.elapsed()
        );
        assert_eq!(p.grid().screen().len(), 24);
    }

    fn row(p: &VtParser, r: usize) -> String {
        p.grid().screen()[r]
            .iter()
            .map(|c| c.ch)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    #[test]
    fn private_csi_sgr_does_not_change_text_attributes() {
        let mut p = VtParser::new(20, 3, 0);
        p.feed(b"\x1b[>4;2mX");
        let a = p.grid().cell(0, 0).attrs;
        assert!(!a.underline && !a.dim);
    }

    #[test]
    fn plain_sgr_still_applies() {
        let mut p = VtParser::new(20, 3, 0);
        p.feed(b"\x1b[4mX");
        assert!(p.grid().cell(0, 0).attrs.underline);
    }

    #[test]
    fn private_modes_with_question_mark_are_still_ignored_safely() {
        let mut p = VtParser::new(20, 3, 0);
        p.feed(b"\x1b[?25lA");
        assert_eq!(row(&p, 0), "A");
    }

    #[test]
    fn truncated_utf8_does_not_swallow_an_escape_sequence() {
        let mut p = VtParser::new(30, 3, 0);
        p.feed(&[0xe2, 0x1b, b'[', b'3', b'1', b'm', b'X']);
        assert_eq!(row(&p, 0), "X");
        assert_eq!(p.grid().cell(0, 0).attrs.fg, Color::Indexed(1));
    }

    #[test]
    fn truncated_utf8_followed_by_ascii_keeps_the_ascii() {
        let mut p = VtParser::new(30, 3, 0);
        p.feed(&[0xe2, b'A', b'B']);
        assert_eq!(row(&p, 0), "AB");
    }

    #[test]
    fn valid_utf8_still_prints() {
        let mut p = VtParser::new(30, 3, 0);
        p.feed("é€".as_bytes());
        assert_eq!(row(&p, 0), "é€");
    }

    #[test]
    fn can_cancels_an_unterminated_osc() {
        let mut p = VtParser::new(40, 3, 0);
        p.feed(b"\x1b]0;title\x18visible");
        assert_eq!(row(&p, 0), "visible");
    }

    #[test]
    fn esc_inside_osc_starts_a_new_sequence() {
        let mut p = VtParser::new(40, 3, 0);
        p.feed(b"\x1b]0;title\x1b[31mX");
        assert_eq!(row(&p, 0), "X");
    }

    #[test]
    fn terminated_osc_is_still_swallowed() {
        let mut p = VtParser::new(40, 3, 0);
        p.feed(b"\x1b]0;title\x07ok\x1b]0;t2\x1b\\!");
        assert_eq!(row(&p, 0), "ok!");
    }

    #[test]
    fn mouse_modes_follow_decset_and_decrst() {
        use crate::mouse::Tracking;
        let mut p = VtParser::new(10, 3, 0);
        assert!(!p.mouse_modes().active());
        p.feed(b"\x1b[?1000h\x1b[?1006h");
        assert_eq!(p.mouse_modes().tracking, Tracking::Press);
        assert!(p.mouse_modes().sgr);
        // Several modes in one sequence, split across chunks.
        p.feed(b"\x1b[?10");
        p.feed(b"02;25h");
        assert_eq!(p.mouse_modes().tracking, Tracking::Drag);
        p.feed(b"\x1b[?1002l\x1b[?1006l");
        assert_eq!(p.mouse_modes(), MouseModes::default());
    }

    #[test]
    fn other_private_sequences_still_change_nothing() {
        let mut p = VtParser::new(10, 3, 0);
        p.feed(b"\x1b[?25lab\x1b[>4;2mc");
        assert_eq!(p.grid().cell(0, 0).ch, 'a');
        assert_eq!(p.grid().cell(0, 2).ch, 'c');
        assert!(!p.mouse_modes().active());
    }

    fn screen_text(p: &VtParser) -> Vec<String> {
        (0..p.grid().rows())
            .map(|r| {
                (0..p.grid().cols())
                    .map(|c| p.grid().cell(r, c).ch)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn a_scroll_region_scrolls_only_its_rows() {
        let mut p = VtParser::new(6, 5, 10);
        // Rows 1..5, then margins on rows 2-4 (1-based), cursor on the last margin row.
        p.feed(b"\x1b[1;1Hone\x1b[2;1Htwo\x1b[3;1Hthree\x1b[4;1Hfour\x1b[5;1Hfive");
        p.feed(b"\x1b[2;4r\x1b[4;1H\n");
        assert_eq!(
            screen_text(&p),
            vec!["one", "three", "four", "", "five"],
            "rows outside the region stay, rows inside move up"
        );
        assert_eq!(
            p.grid().scrollback_len(),
            0,
            "a partial region adds no history"
        );
        assert_eq!(
            p.grid().cursor(),
            (3, 0),
            "the cursor stays on the last margin row"
        );
    }

    #[test]
    fn reverse_index_scrolls_down_at_the_top_margin() {
        let mut p = VtParser::new(6, 4, 0);
        p.feed(b"\x1b[1;1Ha\x1b[2;1Hb\x1b[3;1Hc\x1b[4;1Hd\x1b[2;3r\x1b[2;1H\x1bM");
        assert_eq!(screen_text(&p), vec!["a", "", "b", "d"]);
    }

    #[test]
    fn setting_margins_homes_the_cursor_and_bad_margins_are_ignored() {
        let mut p = VtParser::new(6, 5, 0);
        p.feed(b"\x1b[3;3Hx\x1b[2;4r");
        assert_eq!(p.grid().cursor(), (0, 0));
        // top >= bottom changes nothing: not the region and not the cursor.
        p.feed(b"\x1b[3;3H\x1b[4;2r");
        assert_eq!(p.grid().cursor(), (2, 2));
        p.feed(b"\x1b[4;1H\n");
        assert_eq!(p.grid().cursor(), (3, 0), "the 2-4 region is still set");
        // `CSI r` alone restores the whole screen.
        p.feed(b"\x1b[r\x1b[1;1Hq\x1b[5;1H\n");
        assert_eq!(
            p.grid().cell(0, 0).ch,
            ' ',
            "a full-screen scroll moved the first line out"
        );
    }

    #[test]
    fn a_one_row_screen_keeps_its_cursor_when_margins_are_refused() {
        let mut p = VtParser::new(6, 1, 0);
        p.feed(b"ab\x1b[2;2r");
        assert_eq!(p.grid().cursor(), (0, 2));
    }

    #[test]
    fn the_cursor_follows_its_line_when_the_hidden_main_screen_shrinks() {
        let mut p = VtParser::new(8, 5, 10);
        p.feed(b"one\r\ntwo\r\nthree\r\nfour\r\nfive");
        p.feed(b"\x1b[?1049h");
        p.grid_mut().resize(8, 3);
        p.feed(b"\x1b[?1049l");
        assert_eq!(screen_text(&p), vec!["three", "four", "five"]);
        assert_eq!(p.grid().cursor().0, 2, "the cursor is still on \"five\"");
    }

    #[test]
    fn blank_lines_below_the_cursor_leave_first_when_the_hidden_screen_shrinks() {
        let mut p = VtParser::new(8, 6, 10);
        p.feed(b"one\r\ntwo\x1b[?1049h");
        p.grid_mut().resize(8, 3);
        p.feed(b"\x1b[?1049l");
        assert_eq!(screen_text(&p), vec!["one", "two", ""]);
        assert_eq!(p.grid().scrollback_len(), 0);
    }

    #[test]
    fn insert_and_delete_lines_stay_inside_the_region() {
        let mut p = VtParser::new(6, 5, 0);
        p.feed(b"\x1b[1;1Ha\x1b[2;1Hb\x1b[3;1Hc\x1b[4;1Hd\x1b[5;1He\x1b[2;4r");
        p.feed(b"\x1b[2;1H\x1b[L");
        assert_eq!(screen_text(&p), vec!["a", "", "b", "c", "e"]);
        p.feed(b"\x1b[M");
        assert_eq!(screen_text(&p), vec!["a", "b", "c", "", "e"]);
        // With the cursor outside the region both do nothing.
        p.feed(b"\x1b[5;1H\x1b[L\x1b[M");
        assert_eq!(screen_text(&p), vec!["a", "b", "c", "", "e"]);
    }

    #[test]
    fn full_screen_scrolling_is_what_it_was() {
        let mut p = VtParser::new(4, 3, 10);
        p.feed(b"1\r\n2\r\n3\r\n4");
        assert_eq!(screen_text(&p), vec!["2", "3", "4"]);
        assert_eq!(p.grid().scrollback_len(), 1);
        p.feed(b"\x1b[1;1H\x1bM");
        assert_eq!(screen_text(&p), vec!["", "2", "3"]);
    }

    #[test]
    fn resizing_drops_the_margins() {
        let mut p = VtParser::new(6, 5, 10);
        p.feed(b"\x1b[2;4r");
        p.grid_mut().resize(6, 8);
        p.feed(b"\x1b[8;1H\n");
        assert_eq!(
            p.grid().scrollback_len(),
            1,
            "the whole screen scrolls again"
        );
    }

    #[test]
    fn the_alternate_screen_comes_and_goes_without_touching_the_main_one() {
        let mut p = VtParser::new(8, 3, 10);
        p.feed(b"main\x1b[2;3H");
        let cursor = p.grid().cursor();
        p.feed(b"\x1b[?1049h");
        assert!(p.grid().is_alt());
        assert_eq!(
            screen_text(&p),
            vec!["", "", ""],
            "the alternate screen starts blank"
        );
        p.feed(b"\x1b[1;1Hvim\x1b[3;1Hstatus");
        assert_eq!(screen_text(&p), vec!["vim", "", "status"]);
        p.feed(b"\x1b[?1049l");
        assert!(!p.grid().is_alt());
        assert_eq!(screen_text(&p), vec!["main", "", ""]);
        assert_eq!(p.grid().cursor(), cursor, "1049 restores the cursor");
    }

    #[test]
    fn modes_47_and_1047_switch_without_moving_the_cursor_back() {
        let mut p = VtParser::new(8, 3, 0);
        p.feed(b"main\x1b[?47h\x1b[3;5Hx\x1b[?47l");
        assert_eq!(screen_text(&p), vec!["main", "", ""]);
        assert_eq!(p.grid().cursor(), (2, 5), "47 does not restore the cursor");
        p.feed(b"\x1b[?1047h\x1b[?1047l");
        assert!(!p.grid().is_alt());
    }

    #[test]
    fn the_alternate_screen_adds_nothing_to_the_history() {
        let mut p = VtParser::new(6, 2, 10);
        p.feed(b"a\r\nb\r\nc");
        assert_eq!(p.grid().scrollback_len(), 1);
        p.feed(b"\x1b[?1049h1\r\n2\r\n3\r\n4\r\n5");
        assert_eq!(
            p.grid().scrollback_len(),
            1,
            "alternate output stays out of the history"
        );
        // It is never shown scrolled back either.
        let (shown, _) = p.grid().view(5);
        assert_eq!(shown.cell(0, 0).ch, '4');
        p.feed(b"\x1b[?1049l");
        assert_eq!(screen_text(&p), vec!["b", "c"]);
        assert_eq!(p.grid().scrollback_len(), 1);
    }

    #[test]
    fn entering_twice_does_not_lose_the_main_screen() {
        let mut p = VtParser::new(6, 2, 0);
        p.feed(b"keep\x1b[?1049h\x1b[?1049hjunk\x1b[?1049l");
        assert_eq!(screen_text(&p), vec!["keep", ""]);
        // Leaving while on the main screen changes nothing.
        p.feed(b"\x1b[?1049l");
        assert_eq!(screen_text(&p), vec!["keep", ""]);
    }

    #[test]
    fn resizing_on_the_alternate_screen_resizes_both() {
        let mut p = VtParser::new(6, 3, 10);
        p.feed(b"one\r\ntwo\r\nthree\x1b[?1049h");
        p.grid_mut().resize(8, 2);
        assert_eq!(p.grid().rows(), 2);
        assert_eq!(
            p.grid().scrollback_len(),
            1,
            "the hidden main screen sent a line to the history"
        );
        p.feed(b"\x1b[?1049l");
        assert_eq!(p.grid().cols(), 8);
        assert_eq!(screen_text(&p), vec!["two", "three"]);
    }

    #[test]
    fn a_full_reset_leaves_the_alternate_screen() {
        let mut p = VtParser::new(6, 2, 0);
        p.feed(b"x\x1b[?1049hy\x1bc");
        assert!(!p.grid().is_alt());
        assert_eq!(screen_text(&p), vec!["", ""]);
    }

    #[test]
    fn terminal_modes_follow_decset_and_reset_with_ris() {
        let mut p = VtParser::new(8, 2, 0);
        assert!(p.modes().cursor_visible);
        p.feed(b"\x1b[?25l\x1b[?2004h\x1b[?1h\x1b[?1000h");
        let m = p.modes();
        assert!(!m.cursor_visible && m.bracketed_paste && m.app_cursor_keys);
        assert!(p.mouse_modes().active());
        p.feed(b"\x1bc");
        assert_eq!(p.modes(), TermModes::default());
        assert!(!p.mouse_modes().active());
    }

    #[test]
    fn a_mode_sequence_with_several_modes_sets_each() {
        let mut p = VtParser::new(8, 2, 0);
        p.feed(b"\x1b[?1;2004;25l");
        assert!(!p.modes().cursor_visible);
        p.feed(b"\x1b[?1;2004h");
        assert!(p.modes().app_cursor_keys && p.modes().bracketed_paste);
    }

    #[test]
    fn osc_0_and_2_set_the_title_with_either_terminator() {
        let mut p = VtParser::new(20, 3, 0);
        assert_eq!(p.title(), None);
        p.feed(b"\x1b]0;first\x07");
        assert_eq!(p.title(), Some("first"));
        p.feed(b"\x1b]2;second\x1b\\");
        assert_eq!(p.title(), Some("second"));
        p.feed(b"\x1b]2;\x07");
        assert_eq!(p.title(), None, "an empty title clears it");
        assert_eq!(row(&p, 0), "", "a title is never drawn");
    }

    #[test]
    fn osc_7_reports_the_working_directory() {
        let mut p = VtParser::new(20, 3, 0);
        p.feed(b"\x1b]7;file://host/home/a%20b/src\x07");
        assert_eq!(p.cwd(), Some("/home/a b/src"));
        p.feed(b"\x1b]7;not-a-uri\x07");
        assert_eq!(p.cwd(), None);
    }

    #[test]
    fn other_osc_codes_leave_title_and_cwd_alone() {
        let mut p = VtParser::new(20, 3, 0);
        p.feed(b"\x1b]0;t\x07\x1b]52;c;aGk=\x07\x1b]11;?\x07");
        assert_eq!(p.title(), Some("t"));
        assert_eq!(p.cwd(), None);
    }
}
