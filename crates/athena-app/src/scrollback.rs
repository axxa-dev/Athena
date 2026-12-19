//! Bounded, local scrollback. A tmux pane already occupies the alternate screen:
//! never enter it a second time or inject keys into the remote shell to leave copy-mode.
use std::{borrow::Cow, collections::VecDeque, io::Write, num::NonZeroU16};

const LINES: usize = 2_000;
// While reading history, don't repaint the live shell or retain unlimited output. A burst
// bigger than this closes the viewer and goes straight back to the real terminal.
const BACKLOG: usize = 256 * 1024;
const ENTER: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1006h";
const LEAVE: &[u8] = b"\x1b[?1006l\x1b[?1000l\x1b[0m\x1b[?1049l";

// tmux resets these three mouse modes together before negotiating button motion.
// Match across reads, not by inspecting the user's prompt, status line or host name.
const MOUSE_RESET: &[u8] = b"\x1b[?1000l\x1b[?1002l\x1b[?1003l";

#[derive(Default)]
struct Pane {
    matched: usize,
    rows: VecDeque<String>,
    offset: usize,
    partial: Vec<u8>,
}

impl Pane {
    fn observe(&mut self, data: &[u8]) {
        for &byte in data {
            if self.matched == MOUSE_RESET.len() {
                break;
            }
            if byte == MOUSE_RESET[self.matched] {
                self.matched += 1;
            } else {
                self.matched = usize::from(byte == MOUSE_RESET[0]);
            }
        }
    }
}

impl vt100::Callbacks for Pane {
    fn on_scroll(&mut self, row: vt100::capture::RowContents<'_>, alternate: bool) {
        if !alternate || self.matched != MOUSE_RESET.len() {
            return;
        }
        let mut line = String::new();
        let _ = row.write_formatted_basic(&mut line, &mut Default::default());
        if self.rows.len() == LINES {
            self.rows.pop_front();
        }
        self.rows.push_back(line);
    }
}

pub struct History {
    parser: vt100::Parser<Pane>,
    deferred: Vec<u8>,
    sequence: Vec<u8>,
    resized: Option<std::time::Instant>,
}

fn bounds((rows, columns): (u16, u16)) -> (NonZeroU16, NonZeroU16) {
    // Bound the shadow screen even when an emulator reports a bogus window size.
    (
        NonZeroU16::new(rows.clamp(1, 512)).unwrap(),
        NonZeroU16::new(columns.clamp(1, 1024)).unwrap(),
    )
}

impl History {
    pub fn new(size: (u16, u16)) -> Self {
        let (rows, cols) = bounds(size);
        Self {
            parser: vt100::Parser::new_with_callbacks(rows, cols, LINES, Pane::default()),
            deferred: Vec::new(),
            sequence: Vec::new(),
            resized: None,
        }
    }

    fn browsing(&self) -> bool {
        self.parser.screen().scrollback() > 0 || self.parser.callbacks().offset > 0
    }

    fn process(parser: &mut vt100::Parser<Pane>, bytes: &[u8]) {
        let alternate = parser.screen().alternate_screen();
        parser.callbacks_mut().observe(bytes);
        parser.process(bytes);
        if alternate && !parser.screen().alternate_screen() {
            *parser.callbacks_mut() = Pane::default();
        }
    }

    pub fn output(&mut self, data: &[u8], out: &mut impl Write) -> std::io::Result<()> {
        if self.browsing() {
            if data.len() <= BACKLOG - self.deferred.len() {
                self.deferred.extend_from_slice(data);
                return Ok(());
            }
            self.resume(out)?;
        }
        Self::process(&mut self.parser, data);
        out.write_all(data)?;
        out.flush()
    }

    pub fn resize(&mut self, size: (u16, u16), out: &mut impl Write) -> std::io::Result<()> {
        // Restore the original cursor before the shell redraws its edit line at a new width.
        self.resume(out)?;
        let (rows, cols) = bounds(size);
        self.parser.set_size(rows, cols);
        self.resized = Some(std::time::Instant::now());
        Ok(())
    }

    pub fn resume(&mut self, out: &mut impl Write) -> std::io::Result<()> {
        if !self.browsing() {
            return Ok(());
        }
        if self.parser.callbacks().offset > 0 {
            self.parser.callbacks_mut().offset = 0;
            out.write_all(self.parser.screen().contents_formatted().as_bytes())?;
        } else {
            self.parser.screen_mut().set_scrollback(0);
            self.sequence.clear();
            out.write_all(LEAVE)?;
            if !self.parser.screen().hide_cursor() {
                out.write_all(b"\x1b[?25h")?;
            }
        }
        Self::process(&mut self.parser, &self.deferred);
        out.write_all(&self.deferred)?;
        self.deferred.clear();
        out.flush()
    }

    /// Plain wheel reports browse rows observed on this stream. Native tmux copy-mode
    /// is still available via its prefix, and other apps keep their mouse events.
    pub fn pane_input<'a>(
        &mut self,
        input: &'a [u8],
        out: &mut impl Write,
    ) -> std::io::Result<Cow<'a, [u8]>> {
        let pending = std::mem::take(&mut self.parser.callbacks_mut().partial);
        let bytes = if pending.is_empty() {
            Cow::Borrowed(input)
        } else {
            let mut joined = pending;
            joined.extend_from_slice(input);
            Cow::Owned(joined)
        };
        let screen = self.parser.screen();
        let pane = self.parser.callbacks();
        if pane.matched != MOUSE_RESET.len()
            || !screen.alternate_screen()
            || screen.mouse_protocol_mode() != vt100::MouseProtocolMode::ButtonMotion
            || screen.mouse_protocol_encoding() != vt100::MouseProtocolEncoding::Sgr
        {
            return Ok(bytes);
        }
        let mut offset = pane.offset;
        let mut rest = bytes.as_ref();
        while let Some((button, tail)) = wheel(rest) {
            offset = match button {
                b"64" => (offset + 3).min(pane.rows.len()),
                b"65" => offset.saturating_sub(3),
                _ => break,
            };
            rest = tail;
        }
        if rest.starts_with(b"\x1b[<")
            && rest.len() < 24
            && rest[3..].iter().all(|b| b.is_ascii_digit() || *b == b';')
        {
            self.parser.callbacks_mut().partial.extend_from_slice(rest);
            rest = &[];
        }
        if !rest.is_empty() || offset == 0 {
            if self.parser.callbacks().offset != 0 {
                self.resume(out)?;
            }
            if rest.len() == bytes.len() {
                return Ok(bytes);
            }
            return Ok(Cow::Owned(rest.to_vec()));
        }
        let (screen, pane) = self.parser.screen_and_callbacks_mut();
        if pane.offset != offset {
            pane.offset = offset;
            let (rows, cols) = screen.size();
            let mut view = String::from("\x1b[?25l\x1b[0m\x1b[2J\x1b[H");
            let history = pane
                .rows
                .iter()
                .skip(pane.rows.len() - offset)
                .map(|s| vt100::capture::basic_formatted_to_plain(s).collect::<String>());
            for (row, line) in history
                .chain(screen.rows(0, cols.get()))
                .take(usize::from(rows.get()))
                .enumerate()
            {
                use std::fmt::Write as _;
                let _ = write!(view, "\x1b[{};1H", row + 1);
                view.extend(line.chars().filter(|ch| !ch.is_control()));
            }
            out.write_all(view.as_bytes())?;
            out.flush()?;
        }
        Ok(Cow::Borrowed(&[]))
    }

    /// Some emulators send wheel reports as well as a size change for one zoom gesture.
    /// tmux interprets WheelUp as entering copy-mode, which then consumes further typing.
    /// Only drop complete reports at the front of the read, never the text following them.
    pub fn after_zoom<'a>(&self, bytes: &'a [u8]) -> &'a [u8] {
        let screen = self.parser.screen();
        if !screen.alternate_screen()
            || screen.mouse_protocol_mode() == vt100::MouseProtocolMode::None
            || !self
                .resized
                .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(120))
        {
            return bytes;
        }
        skip_wheel(bytes)
    }

    /// True if this input was consumed locally. Outside history we don't parse or re-encode
    /// typing, paste or mouse reports. Page Up belongs to the remote app in alternate screen.
    pub fn input(&mut self, bytes: &[u8], out: &mut impl Write) -> std::io::Result<bool> {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let page = usize::from(rows.get() - 1);
        let available = screen.scrollback_len();
        let mut offset = screen.scrollback();
        if offset == 0 {
            if !matches!(bytes, b"\x1b[5~" | b"\x1b[5;2~")
                || available == 0
                || page == 0
                || screen.alternate_screen()
                || screen.mouse_protocol_mode() != vt100::MouseProtocolMode::None
            {
                return Ok(false);
            }
            offset = page.min(available);
            out.write_all(ENTER)?;
        } else {
            for (index, &byte) in bytes.iter().enumerate() {
                self.sequence.push(byte);
                let seq = self.sequence.as_slice();
                // SGR mouse and cursor key sequences may straddle reads. Bound malformed sequences.
                if seq.len() < 40
                    && seq[0] == 0x1b
                    && (seq.len() < 3 || !(0x40..=0x7e).contains(&byte))
                {
                    continue;
                }
                match seq {
                    b"q" | b"\x03" | b"\r" | b"G" | b"\x1b[F" | b"\x1b[4~" => offset = 0,
                    b"g" | b"\x1b[H" | b"\x1b[1~" => offset = available,
                    b"b" | b"\x1b[5~" | b"\x1b[5;2~" => offset = (offset + page).min(available),
                    b" " | b"\x1b[6~" | b"\x1b[6;2~" => offset = offset.saturating_sub(page),
                    b"k" | b"\x1b[A" | b"\x1bOA" => offset = (offset + 1).min(available),
                    b"j" | b"\x1b[B" | b"\x1bOB" => offset = offset.saturating_sub(1),
                    s if s.starts_with(b"\x1b[<64;") && byte == b'M' => {
                        offset = (offset + 3).min(available)
                    }
                    s if s.starts_with(b"\x1b[<65;") && byte == b'M' => {
                        offset = offset.saturating_sub(3)
                    }
                    _ if seq.len() == 1 && byte >= b'!' && byte != 0x7f && index == 0 => {
                        self.resume(out)?;
                        return Ok(false);
                    }
                    _ => {}
                }
                self.sequence.clear();
                if offset == 0 {
                    self.resume(out)?;
                    return Ok(true);
                }
            }
        }
        self.parser.screen_mut().set_scrollback(offset);
        let mut view = String::from("\x1b[0m\x1b[2J\x1b[H");
        for row in self.parser.screen().rows(0, cols.get()).take(page) {
            view.extend(row.chars().filter(|ch| !ch.is_control()));
            view.push_str("\r\n");
        }
        let hint = format!("History  {offset}/{available}   PgUp/PgDn   q: return");
        view.push_str("\x1b[7m");
        view.push_str(&hint[..hint.len().min(usize::from(cols.get()))]);
        view.push_str("\x1b[0m");
        out.write_all(view.as_bytes())?;
        out.flush()?;
        Ok(true)
    }
}

fn wheel(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let report = bytes.strip_prefix(b"\x1b[<")?;
    let end = report.iter().take(24).position(|b| *b == b'M')?;
    let mut fields = report[..end].split(|b| *b == b';');
    let button = fields.next()?;
    if !matches!(button, b"64" | b"65" | b"80" | b"81")
        || !(0..2).all(|_| {
            fields
                .next()
                .is_some_and(|v| !v.is_empty() && v.iter().all(u8::is_ascii_digit))
        })
        || fields.next().is_some()
    {
        return None;
    }
    Some((button, &report[end + 1..]))
}

fn skip_wheel(mut bytes: &[u8]) -> &[u8] {
    while let Some((_, rest)) = wheel(bytes) {
        bytes = rest;
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tmux_wheel_keeps_copy_mode_remote_only_and_resumes_on_first_key() {
        let mut h = History::new((4, 36));
        let mut out = Vec::new();
        for data in [
            b"\x1b[?1049h\x1b[?1000l\x1b[?10".as_slice(),
            b"02l\x1b[?1003l\x1b[?1006h\x1b[?1002h",
            b"one\r\ntwo\r\nthree\r\nfour\r\nprompt> ",
        ] {
            h.output(data, &mut out).unwrap();
        }
        let cursor = h.parser.screen().cursor_position();
        out.clear();
        assert!(h.pane_input(b"\x1b[<64;1;", &mut out).unwrap().is_empty());
        assert!(h.pane_input(b"2M", &mut out).unwrap().is_empty());
        assert!(String::from_utf8_lossy(&out).contains("one"));
        out.clear();
        h.output(b"new ", &mut out).unwrap();
        assert!(out.is_empty());
        assert_eq!(h.pane_input(b"git", &mut out).unwrap().as_ref(), b"git");
        assert!(!h.browsing());
        assert!(out.ends_with(b"new "));
        assert_eq!(
            h.parser.screen().cursor_position(),
            (cursor.0, cursor.1 + 4)
        );
        let batch = b"\x1b[<64;1;2M\x1b[<65;1;2Mtext";
        assert_eq!(h.pane_input(batch, &mut out).unwrap().as_ref(), b"text");
    }

    #[test]
    fn zoom_does_not_scroll_tmux_or_swallow_following_input() {
        let mut history = History::new((30, 80));
        let mut out = Vec::new();
        history
            .output(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h", &mut out)
            .unwrap();
        let batch = b"\x1b[<64;5;4M\x1b[<65;10;20Mtext";
        assert_eq!(history.after_zoom(batch), batch);
        history.resize((20, 66), &mut out).unwrap();
        assert_eq!(history.after_zoom(batch), b"text");
        for bytes in [
            b"\x1b[<0;1;2M".as_slice(),
            b"\x1b[<64;1;",
            b"\x1b[200~paste",
            b"hello",
        ] {
            assert_eq!(history.after_zoom(bytes), bytes);
        }
        history.resized = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        assert_eq!(history.after_zoom(batch), batch);
    }

    #[test]
    fn typing_or_resizing_restores_live_input_and_deferred_output() {
        let mut history = History::new((3, 32));
        let mut out = Vec::new();
        history.output(b"a\r\nb\r\nc\r\nd\r\ne", &mut out).unwrap();
        for resize in [false, true] {
            assert!(history.input(b"\x1b[5~", &mut out).unwrap());
            out.clear();
            history.output(b"prompt", &mut out).unwrap();
            if resize {
                history.resize((2, 20), &mut out).unwrap();
            }
            assert!(!history.input(b"echo", &mut out).unwrap());
            assert!(out.starts_with(LEAVE) && out.ends_with(b"prompt"));
            assert!(!history.browsing());
        }
    }

    #[test]
    fn history_preserves_wide_and_split_characters_and_restores_live_output_once() {
        let mut h = History::new((4, 36));
        let mut out = Vec::new();
        let lines = "中文 日本語 한글 🌍 e\u{301}\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\n";
        for byte in lines.as_bytes() {
            h.output(&[*byte], &mut out).unwrap();
        }
        assert_eq!(out, lines.as_bytes());
        out.clear();
        assert!(h.input(b"\x1b[5~", &mut out).unwrap());
        assert!(String::from_utf8_lossy(&out).contains("中文 日本語 한글 🌍 e\u{301}"));
        out.clear();
        h.output(b"still running", &mut out).unwrap();
        assert!(out.is_empty());
        assert!(h.input(b"q", &mut out).unwrap());
        assert!(out.starts_with(LEAVE));
        assert!(out.ends_with(b"still running"));
        assert!(!h.input("界".as_bytes(), &mut out).unwrap());
    }

    #[test]
    fn full_screen_programs_keep_their_keys_and_mouse() {
        let mut h = History::new((3, 32));
        let mut out = Vec::new();
        h.output(b"1\r\n2\r\n3\r\n4\r\n\x1b[?1049h", &mut out)
            .unwrap();
        assert!(!h.input(b"\x1b[5~", &mut out).unwrap());
        h.output(b"\x1b[?1049l\x1b[?1000h", &mut out).unwrap();
        assert!(!h.input(b"\x1b[5~", &mut out).unwrap());
        h.output(b"\x1b[?1000l", &mut out).unwrap();
        assert!(h.input(b"\x1b[5~", &mut out).unwrap());
        assert!(h.input(b"\x1b[<65;2;", &mut out).unwrap());
        assert!(h.browsing());
        assert!(h.input(b"3M", &mut out).unwrap());
        assert!(!h.browsing());
    }
}
