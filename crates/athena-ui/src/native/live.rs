use super::*;
use athena_api::shell::{
    Keys,
    managed::{Phase, Session},
};
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::mpsc;

#[cfg(target_os = "linux")]
mod lent;
#[cfg(all(test, target_os = "linux"))]
pub(super) use lent::JUST;
#[cfg(target_os = "linux")]
pub(super) use lent::{Way, fits};
#[cfg(not(target_os = "android"))]
mod mark;

/// How the line stands that the person writes for the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// Nothing is in it.
    Empty,
    /// It was sent off. What the shell reads next is a new one, or the rest of that.
    Sent,
    /// Something may be in it.
    Begun,
}
/// What the shell says beside its text.
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "only lent terminals are asked for all of it")
)]
struct Replies {
    // Some prompts wait for the terminal's cursor position before their first paint.
    // A weak sender must not keep the transport alive after the view is dropped.
    input: mpsc::WeakSender<Keys>,
    /// What it calls its window, until that is asked for.
    title: Option<String>,
    line: Line,
    /// Whether it reads a line, by its own word (OSC 133). Not every shell says so.
    reads: Option<bool>,
    /// How often something came.
    heard: u64,
}
impl vtcore::Callbacks for Replies {
    fn set_window_title(&mut self, _: &mut vtcore::Screen, title: &[u8]) {
        let title = String::from_utf8_lossy(title);
        let seen = title.chars().filter(|c| !c.is_control());
        self.title = Some(seen.take(200).collect());
    }
    fn unhandled_osc(&mut self, _: &mut vtcore::Screen, params: &[&[u8]]) {
        match params {
            // A prompt. After something ran it is that of a new line, and otherwise of the one that was there.
            [b"133", b"A", ..] => {
                if self.reads.replace(true) == Some(false) && self.line == Line::Sent {
                    self.line = Line::Empty;
                }
            }
            // What was sent runs from here on.
            [b"133", b"C", ..] => self.reads = Some(false),
            _ => {}
        }
    }
    fn unhandled_csi(
        &mut self,
        screen: &mut vtcore::Screen,
        first: Option<u8>,
        second: Option<u8>,
        params: &[&[u16]],
        command: char,
    ) {
        if second.is_some() {
            return;
        }
        let reply = match (first, command, params) {
            (None, 'n', [[5]]) => b"\x1b[0n".to_vec(),
            (None | Some(b'?'), 'n', [[6]]) => {
                let (row, col) = screen.cursor_position();
                let prefix = if first.is_some() { "?" } else { "" };
                format!(
                    "\x1b[{prefix}{};{}R",
                    row + 1,
                    (col + 1).min(screen.size().1)
                )
                .into_bytes()
            }
            (None, 'c', [] | [[0]]) => b"\x1b[?1;2c".to_vec(),
            _ => return,
        };
        if let Some(input) = self.input.upgrade() {
            let _ = input.try_send(Keys::Typed(reply));
        }
    }
}
struct Grid {
    font: xen::Typeface,
    px: f32,
    w: f32,
    h: f32,
}
impl Grid {
    fn new(app: &App, zoom: f32) -> Self {
        let font = app
            .assets
            .mono(app.font)
            .unwrap_or_else(|| app.assets.icons.clone())
            .ligatures(app.ligatures);
        let px = 15. * app.sizes.terminal(zoom);
        Self {
            w: font.width("M", px).max(1.),
            h: px * 1.4,
            font,
            px,
        }
    }
    fn size(&self, area: Rect) -> (u16, u16) {
        ((area.h / self.h) as u16, (area.w / self.w) as u16)
    }
}
struct Display {
    vt: vtcore::Parser<Replies>,
    ready: bool,
    end: Option<Result<Option<i32>, Sentence>>,
    completed: Option<i32>,
    #[cfg(not(target_os = "android"))]
    marked: Option<mark::Marked>,
    #[cfg(not(target_os = "android"))]
    held: Option<mark::Held>,
}
/// Where the screen was painted last, and its cells.
#[derive(Clone, Copy)]
#[cfg_attr(
    target_os = "android",
    allow(dead_code, reason = "only a mouse asks for all of it")
)]
struct Place {
    area: Rect,
    w: f32,
    h: f32,
    /// The rows that went up for what is composed below them.
    shift: u16,
}
pub(super) struct Live {
    screen: Arc<Mutex<Display>>,
    /// Something came, or happened, since that was asked last.
    stirred: Arc<AtomicBool>,
    /// The shell that runs, if it is this computer's own.
    own: Arc<OnceLock<Arc<dyn crate::desktop::Shell>>>,
    input: mpsc::Sender<Keys>,
    // The session has no editor or screen. Commands, stdin and output can be
    // driven independently; VT is just the current consumer of output bytes.
    shell: Option<Arc<Mutex<Session>>>,
    plain_input: bool,
    pub(super) show_recent: bool,
    mobile: bool,
    panel: bool,
    picker: Option<String>,
    attachment: Option<String>,
    pub(super) recent: std::collections::VecDeque<String>,
    /// What is asked of whoever shows the window, until the host takes it.
    pub(super) asks: Option<xen::WindowCommand>,
    /// When something was typed for the shell last.
    #[cfg_attr(
        not(target_os = "linux"),
        allow(dead_code, reason = "only lent terminals are asked")
    )]
    typed: Option<std::time::Instant>,
    started: std::time::Instant,
    pad_anchor: std::cell::Cell<Rect>,
    pad_opened: Option<std::time::Instant>,
    editor_targets: [u64; 2],
    composer: std::cell::RefCell<xen_terminal::TerminalInput>,
    place: std::cell::Cell<Place>,
    partial_rows: f32,
}
/// What is done with the pointer on the screen itself comes here, as its scrolling does.
#[cfg(not(target_os = "android"))]
const SCREEN: u64 = 0;
fn dimensions((rows, cols): (u16, u16)) -> (u16, u16) {
    (rows.clamp(2, 180), cols.clamp(2, 400))
}
impl Live {
    pub(super) fn new(
        redraw: Option<Redraw>,
        size: (u16, u16),
    ) -> (Self, crate::desktop::TerminalIo) {
        Self::open(redraw, size, None)
    }
    pub(super) fn mobile(
        redraw: Option<Redraw>,
        size: (u16, u16),
    ) -> (Self, crate::desktop::TerminalIo) {
        Self::open(redraw, size, Some(Session::default()))
    }
    pub(super) fn open(
        redraw: Option<Redraw>,
        size: (u16, u16),
        session: Option<Session>,
    ) -> (Self, crate::desktop::TerminalIo) {
        let mobile = session.is_some();
        let start = session.as_ref().map(Session::start);
        let shell = session.map(|session| Arc::new(Mutex::new(session)));
        let (input, keys) = mpsc::channel(128);
        let (r, c) = dimensions(size);
        let screen = Arc::new(Mutex::new(Display {
            vt: vtcore::Parser::new_with_callbacks(
                r,
                c,
                1000,
                Replies {
                    input: input.downgrade(),
                    title: None,
                    line: Line::Empty,
                    reads: None,
                    heard: 0,
                },
            ),
            completed: None,
            ready: false,
            end: None,
            #[cfg(not(target_os = "android"))]
            marked: None,
            #[cfg(not(target_os = "android"))]
            held: None,
        }));
        let mut composer = xen_terminal::TerminalInput::default();
        if mobile {
            composer.toggle();
        }
        let live = Self {
            editor_targets: [editor_target(), editor_target()],
            shell: shell.clone(),
            plain_input: false,
            show_recent: false,
            screen: screen.clone(),
            stirred: Default::default(),
            own: Default::default(),
            input,
            mobile,
            pad_anchor: Default::default(),
            pad_opened: None,
            panel: false,
            picker: None,
            attachment: None,
            recent: Default::default(),
            asks: None,
            typed: None,
            composer: std::cell::RefCell::new(composer),
            place: std::cell::Cell::new(Place {
                area: Default::default(),
                w: 9.,
                h: 21.,
                shift: 0,
            }),
            partial_rows: 0.,
            started: std::time::Instant::now(),
        };
        let out = screen.clone();
        let closing = shell.clone();
        let ended = screen;
        let wake = {
            let stirred = live.stirred.clone();
            move || {
                stirred.store(true, Ordering::Release);
                if let Some(redraw) = &redraw {
                    redraw.request();
                }
            }
        };
        let finished = wake.clone();
        let (own, begins) = (live.own.clone(), wake.clone());
        let io = crate::desktop::TerminalIo {
            session: start,
            folder: None,
            size: (r, c),
            keys,
            output: Box::new(move |bytes| {
                let mut d = out.lock().unwrap_or_else(|e| e.into_inner());
                let Display {
                    vt,
                    completed,
                    ready,
                    ..
                } = &mut *d;
                vt.callbacks_mut().heard += 1;
                if let Some(shell) = &shell {
                    let mut session = shell.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(status) = session.receive(bytes, |output| vt.process(output)) {
                        *completed = Some(status);
                    }
                    *ready = session.phase() != Phase::Starting;
                } else {
                    vt.process(bytes);
                    if !*ready {
                        *ready = !vt.screen().contents().trim().is_empty();
                    }
                }
                #[cfg(not(target_os = "android"))]
                d.keep_mark();
                drop(d);
                wake();
            }),
            begun: Box::new(move |shell| {
                if own.set(shell).is_ok() {
                    begins();
                }
            }),
            finish: Box::new(move |result| {
                let mut d = ended.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(shell) = &closing {
                    let session = shell.lock().unwrap_or_else(|e| e.into_inner());
                    d.vt.process(session.tail());
                }
                d.end = Some(result);
                drop(d);
                finished();
            }),
        };
        (live, io)
    }
    fn display(&self) -> std::sync::MutexGuard<'_, Display> {
        self.screen.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn enqueue(input: &mpsc::Sender<Keys>, bytes: Vec<u8>) -> Result<(), Sentence> {
        input.try_send(Keys::Typed(bytes)).map_err(|e| match e {
            mpsc::error::TrySendError::Closed(_) => t!("Session closed"),
            mpsc::error::TrySendError::Full(_) => t!("Terminal input busy"),
        })
    }
    /// Hands on what the person wrote, and notes how their line stands then.
    fn write(
        input: &mpsc::Sender<Keys>,
        screen: &Mutex<Display>,
        bytes: Vec<u8>,
    ) -> Result<(), Sentence> {
        let line = match bytes[..] {
            // Enter, and Ctrl+C, which gives the line up.
            [.., b'\r' | 3] => Some(Line::Sent),
            // Ctrl+L, which paints the screen anew.
            [12] => None,
            _ => Some(Line::Begun),
        };
        Self::enqueue(input, bytes)?;
        if let Some(line) = line {
            let mut d = screen.lock().unwrap_or_else(|e| e.into_inner());
            d.vt.callbacks_mut().line = line;
        }
        Ok(())
    }
    fn send(&mut self, bytes: Vec<u8>) -> Result<(), Sentence> {
        Self::write(&self.input, &self.screen, bytes)?;
        self.typed = Some(std::time::Instant::now());
        self.unmark();
        self.display().vt.screen_mut().set_scrollback(0);
        Ok(())
    }
    pub fn picking(&self) -> bool {
        self.picker.is_some()
    }
    pub fn pick(&mut self, backend: &dyn Backend, voice: bool) -> Result<(), Sentence> {
        if self.picking() || !self.active(TermKey::Compose) {
            return Ok(());
        }
        if !voice && self.attachment.take().is_some() {
            return Ok(());
        }
        self.picker = Some(
            backend
                .terminal_picker(voice)
                .ok_or(t!("Picker unavailable"))?,
        );
        Ok(())
    }
    pub fn picked(&mut self, result: &str) -> Result<(), Sentence> {
        let Some((id, value)) = result.split_once(':') else {
            return Ok(());
        };
        if self.picker.as_deref() != Some(id) {
            return Ok(());
        }
        self.picker = None;
        if !self.active(TermKey::Compose) {
            return Ok(());
        }
        if let Some(error) = value.strip_prefix('!') {
            return Err(Sentence::quoted(error));
        }
        if let Some(words) = value.strip_prefix('=') {
            self.composer.get_mut().editor().insert(words);
        }
        if let Some(data) = value.strip_prefix('+') {
            self.attachment = Some(data.to_owned());
        }
        if !self.active(TermKey::Keyboard) {
            self.press(TermKey::Keyboard)?;
        }
        Ok(())
    }
    fn run_program(&mut self) -> Result<(), Sentence> {
        if self.picking() {
            return Err(t!("Finish picking first"));
        }
        let text = self.composer.get_mut().text();
        if text.trim().is_empty() {
            return Ok(());
        }
        {
            let shell = self.shell.as_ref().expect("mobile session");
            let mut session = shell.lock().unwrap_or_else(|e| e.into_inner());
            session.execute_with_stdin(text, self.attachment.as_deref(), |frame| {
                Self::enqueue(&self.input, frame)
            })?;
        }
        if self.recent.back().is_none_or(|last| last != text) {
            if self.recent.len() == 60 {
                self.recent.pop_front();
            }
            self.recent.push_back(text.to_owned());
        }
        self.display().vt.screen_mut().set_scrollback(0);
        self.attachment = None;
        self.panel = false;
        self.show_recent = false;
        let composer = self.composer.get_mut();
        composer.editor().set("");
        Ok(())
    }
    fn finish_program(&mut self) -> Option<Sentence> {
        if !self.mobile {
            return None;
        }
        let status = self.display().completed.take()?;
        // A late completion must not erase the next line the user is editing.
        if !self.active(TermKey::Compose) {
            let composer = self.composer.get_mut();
            composer.editor().set("");
            composer.toggle();
        }
        (status != 0).then(|| t!("Exited · {code}", code = status))
    }
    pub fn running(&self) -> bool {
        self.shell
            .as_ref()
            .is_some_and(|s| s.lock().unwrap_or_else(|e| e.into_inner()).phase() == Phase::Running)
    }
    pub fn plain_input(&mut self) -> Result<(), Sentence> {
        if !self.active(TermKey::Keyboard) {
            self.press(TermKey::Keyboard)?;
        }
        self.plain_input = self.attachment.is_none();
        Ok(())
    }
    pub fn hide_keyboard(&mut self) {
        self.composer.get_mut().hide_keyboard();
    }
    pub fn active(&self, key: TermKey) -> bool {
        self.composer.borrow().active(key)
    }
    pub fn input_visible(&self) -> bool {
        self.active(TermKey::Keyboard) || self.panel
    }
    pub fn focused_editor(&mut self, desktop: bool) -> Option<(u64, &mut Editor)> {
        let [draft, direct] = self.editor_targets;
        let editor = self.editor(desktop)?;
        let id = match editor.kind {
            InputKind::Draft => draft,
            InputKind::Direct => direct,
            _ => return None,
        };
        Some((id, editor))
    }
    pub fn editor(&mut self, desktop: bool) -> Option<&mut Editor> {
        if !(if desktop {
            self.active(TermKey::Compose)
        } else {
            self.active(TermKey::Keyboard)
        }) || self.display().end.is_some()
        {
            return None;
        }
        Some(self.composer.get_mut().editor())
    }
    pub fn press(&mut self, key: TermKey) -> Result<(), Sentence> {
        let modes = {
            let mut d = self.display();
            if d.end.is_some() {
                return Err(t!("Session closed"));
            }
            let s = d.vt.screen_mut();
            if !self.mobile {
                s.set_scrollback(0);
            }
            xen_terminal::Modes {
                bracketed: s.bracketed_paste(),
                application_cursor: s.application_cursor(),
            }
        };
        self.unmark();
        self.typed = Some(std::time::Instant::now());
        if key == TermKey::Pad {
            self.pad_opened = (!self.active(TermKey::Pad)).then(std::time::Instant::now);
        }
        if self.mobile {
            match key {
                TermKey::Compose if !self.running() => return Ok(()),
                TermKey::Keyboard => {
                    self.panel = false;
                    self.plain_input = false;
                    self.show_recent = false;
                }
                TermKey::Tab | TermKey::Newline if self.active(TermKey::Compose) => {
                    self.panel = !self.active(TermKey::Keyboard)
                }
                TermKey::Enter if self.active(TermKey::Compose) => return self.run_program(),
                TermKey::Escape if self.active(TermKey::Compose) => {
                    self.hide_keyboard();
                    return Ok(());
                }
                _ => {}
            }
        }
        // The engine hands on a text; what did not take the line said it as a sentence.
        let mut refused = None;
        let pressed = self.composer.get_mut().press(key, modes, |bytes| {
            Self::write(&self.input, &self.screen, bytes).map_err(|why| {
                let said = why.to_string();
                refused = Some(why);
                said
            })
        });
        pressed.map_err(|why| refused.unwrap_or_else(|| Sentence::quoted(why)))
    }
    pub fn edited(&mut self, edit: Input) -> Result<(), Sentence> {
        if self.mobile && !self.active(TermKey::Keyboard) {
            return Ok(());
        }
        if edit == Input::Dismiss {
            self.hide_keyboard();
            return Ok(());
        }
        if !self.active(TermKey::Compose) {
            if edit == Input::Type {
                let application_cursor = self.display().vt.screen().application_cursor();
                let raw = self.composer.get_mut().take_direct(application_cursor);
                if !raw.is_empty() {
                    self.send(raw)?;
                }
            }
            return Ok(());
        }
        match edit {
            Input::Submit => self.press(TermKey::Enter),
            Input::Previous => self.press(TermKey::Up),
            Input::Next => self.press(TermKey::Down),
            Input::Complete => self.press(TermKey::Tab),
            Input::Cancel => self.press(TermKey::Escape),
            Input::Type => {
                if !self.mobile {
                    self.display().vt.screen_mut().set_scrollback(0);
                }
                Ok(())
            }
            Input::Blur | Input::Dismiss => Ok(()),
        }
    }
    /// Nothing is marked any more.
    fn unmark(&self) {
        #[cfg(not(target_os = "android"))]
        {
            self.display().marked = None;
        }
    }
    pub fn scroll(&mut self, by: Scroll) -> bool {
        let mut d = self.display();
        let screen = d.vt.screen_mut();
        let old = screen.scrollback();
        let rows = screen.size().0;
        let delta = match by {
            Scroll::Home => -1e6,
            Scroll::End => 1e6,
            Scroll::Lines(y) => y,
            Scroll::Pixels(y) => y / self.place.get().h + self.partial_rows,
            Scroll::Pages(y) => y * f32::from(rows),
        };
        let whole = delta.trunc();
        // Full-screen clients that enable mouse reporting own their scroll.
        // Never translate a drag into shell keys or history navigation.
        if screen.alternate_screen()
            && !matches!(
                screen.mouse_protocol_mode(),
                vtcore::MouseProtocolMode::None | vtcore::MouseProtocolMode::Press
            )
            && !matches!(by, Scroll::Home | Scroll::End)
        {
            let column = screen.size().1 / 2 + 1;
            let row = rows / 2 + 1;
            let button = if delta < 0. { 64u8 } else { 65 };
            let encoding = screen.mouse_protocol_encoding();
            drop(d);
            self.partial_rows = delta - whole;
            if whole == 0. {
                return self.partial_rows != 0.;
            }
            let event = match encoding {
                vtcore::MouseProtocolEncoding::Sgr => {
                    format!("\x1b[<{button};{column};{row}M").into_bytes()
                }
                _ => vec![
                    27,
                    b'[',
                    b'M',
                    button + 32,
                    column.min(95) as u8 + 32,
                    row.min(95) as u8 + 32,
                ],
            };
            return Self::enqueue(
                &self.input,
                event.repeat((whole.abs() as usize).min(usize::from(rows))),
            )
            .is_ok();
        }
        let at_edge =
            (delta > 0. && old == 0) || (delta < 0. && old >= screen.active_history_len());
        screen.set_scrollback((old as f32 - whole).max(0.) as usize);
        let changed = screen.scrollback() != old;
        drop(d);
        self.partial_rows = if !at_edge && matches!(by, Scroll::Pixels(_)) {
            delta - whole
        } else {
            0.
        };
        changed || self.partial_rows != 0.
    }
    fn resize(&self, d: &mut Display, size: (u16, u16)) {
        let (rows, columns) = dimensions(size);
        if d.vt.screen().size() != (rows, columns)
            && self.input.try_send(Keys::Resized { rows, columns }).is_ok()
        {
            d.vt.screen_mut().set_size(rows, columns);
            #[cfg(not(target_os = "android"))]
            d.keep_mark();
        }
    }
    /// A stroke for the shell, or for the line that is composed over it. Returns whether it was taken: what is left is
    /// the editor's.
    #[cfg(not(target_os = "android"))]
    pub fn stroke(
        &mut self,
        event: &xen::Keystroke<'_>,
        backend: &dyn Backend,
    ) -> Result<bool, Sentence> {
        if event.modifiers.control()
            && event.modifiers.shift()
            && matches!(event.key, xen::KeyValue::Character(c) if c.eq_ignore_ascii_case("e"))
        {
            if !event.repeat {
                self.press(TermKey::Compose)?;
            }
            return Ok(true);
        }
        if self.active(TermKey::Compose) && self.display().end.is_none() {
            return Ok(false);
        }
        self.key(event, backend)
    }
    #[cfg(not(target_os = "android"))]
    fn key(&mut self, event: &xen::Keystroke<'_>, backend: &dyn Backend) -> Result<bool, Sentence> {
        use xen::{KeyValue::*, NamedKey::*};
        let mods = event.modifiers;
        let ctrl = mods.control();
        let shift = mods.shift();
        let key = event.key;
        let mut bytes = match key {
            Named(PageUp | PageDown) if shift => {
                self.scroll(Scroll::Pages(if key == Named(PageUp) { -1. } else { 1. }));
                return Ok(true);
            }
            Named(ArrowUp | ArrowDown) if ctrl && shift => {
                self.display().mark_row(key == Named(ArrowUp));
                return Ok(true);
            }
            Character(c) if ctrl && shift && c.eq_ignore_ascii_case("c") => {
                let text = {
                    let d = self.display();
                    let marked = d.marked().map(str::to_owned);
                    marked.unwrap_or_else(|| d.vt.screen().contents())
                };
                backend.copy(&text)?;
                return Ok(true);
            }
            Character(c) if ctrl && shift && c.eq_ignore_ascii_case("v") => {
                // The clipboard is that of whoever shows the window, and its text comes later: `pasted`.
                self.asks = Some(xen::WindowCommand::Paste);
                return Ok(true);
            }
            Character(s) if ctrl => match s.as_bytes() {
                [sign] => vec![control(*sign).unwrap_or(*sign)],
                _ => return Ok(false),
            },
            Named(Enter) => vec![13],
            Named(Backspace) => vec![if ctrl { 8 } else { 127 }],
            Named(Tab) if shift => b"\x1b[Z".to_vec(),
            Named(Tab) => vec![9],
            Named(Escape) => vec![27],
            Named(name) => {
                let of_an_application = self.display().vt.screen().application_cursor();
                let Some(bytes) = named(name, mods, of_an_application) else {
                    return Ok(false);
                };
                // What is held beside it is in there already.
                self.send(bytes)?;
                return Ok(true);
            }
            Character(c) => event.text.unwrap_or(c).as_bytes().to_vec(),
            _ => return Ok(false),
        };
        if mods.alt() {
            bytes.insert(0, 27);
        }
        self.send(bytes)?;
        Ok(true)
    }
    /// The text that was pasted goes in as one piece, and cannot end that piece itself.
    #[cfg(not(target_os = "android"))]
    pub fn pasted(&mut self, text: &str) -> Result<(), Sentence> {
        if text.len() > 1024 * 1024 {
            return Err(t!("Paste exceeds 1 MiB"));
        }
        let mut text = text.replace('\x1b', "");
        if self.display().vt.screen().bracketed_paste() {
            text = format!("\x1b[200~{text}\x1b[201~");
        }
        self.send(text.into_bytes())
    }
}
/// What a sign says with Ctrl, as every terminal has it. Not every sign says something: `-` and `=` are only themselves.
#[cfg(not(target_os = "android"))]
fn control(sign: u8) -> Option<u8> {
    Some(match sign {
        b'a'..=b'z' | b'A'..=b'Z' | b'@' | b'['..=b'_' | b' ' | b'`' => sign & 31,
        b'2' => 0,
        b'3'..=b'7' => sign - 24,
        b'8' | b'?' => 127,
        b'/' => 31,
        _ => return None,
    })
}
/// What a key that writes nothing says, with what is held beside it, as xterm says it.
#[cfg(not(target_os = "android"))]
fn named(key: xen::NamedKey, mods: xen::Modifiers, of_an_application: bool) -> Option<Vec<u8>> {
    use xen::NamedKey::*;
    let held = 1 + u8::from(mods.shift()) + 2 * u8::from(mods.alt()) + 4 * u8::from(mods.control());
    let letter = match key {
        ArrowUp => Some('A'),
        ArrowDown => Some('B'),
        ArrowRight => Some('C'),
        ArrowLeft => Some('D'),
        Home => Some('H'),
        End => Some('F'),
        F1 => Some('P'),
        F2 => Some('Q'),
        F3 => Some('R'),
        F4 => Some('S'),
        _ => None,
    };
    if let Some(letter) = letter {
        let start = if of_an_application || letter >= 'P' {
            'O'
        } else {
            '['
        };
        return Some(
            match held {
                1 => format!("\x1b{start}{letter}"),
                _ => format!("\x1b[1;{held}{letter}"),
            }
            .into_bytes(),
        );
    }
    let number = match key {
        Insert => 2,
        Delete => 3,
        PageUp => 5,
        PageDown => 6,
        F5 => 15,
        F6 => 17,
        F7 => 18,
        F8 => 19,
        F9 => 20,
        F10 => 21,
        F11 => 23,
        F12 => 24,
        _ => return None,
    };
    Some(
        match held {
            1 => format!("\x1b[{number}~"),
            _ => format!("\x1b[{number};{held}~"),
        }
        .into_bytes(),
    )
}
#[test]
#[cfg(not(target_os = "android"))]
fn a_key_says_to_the_shell_what_it_says_in_every_terminal() {
    use xen::{Modifiers as Mods, NamedKey::*};
    let none = Mods::default();
    let said =
        |key, mods, application| String::from_utf8(named(key, mods, application).unwrap()).unwrap();
    assert_eq!(said(ArrowUp, none, false), "\x1b[A");
    assert_eq!(said(ArrowUp, none, true), "\x1bOA");
    assert_eq!(said(ArrowRight, Mods::CONTROL, true), "\x1b[1;5C");
    assert_eq!(said(F1, none, false), "\x1bOP");
    assert_eq!(said(F10, none, false), "\x1b[21~");
    assert_eq!(said(F5, Mods::SHIFT, false), "\x1b[15;2~");
    assert_eq!(said(Delete, Mods::ALT, false), "\x1b[3;3~");
    assert_eq!(named(PrintScreen, none, false), None);
    let with_ctrl = |sign: char| control(sign as u8);
    assert_eq!(
        (with_ctrl('c'), with_ctrl('W'), with_ctrl('[')),
        (Some(3), Some(23), Some(27))
    );
    assert_eq!((with_ctrl(' '), with_ctrl('/')), (Some(0), Some(31)));
    // Not Enter, and not the last command again: they say nothing with Ctrl.
    assert_eq!(
        (with_ctrl('-'), with_ctrl('0'), with_ctrl('=')),
        (None, None, None)
    );
}
/// What the terminal of `choice` is opened with: the device's key and serial while it is open, nothing for this one's own.
fn terminal_link(
    choice: &TerminalChoice,
    devices: &[crate::desktop::PhoneItem],
) -> Option<(String, String)> {
    let TerminalChoice::Device(key) = choice else {
        return Some(Default::default());
    };
    let chosen = devices.iter().find(|ph| ph.key == *key)?;
    match &chosen.link {
        PhoneLink::Open { serial } => Some((key.clone(), serial.clone())),
        _ => None,
    }
}
#[test]
fn a_terminal_never_moves_to_another_device_by_itself() {
    let device = |key: &str, link, target| crate::desktop::PhoneItem {
        key: key.to_owned(),
        name: key.to_owned(),
        face: None,
        link,
        seen: t!("never reached"),
        target,
        paired: true,
        presence: None,
        pairing: None,
        here: false,
        computer: true,
    };
    let open = || PhoneLink::Open {
        serial: String::new(),
    };
    let chosen = TerminalChoice::Device("server".to_owned());
    // The chosen one is gone, and the service speaks of another as its target now.
    let gone = [
        device("server", PhoneLink::Off, false),
        device("other", open(), true),
    ];
    assert_eq!(terminal_link(&chosen, &gone), None);
    let back = [
        device("server", open(), false),
        device("other", open(), true),
    ];
    assert_eq!(terminal_link(&chosen, &back).unwrap().0, "server");
    assert!(terminal_link(&TerminalChoice::Own, &gone).is_some());
}
impl App {
    pub fn sync_terminal(&mut self, area: Rect, zoom: f32) {
        if self.page != Page::Terminal {
            return;
        }
        if let Some(error) = self.live.as_mut().and_then(Live::finish_program) {
            self.notices.post(error, Kind::Error);
        }
        let Some(desk) = &self.desk else { return };
        self.terminal_devices = desk.phones();
        if self.terminal_choice.is_none() {
            self.terminal_choice = if desk.has_own_terminal() {
                Some(TerminalChoice::Own)
            } else {
                let target = self.terminal_devices.iter().find(|ph| ph.target);
                target.map(|ph| TerminalChoice::Device(ph.key.clone()))
            };
        }
        let key = (self.terminal_choice.as_ref())
            .and_then(|choice| terminal_link(choice, &self.terminal_devices));
        if self.terminal_target == key {
            return;
        }
        self.terminal_target = key;
        self.commands = false;
        self.live = None;
        self.history = None;
        self.draft.clear();
        if let Some((key, serial)) = &self.terminal_target {
            let size = Grid::new(self, zoom).size(area);
            let (live, io) = if self.backend.is_computer() || self.default_shell {
                Live::new(self.redraw.clone(), size)
            } else {
                Live::mobile(self.redraw.clone(), size)
            };
            let opened = if self.terminal_choice == Some(TerminalChoice::Own) {
                desk.own_terminal(io)
            } else {
                desk.terminal(key, serial, io)
            };
            if opened {
                self.live = Some(live);
            }
        }
        self.field = None;
        if self.backend.is_computer() && self.live.is_none() {
            self.open_field(Field::Command, Editor::new(InputKind::Text, ""));
        }
    }
    #[cfg(not(target_os = "android"))]
    pub fn live_key(&mut self, event: &xen::Keystroke<'_>) -> bool {
        let backend = self.backend.clone();
        self.with_live(|live| live.stroke(event, backend.as_ref()))
    }
    #[cfg(not(target_os = "android"))]
    pub fn live_pasted(&mut self, text: &str) -> bool {
        self.with_live(|live| live.pasted(text).map(|()| true))
    }
    #[cfg(not(target_os = "android"))]
    pub fn live_button(&mut self, input: &xen::ButtonInput) -> bool {
        if input.phase == xen::ButtonPhase::Down {
            return self.with_live(|live| Ok(live.button(input)));
        }
        // What was begun there ends there, whatever lies over it by now.
        self.live.as_mut().is_some_and(|live| live.button(input))
    }
    /// Whether what a person types goes to a terminal: one is shown, and nothing lies over it.
    #[cfg(not(target_os = "android"))]
    pub fn live_hears(&self) -> bool {
        self.page == Page::Terminal
            && self.live.is_some()
            && !self.commands
            && !self.overlay
            && self.confirm.is_none()
            && self.expanded.is_none()
            && self.field.is_none()
    }
    /// Gives the terminal what the person did, if it hears it.
    #[cfg(not(target_os = "android"))]
    fn with_live(&mut self, give: impl FnOnce(&mut Live) -> Result<bool, Sentence>) -> bool {
        if !self.live_hears() {
            return false;
        }
        let Some(live) = &mut self.live else {
            return false;
        };
        give(live).unwrap_or_else(|why| {
            self.notices.post(why, Kind::Error);
            true
        })
    }
}
fn color(c: vtcore::Color, default: u32) -> u32 {
    match c {
        vtcore::Color::Default => default,
        vtcore::Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
        vtcore::Color::Idx(i @ 0..=15) => [
            0x202124, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf,
            0x707880, 0xff8080, 0xb4e88a, 0xffdf8b, 0x81bfff, 0xe69dff, 0x80e7ee, 0xffffff,
        ][i as usize],
        vtcore::Color::Idx(i @ 16..=231) => {
            let n = i - 16;
            let level = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
            u32::from_be_bytes([0, level(n / 36), level(n / 6 % 6), level(n % 6)])
        }
        vtcore::Color::Idx(i) => u32::from(8 + (i - 232) * 10) * 0x10101,
    }
}
impl Ui<'_> {
    pub fn terminal_pad(&mut self, live: &Live, area: Rect) {
        use TermKey::*;
        let anchor = live.pad_anchor.get();
        let bottom = anchor.y - 5.;
        let step = 47_f32.min((bottom - area.y) / 3.).min(area.w / 3.);
        if step < 20. {
            return;
        }
        let center = anchor.x + anchor.w * 0.5;
        let x = (center - 1.5 * step).clamp(area.x, (area.x + area.w - 3. * step).max(area.x));
        let y = bottom - step * 3.;
        let t = live
            .pad_opened
            .map_or(1., |start| self.s.entrance(start, self.app.duration(145)));
        for (col, row, icon, action) in [
            (0., 0., "󰁮", Action::Terminal(Backspace)),
            (1., 0., "", Action::Terminal(Up)),
            (2., 0., "󰃢", Action::Terminal(Clear)),
            (0., 1., "", Action::Terminal(Left)),
            (1., 1., "󰌑", Action::Terminal(Enter)),
            (2., 1., "", Action::Terminal(Right)),
            (1., 2., "", Action::Terminal(Down)),
        ] {
            let size = step * (0.2 + 0.8 * t);
            let key = Rect::new(
                center + (x + (col + 0.5) * step - center) * t - size * 0.5,
                bottom + (y + (row + 0.5) * step - bottom) * t - size * 0.5,
                size,
                size,
            )
            .inset(1.5, 1.5);
            let id = self.ids.bind(action);
            self.s.control(key, id);
            let fill = if self.s.feedback.pressed == Some(id) {
                self.p.selected
            } else if col == row || row == 0. && col == 2. {
                self.p.card
            } else {
                self.p.line
            };
            self.s.quad(key, size * 0.31, fill);
            self.icon(key, icon, self.p.ink);
        }
    }
    pub fn terminal_toolbar(&mut self, live: &Live, nav: Rect) {
        use TermKey::*;
        let local = live.active(Compose);
        let opened = live.active(Keyboard);
        let write = self.say(if local { t!("Command…") } else { t!("stdin") });
        let line = self.say(t!("Line+"));
        let keys: &[(TermKey, &str)] = if !opened {
            &[
                (Control, "Ctrl"),
                (Escape, "Esc"),
                (Tab, "Tab"),
                (Pad, ""),
                (Keyboard, &write),
            ]
        } else if !local {
            &[
                (Control, "Ctrl"),
                (Escape, "Esc"),
                (Tab, "Tab"),
                (Pad, ""),
                (Shift, "Shift"),
                (Left, ""),
                (Right, ""),
            ]
        } else {
            &[
                (Newline, &line),
                (Escape, "Esc"),
                (Tab, "Tab"),
                (Pad, ""),
                (Shift, "Shift"),
                (Left, ""),
                (Right, ""),
                (Enter, ""),
            ]
        };
        let width = (nav.w - 12.).min(500.);
        let bar = nav.at((nav.w - width) * 0.5, 8., width, 54.);
        self.s.quad(bar, 27., self.p.line);
        self.s.quad(bar.inset(1., 1.), 26., self.p.card);
        if opened && local && !live.plain_input {
            let row = bar.inset(8., 4.);
            self.s.quad(bar.at(0., -10., bar.w, 35.), 0., self.p.card);
            let right = row.w - 43.;
            for (x, icon, action) in [
                (
                    0.,
                    if live.attachment.is_some() {
                        ""
                    } else {
                        ""
                    },
                    Action::Attach,
                ),
                (45., "", Action::Terminal(Pad)),
                (right - 48., "", Action::Dictate),
                (right, "", Action::Terminal(Enter)),
            ] {
                let r = row.at(x, 0., 43., row.h);
                if action == Action::Terminal(Pad) {
                    live.pad_anchor.set(r);
                }
                self.s.control(r, self.ids.bind(action));
                if x == right {
                    self.s.quad(r, 21., self.p.gold);
                }
                self.icon(r, icon, if x == right { self.p.on } else { self.p.ink });
            }
            if live.attachment.is_some() {
                self.label(
                    row.at(139., 0., (right - 190.).max(0.), row.h),
                    t!("File → stdin"),
                    11.,
                    self.p.gold,
                );
            }
            return;
        }
        if live.input_visible() {
            self.s.quad(bar.at(0., -9., bar.w, 35.), 0., self.p.card);
        }
        let inner = bar.inset(6., 5.);
        let compact = !opened;
        let width = inner.w / if compact { 7. } else { keys.len() as f32 };
        if compact {
            let history = inner.at(4. * width, 0., width, inner.h);
            let action = if local {
                Action::History(true)
            } else {
                Action::Terminal(Up)
            };
            self.s.control(history, self.ids.bind(action));
            self.icon(history, "", self.p.ink);
        }
        for (index, &(key, title)) in keys.iter().enumerate() {
            let r = if compact && key == Keyboard {
                inner.at(5. * width, 0., 2. * width, inner.h)
            } else {
                inner.at(index as f32 * width, 0., width, inner.h)
            };
            if key == Pad {
                live.pad_anchor.set(r);
            }
            let action = Action::Terminal(key);
            let id = self.ids.bind(action);
            self.s.control(r, id);
            let selected = live.active(key) || self.s.feedback.pressed == Some(id);
            if !opened && index < 4 {
                self.s.quad(r.inset(2., 3.), 18., self.p.selected);
            }
            let accent = selected || key == Enter;
            if accent {
                self.s.quad(
                    r.inset(0., 2.),
                    20.,
                    if key == Enter {
                        self.p.gold
                    } else {
                        self.p.selected
                    },
                );
            }
            let ink = if key == Enter {
                self.p.on
            } else if selected {
                self.p.gold
            } else {
                self.p.ink
            };
            // An icon is one letter.
            if title.chars().nth(1).is_some() {
                xen::Label::new(title, 12., ink)
                    .align(xen::Align::Center)
                    .shrink_to_fit(9.)
                    .paint(self.s, r.inset(2., 0.));
            } else {
                self.icon(r, title, ink);
            }
        }
    }
    /// The window supplies the input slot. Neither shell output, cursor
    /// addressing nor scrolling participates in laying out the mobile editor.
    pub fn mobile_input(&mut self, live: &Live, slot: Rect) -> f32 {
        if live.display().end.is_some() || slot.h <= 16. {
            return 0.;
        }
        let Grid { font, px, w, h } = Grid::new(self.app, self.s.ui_scale);
        let mut input = live.composer.borrow_mut();
        let content = slot.inset(14., 8.);
        let bounds = if input.composing() {
            input.prepare_local(content, (w, h))
        } else {
            // Programs such as password readers own their own echo policy.
            // Anchor the IME here too, but never render their raw keystrokes.
            let row = content.band((content.h - h).max(0.), h.min(content.h));
            input.prepare(xen_terminal::Grid {
                viewport: row,
                cell: (w, h),
                size: (1, 1),
                cursor: (0, 0),
            });
            row
        };
        let height = (bounds.h + 16.).min(slot.h);
        let panel = slot.band(slot.h - height, height);
        self.s.quad(panel, 16., self.p.card);
        self.s
            .quad(panel.band(panel.h * 0.5, panel.h * 0.5), 0., self.p.card);
        if input.composing() {
            if input.text().is_empty() {
                self.label(bounds.inset(4., 0.), t!("Command…"), 14., self.p.muted);
            }
            input.paint(
                self.s,
                &font,
                px,
                xen_terminal::Colors {
                    foreground: self.p.ink,
                    background: self.p.card,
                    selection: self.p.selected,
                    caret: self.p.gold,
                },
            );
        } else {
            self.label(bounds, t!("stdin"), 13., self.p.muted);
        }
        // Suggestions are controls of the app editor, never program stdin.
        if input.composing()
            && input.active(TermKey::Keyboard)
            && (!input.text().trim().is_empty() || live.show_recent)
            && input.text().len() <= 256
            && slot.h - height >= 90.
        {
            let suggestions = if input.text().trim().is_empty() {
                live.recent.iter().rev().take(2).cloned().collect()
            } else {
                crate::completion::suggest(input.text(), &[])
            };
            if !suggestions.is_empty() {
                let strip = slot.band(slot.h - height - 42., 38.);
                for (rect, line) in strip.columns::<2>(6.).into_iter().zip(suggestions) {
                    self.button(rect, plain(&line), Action::Suggest(line.clone()), false);
                }
                return height + 42.;
            }
        }
        height
    }
    /// `keyed` says whether the keys go there: its cursor is hollow otherwise.
    pub fn live_screen(&mut self, live: &Live, area: Rect, keyed: bool) {
        let grid = Grid::new(self.app, self.s.ui_scale);
        let mut place = Place {
            area,
            w: grid.w,
            h: grid.h.max(1.),
            shift: 0,
        };
        let mut d = live.display();
        live.resize(&mut d, grid.size(area));
        #[cfg(not(target_os = "android"))]
        if let Some(next) = d.pull(place, self.s.now()) {
            self.s.request_frame_in(next);
        }
        // Only the desktop has an inline editing mode. The phone's output
        // renderer never lays out input or paints a second cursor.
        let mut desktop = (!live.mobile).then(|| live.composer.borrow_mut());
        let inline = desktop.as_ref().is_some_and(|c| c.composing())
            && d.vt.screen().scrollback() == 0
            && d.end.is_none();
        let s = d.vt.screen();
        let (rows, cols) = s.size();
        if !d.ready && d.end.is_none() && !inline {
            let elapsed = self.s.now().saturating_duration_since(live.started);
            let timeout = Duration::from_secs(8);
            let row = area.band(0., 36.);
            if elapsed < timeout {
                self.s.request_frame_in(timeout - elapsed);
                self.label(row, t!("Connecting to shell…"), 14., self.p.muted);
            } else {
                self.surface(row, Action::Reconnect, self.p.card);
                self.label(
                    row.inset(8., 0.),
                    t!("Waiting for shell · Reconnect"),
                    14.,
                    self.p.gold,
                );
            }
            return;
        }
        let Grid { font, px, w, h } = grid;
        let mut run = String::new();
        let shift = if let Some(composer) = desktop.as_mut()
            && s.scrollback() == 0
            && d.end.is_none()
        {
            composer
                .prepare(xen_terminal::Grid {
                    viewport: area,
                    cell: (w, h),
                    size: (rows, cols),
                    cursor: s.input_position(),
                })
                .min(rows as usize) as u16
        } else {
            0
        };
        place.shift = shift;
        live.place.set(place);
        // While a line is composed, the pointer is its editor's.
        #[cfg(not(target_os = "android"))]
        if desktop.as_ref().is_some_and(|c| !c.composing()) {
            let foot = if d.end.is_some() { 36. } else { 0. };
            let screen = area.band(0., (area.h - foot).max(0.));
            self.s.on_buttons(screen, SCREEN);
            self.s.cursor(screen, xen::Cursor::Text);
        }
        for row in shift..rows {
            let bounds = area.band(f32::from(row - shift) * h, h);
            #[cfg(not(target_os = "android"))]
            let marked = d.marked_in(row);
            #[cfg(target_os = "android")]
            let marked = 0..0;
            if !marked.is_empty() {
                let (from, to) = (f32::from(marked.start) * w, f32::from(marked.end) * w);
                let cells = bounds.at(from, 0., to - from, h);
                self.s.quad(cells, 0., self.p.selected);
            }
            let mut start = 0;
            let mut ink = self.p.ink;
            for col in 0..cols {
                let Some(cell) = s.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let mut fg = color(cell.fgcolor(), self.p.ink);
                let mut bg = color(cell.bgcolor(), self.p.bg);
                if cell.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                let x = f32::from(col) * w;
                let span = if cell.is_wide() { 2. * w } else { w };
                if bg != self.p.bg && !marked.contains(&col) {
                    self.s.quad(bounds.at(x, 0., span, h), 0., bg);
                }
                if cell.underline() {
                    self.s.quad(bounds.at(x, h - 2., span, 1.), 0., fg);
                }
                // A fallback font's advance is not the terminal cell width.
                // Keep ASCII runs shaped together, but anchor wide glyphs and
                // combining clusters to their actual VT column.
                let separate = cell.is_wide() || !cell.contents().is_ascii();
                if fg != ink || cell.contents().is_empty() || separate {
                    if !run.is_empty() {
                        let left = f32::from(start) * w;
                        font.paint(self.s, bounds.at(left, 0., x - left, h), px, ink, &run);
                        run.clear();
                    }
                    ink = fg;
                }
                if separate {
                    font.paint(self.s, bounds.at(x, 0., span, h), px, fg, cell.contents());
                    continue;
                }
                if run.is_empty() {
                    start = col;
                }
                run.push_str(cell.contents());
            }
            if !run.is_empty() {
                let left = f32::from(start) * w;
                font.paint(self.s, bounds.at(left, 0., area.w - left, h), px, ink, &run);
                run.clear();
            }
        }
        if let Some(result) = &d.end {
            let end = match result {
                Ok(Some(code)) => self.say(t!("Exited · {code}", code = code)),
                Ok(None) => self.say(t!("Session closed")),
                Err(e) => self.say(e),
            };
            let again = self.say(t!("Reconnect"));
            let r = area.band(area.h - 36., 36.);
            self.surface(r, Action::Reconnect, self.p.card);
            // What can be done stays in sight, however long the reason is.
            let again = xen::Label::new(&again, 13., self.p.gold);
            let wide = again.measure_in(self.s).width;
            again.paint(self.s, r.at(r.w - wide - 8., 0., wide, r.h));
            xen::Label::new(&end, 13., self.p.ink)
                .shrink_to_fit(10.)
                .paint(self.s, r.at(8., 0., (r.w - wide - 28.).max(0.), r.h));
        } else if let Some(composer) = desktop.filter(|_| inline) {
            composer.paint(
                self.s,
                &font,
                px,
                xen_terminal::Colors {
                    foreground: self.p.ink,
                    background: self.p.bg,
                    selection: self.p.selected,
                    caret: self.p.gold,
                },
            );
        } else if !live.mobile && !s.hide_cursor() && s.scrollback() == 0 {
            let (row, col) = s.cursor_position();
            let cell = area.at(f32::from(col) * w, f32::from(row) * h, w, h);
            let hollow = [
                cell.band(0., 1.),
                cell.band(h - 1., 1.),
                cell.at(0., 0., 1., h),
                cell.at(w - 1., 0., 1., h),
            ];
            let bar = [cell.at(0., 0., 2., h)];
            for part in if keyed { &bar[..] } else { &hollow } {
                self.s.quad(*part, 0., self.p.gold);
            }
        }
    }
}
#[test]
fn keyboard_height_preserves_live_tail_history_and_output_position() {
    let (mut live, io) = Live::new(None, (28, 40));
    for n in 1..=120 {
        (io.output)(format!("\x1b[31m{n}\x1b[0m\r\n").as_bytes());
    }
    for height in [15, 28, 12, 28] {
        let mut d = live.display();
        live.resize(&mut d, (height, 40));
        let s = d.vt.screen();
        assert_eq!(s.cursor_position(), (height - 1, 0));
        assert_eq!(s.history_len() + usize::from(height), 121);
        assert_eq!(s.rows(0, 40).nth(usize::from(height - 2)).unwrap(), "120");
        assert_eq!(
            s.cell(height - 2, 0).unwrap().fgcolor(),
            vtcore::Color::Idx(1)
        );
    }
    assert!(live.scroll(Scroll::Home));
    assert_eq!(live.display().vt.screen().rows(0, 40).next().unwrap(), "1");
    assert!(live.scroll(Scroll::End));
    (io.output)(b"next");
    assert!(live.display().vt.screen().contents().ends_with("120\nnext"));
}

#[test]
fn keyboard_shrink_uses_blank_space_below_short_output_first() {
    let (live, io) = Live::new(None, (28, 40));
    (io.output)(b"short\r\n");
    let mut d = live.display();
    live.resize(&mut d, (12, 40));
    assert_eq!(d.vt.screen().history_len(), 0);
    assert_eq!(d.vt.screen().cursor_position(), (1, 0));
    assert_eq!(d.vt.screen().rows(0, 40).next().unwrap(), "short");
}

/// The keyboard of a phone comes and goes, a window is made lower: what was one line is copied as one, and is joined again
/// where there is room for it.
#[test]
fn a_long_line_stays_one_line_when_only_the_height_changes() {
    let (live, io) = Live::new(None, (10, 20));
    (io.output)(b"abcdefghijklmnopqrstuvwxyz\r\n$");
    let mut d = live.display();
    for size in [(6, 20), (12, 20), (12, 40)] {
        live.resize(&mut d, size);
        assert_eq!(
            d.vt.screen().contents(),
            "abcdefghijklmnopqrstuvwxyz\n$",
            "{size:?}"
        );
    }
    let first = d.vt.screen().rows(0, 40).next();
    assert_eq!(first.unwrap(), "abcdefghijklmnopqrstuvwxyz");
}

#[test]
fn startup_queries_do_not_hide_the_prompt_or_hold_the_session_open() {
    let (live, mut io) = Live::new(None, (31, 113));
    assert_eq!(io.size, (31, 113));
    (io.output)(b"\x1b[3;7H\x1b[");
    (io.output)(b"6n");
    assert_eq!(
        io.keys.try_recv().unwrap(),
        Keys::Typed(b"\x1b[3;7R".to_vec())
    );
    assert!(!live.display().ready);
    (io.output)(b"$ ");
    assert!(live.display().ready);
    drop(live);
    assert!(io.keys.is_closed());
}
#[test]
fn alternate_stdin_scroll_routes_only_negotiated_mouse_events_and_isolates_history() {
    let (mut live, mut io) = Live::new(None, (3, 20));
    (io.output)(b"normal\x1b[?1049hfirst\r\nsecond\r\nthird\r\nlast");
    assert!(live.scroll(Scroll::Lines(-1.)));
    assert!(live.display().vt.screen().contents().contains("first"));
    assert!(io.keys.try_recv().is_err());
    assert!(live.scroll(Scroll::End));
    (io.output)(b"\x1b[?1002h\x1b[?1006h");
    assert!(live.scroll(Scroll::Pixels(-10.)));
    assert!(io.keys.try_recv().is_err());
    assert!(live.scroll(Scroll::Pixels(-11.)));
    assert_eq!(
        io.keys.try_recv().unwrap(),
        Keys::Typed(b"\x1b[<64;11;2M".to_vec())
    );
    assert!(live.scroll(Scroll::Lines(1.)));
    assert_eq!(
        io.keys.try_recv().unwrap(),
        Keys::Typed(b"\x1b[<65;11;2M".to_vec())
    );
    (io.output)(b"\x1b[?1002l\x1b[?1049l");
    assert!(live.display().vt.screen().contents().contains("normal"));
    (io.output)(b"\x1b[?1049h");
    assert!(!live.scroll(Scroll::Home));
}

#[test]
fn split_output_resize_scrollback_and_input() {
    let (mut live, mut io) = Live::new(None, (24, 80));
    {
        let mut d = live.display();
        live.resize(&mut d, (2, 20));
    }
    assert_eq!(
        io.keys.try_recv().unwrap(),
        Keys::Resized {
            rows: 2,
            columns: 20
        }
    );
    (io.output)(b"old\r\nnext\r\n\x1b[3");
    (io.output)(b"1mA\xc3");
    (io.output)(b"\xa9");
    {
        let d = live.display();
        let s = d.vt.screen();
        assert_eq!(s.cell(1, 0).unwrap().fgcolor(), vtcore::Color::Idx(1));
        assert_eq!(s.cursor_position(), (1, 2));
    }
    assert!(live.scroll(Scroll::Home));
    assert!(live.display().vt.screen().contents().contains("old"));
    live.send(vec![3]).unwrap();
    assert_eq!(io.keys.try_recv().unwrap(), Keys::Typed(vec![3]));
    assert_eq!(live.display().vt.screen().scrollback(), 0);
}

#[test]
fn one_enter_inserts_once_only_after_the_remote_echo() {
    let (mut live, mut io) = Live::new(None, (10, 40));
    (io.output)(b"$ \x1b[?2004h");
    live.press(TermKey::Compose).unwrap();
    live.editor(true).unwrap().insert("line 1\nline 2");
    live.edited(Input::Type).unwrap();
    (io.output)(b"\r\nprogress\r\n> ");
    assert!(io.keys.try_recv().is_err());
    assert_eq!(live.display().vt.screen().contents(), "$ \nprogress\n> ");
    live.edited(Input::Submit).unwrap();
    live.edited(Input::Submit).unwrap();
    assert_eq!(
        io.keys.try_recv().unwrap(),
        Keys::Typed(b"\x1b[200~line 1\nline 2\x1b[201~\r".to_vec())
    );
    assert!(io.keys.try_recv().is_err());
    assert!(!live.display().vt.screen().contents().contains("line 1"));
    (io.output)(b"line 1\r\nline 2");
    assert_eq!(
        live.display()
            .vt
            .screen()
            .contents()
            .matches("line 1")
            .count(),
        1
    );
    live.editor(true).unwrap().insert("not sent");
    drop(live);
    assert!(io.keys.is_closed());
    let (mut next, mut second) = Live::new(None, (10, 40));
    next.press(TermKey::Compose).unwrap();
    next.edited(Input::Submit).unwrap();
    assert!(second.keys.try_recv().is_err());
}

#[test]
fn a_full_transport_retains_selection_and_sends_only_one_retry() {
    let (mut live, mut io) = Live::new(None, (6, 40));
    live.press(TermKey::Compose).unwrap();
    let e = live.editor(true).unwrap();
    e.insert("try again");
    e.select(0, 3);
    while live.input.capacity() > 0 {
        live.send(vec![1]).unwrap();
    }
    assert!(live.edited(Input::Submit).is_err());
    assert_eq!(live.editor(true).unwrap().selection(), (0, 3));
    while let Ok(event) = io.keys.try_recv() {
        assert_eq!(event, Keys::Typed(vec![1]));
    }
    live.edited(Input::Submit).unwrap();
    live.edited(Input::Submit).unwrap();
    assert_eq!(
        io.keys.try_recv().unwrap(),
        Keys::Typed(b"try again\r".to_vec())
    );
    assert!(io.keys.try_recv().is_err());
    drop(io.keys);
    live.editor(true).unwrap().insert("offline");
    assert!(live.edited(Input::Submit).is_err());
    assert_eq!(live.editor(true).unwrap().text(), "offline");
}
#[test]
fn vtcore_reflows_the_prompt_on_rotation_without_adding_the_draft() {
    let (mut live, io) = Live::new(None, (8, 20));
    (io.output)(b"abcdefghijklmnopqrst");
    {
        let d = live.display();
        assert_eq!(d.vt.screen().cursor_position(), (0, 19));
        assert_eq!(d.vt.screen().input_position(), (0, 20));
    }
    (io.output)(b"uvwx");
    assert_eq!(
        live.display().vt.screen().contents(),
        "abcdefghijklmnopqrstuvwx"
    );
    live.press(TermKey::Compose).unwrap();
    live.editor(true).unwrap().insert("private draft");
    for cols in [9, 40] {
        let mut d = live.display();
        live.resize(&mut d, (6, cols));
        assert_eq!(d.vt.screen().contents(), "abcdefghijklmnopqrstuvwx");
        assert_eq!(d.vt.screen().cursor_position().1, 24 % cols);
    }
    assert_eq!(live.editor(true).unwrap().text(), "private draft");
    (io.output)(b"\r\nhard break");
    assert_eq!(
        live.display().vt.screen().contents(),
        "abcdefghijklmnopqrstuvwx\nhard break"
    );
}
