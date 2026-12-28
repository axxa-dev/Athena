//! What keys do anywhere in the window. One list, which the keyboard, the page that shows it and the search read. A person
//! gives an action another key on that page, and it is kept in one line of the settings.
use super::*;
use athena_api::languages::title;
use std::fmt;
use xen::{KeyValue, Keystroke, NamedKey, WindowCommand};

/// One thing a key does.
pub(super) struct Shortcut {
    /// What it is kept under.
    id: &'static str,
    /// What a person reads.
    title: &'static str,
    /// Its keys when nobody chose another.
    keys: &'static [&'static str],
    group: Group,
    does: fn(&mut App),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Group {
    Pages,
    Window,
}

impl Shortcut {
    /// Whether there is anything here that it does.
    fn is_there(&self, app: &App) -> bool {
        self.id != "extensions" || app.backend.extensions().is_some()
    }
}

/// All of them, in the order they are shown.
const SHORTCUTS: &[Shortcut] = &[
    page("devices", title!("Devices"), &["Alt+1"], |app| {
        app.show(Page::Devices)
    }),
    page("terminal", title!("Terminal"), &["Alt+2"], |app| {
        app.show(Page::Terminal)
    }),
    page("console", title!("Console"), &["Alt+3"], |app| {
        app.show(Page::Console)
    }),
    page("extensions", title!("Extensions"), &["Alt+4"], |app| {
        app.show(Page::Extensions)
    }),
    page("permissions", title!("Permissions"), &["Alt+5"], |app| {
        app.show(Page::Permissions)
    }),
    page("appearance", title!("Appearance"), &["Alt+6"], |app| {
        app.show(Page::Appearance)
    }),
    page("languages", title!("Languages"), &["Alt+7"], |app| {
        app.show(Page::Languages)
    }),
    page(
        "computer",
        title!("Computer"),
        &["Alt+8", "Ctrl+,"],
        |app| app.show(Page::Computer),
    ),
    page(
        "search",
        title!("Search"),
        &["Ctrl+F", "Ctrl+Shift+F"],
        App::search,
    ),
    page(
        "add",
        title!("Add a device"),
        &["Ctrl+N", "Ctrl+Shift+N"],
        |app| {
            if !matches!(app.field, Some((Field::Add, _))) {
                app.show(Page::Devices);
                app.apply(Action::Edit(Field::Add, String::new()));
            }
        },
    ),
    page("back", title!("Back"), &["Alt+ArrowLeft"], |app| {
        app.apply(Action::Back)
    }),
    page(
        "shortcuts",
        title!("Shortcuts"),
        &["F1", "Ctrl+Shift+F1"],
        |app| app.show(Page::Shortcuts),
    ),
    window(
        "host",
        title!("Turn the host on or off"),
        &["Ctrl+Shift+H"],
        |app| {
            app.apply(Action::Host(!app.backend.host_on()));
        },
    ),
    window("larger", title!("Larger"), &["Ctrl+=", "Ctrl++"], |app| {
        app.resize(1)
    }),
    window("smaller", title!("Smaller"), &["Ctrl+-"], |app| {
        app.resize(-1)
    }),
    window("actual", title!("Size at 100%"), &["Ctrl+0"], |app| {
        app.resize(0)
    }),
    window("menu", title!("Fold the menu"), &["Ctrl+Shift+M"], |app| {
        app.apply(Action::Fold)
    }),
    window("screen", title!("Fill the screen"), &["F11"], |app| {
        app.window_command = Some(WindowCommand::Fullscreen(!app.fullscreen));
    }),
    window(
        "close",
        title!("Close the window"),
        &["Ctrl+W", "Ctrl+Shift+W"],
        |app| {
            app.window_command = Some(WindowCommand::Close);
        },
    ),
];
const fn page(
    id: &'static str,
    title: &'static str,
    keys: &'static [&'static str],
    does: fn(&mut App),
) -> Shortcut {
    Shortcut {
        id,
        title,
        keys,
        group: Group::Pages,
        does,
    }
}
const fn window(
    id: &'static str,
    title: &'static str,
    keys: &'static [&'static str],
    does: fn(&mut App),
) -> Shortcut {
    Shortcut {
        id,
        title,
        keys,
        group: Group::Window,
        does,
    }
}

/// What the terminal itself does with a key (see [`live`]). It does the same in the window of another application, where
/// nothing of this is chosen.
const OF_THE_TERMINAL: &[(&str, &str)] = &[
    (title!("Copy what is marked"), "Ctrl+Shift+C"),
    (title!("Paste"), "Ctrl+Shift+V"),
    (title!("Compose a line"), "Ctrl+Shift+E"),
    (title!("Mark the output above"), "Ctrl+Shift+ArrowUp"),
    (title!("Mark the output below"), "Ctrl+Shift+ArrowDown"),
    (title!("Back a page"), "Shift+PageUp"),
    (title!("Forward a page"), "Shift+PageDown"),
];

/// What is held beside a key.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Held {
    ctrl: bool,
    alt: bool,
    shift: bool,
}
/// A key with what is held beside it. Two strokes that mean the same are equal, and are written the same way.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Chord {
    held: Held,
    /// The sign it writes, as a capital, or its name: `P`, `?`, `Space`, `ArrowUp`.
    key: String,
}
impl Chord {
    /// `None` when only something held went down, when the key has no name, and when it is one of the system's.
    fn of(stroke: &Keystroke<'_>) -> Option<Self> {
        let mods = stroke.modifiers;
        // The key for commands is another one on a Mac.
        let (ctrl, foreign) = match cfg!(target_os = "macos") {
            true => (mods.meta(), mods.control()),
            false => (mods.control(), mods.meta()),
        };
        if foreign {
            return None;
        }
        let held = Held {
            ctrl,
            alt: mods.alt(),
            shift: mods.shift(),
        };
        let key = match stroke.key {
            KeyValue::Named(name) => format!("{name:?}"),
            KeyValue::Character(text) => text.to_owned(),
            _ => String::new(),
        };
        // Alt changes what a key writes, and some layouts write digits with Shift, or have no Latin letters: there it goes
        // by where the key is.
        let letter = held.alt || held.ctrl && !key.is_ascii();
        let place = stroke
            .code
            .map(|code| format!("{code:?}"))
            .unwrap_or_default();
        let placed = match (place.strip_prefix("Key"), place.strip_prefix("Digit")) {
            (Some(name), _) if letter => Some(name),
            (_, Some(name)) if held.ctrl || held.alt => Some(name),
            _ => None,
        };
        Self::new(placed.unwrap_or(&key), held)
    }
    fn new(key: &str, mut held: Held) -> Option<Self> {
        const ONLY_HELD: &[&str] = &[
            "Alt",
            "AltGraph",
            "CapsLock",
            "Control",
            "Ctrl",
            "Fn",
            "FnLock",
            "Hyper",
            "Meta",
            "NumLock",
            "ScrollLock",
            "Shift",
            "Super",
            "Symbol",
            "SymbolLock",
        ];
        if key.is_empty() || ONLY_HELD.contains(&key) {
            return None;
        }
        let mut signs = key.chars();
        let key = match (signs.next(), signs.next()) {
            (Some(' '), None) => "Space".to_owned(),
            (Some(sign), None) => {
                // A sign that is no letter says itself whether Shift was held.
                held.shift &= sign.is_alphabetic();
                sign.to_uppercase().to_string()
            }
            _ => key.to_owned(),
        };
        Some(Self { held, key })
    }
    /// Reads one as it is kept: `Ctrl+Shift+P`.
    fn parse(text: &str) -> Option<Self> {
        let (mut held, mut rest) = (Held::default(), text);
        while let Some((name, after)) = rest
            .split_once('+')
            .filter(|(name, after)| !name.is_empty() && !after.is_empty())
        {
            let hold = match name {
                "Ctrl" => &mut held.ctrl,
                "Alt" => &mut held.alt,
                "Shift" => &mut held.shift,
                _ => return None,
            };
            if std::mem::replace(hold, true) {
                return None;
            }
            rest = after;
        }
        Self::new(rest, held)
    }
    /// Whether it writes or moves in a field, which has it then.
    fn is_of_a_field(&self) -> bool {
        let function = self
            .key
            .strip_prefix('F')
            .is_some_and(|n| n.parse::<u8>().is_ok());
        !self.held.ctrl && !self.held.alt && !function
    }
    /// Whether a terminal that has the keyboard gets it rather than the window: a shell has whatever it can hear, but for
    /// what every terminal window keeps to itself.
    fn is_of_the_shell(&self) -> bool {
        let Held { ctrl, alt, shift } = self.held;
        let digit = self.key.len() == 1 && self.key.as_bytes()[0].is_ascii_digit();
        match (ctrl, alt) {
            (true, true) => true,
            (true, false) if shift => false,
            (true, false) => !(digit || matches!(self.key.as_str(), "," | "=" | "+" | "-" | "Tab")),
            (false, true) => !digit,
            (false, false) => self.key != "F11",
        }
    }
    /// As a person reads it: `Ctrl+Shift+↑`, on a Mac `⌘⇧↑`.
    fn name(&self) -> String {
        let mac = cfg!(target_os = "macos");
        let Held { ctrl, alt, shift } = self.held;
        let mut name = String::new();
        for (_, long, short) in [
            (ctrl, "Ctrl+", "⌘"),
            (alt, "Alt+", "⌥"),
            (shift, "Shift+", "⇧"),
        ]
        .iter()
        .filter(|one| one.0)
        {
            name.push_str(if mac { short } else { long });
        }
        name.push_str(match self.key.as_str() {
            "ArrowLeft" => "←",
            "ArrowRight" => "→",
            "ArrowUp" => "↑",
            "ArrowDown" => "↓",
            "PageUp" => "Page Up",
            "PageDown" => "Page Down",
            key => key,
        });
        name
    }
}
/// As it is kept.
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Held { ctrl, alt, shift } = self.held;
        for (on, name) in [(ctrl, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+")] {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(&self.key)
    }
}

/// The keys a person chose, by what they do. What is not here has its own.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Keys(Vec<(&'static str, Vec<Chord>)>);
impl Keys {
    const PREFERENCE: &str = "keys";
    pub fn load(b: &dyn Backend) -> Self {
        Self::read(&b.preference(Self::PREFERENCE).unwrap_or_default())
    }
    /// One line: `close Ctrl+Q⇥back`, each with its keys, which may be none. What is not understood is as if it were not
    /// there.
    fn read(line: &str) -> Self {
        let one = |entry: &str| {
            let mut words = entry.split(' ');
            let id = words.next()?;
            let known = SHORTCUTS.iter().find(|one| one.id == id)?;
            Some((known.id, words.filter_map(Chord::parse).collect()))
        };
        Self(line.split('\t').filter_map(one).collect())
    }
    fn line(&self) -> String {
        let one = |(id, keys): &(&str, Vec<Chord>)| {
            let keys = keys.iter().map(|key| format!(" {key}")).collect::<String>();
            format!("{id}{keys}")
        };
        self.0.iter().map(one).collect::<Vec<_>>().join("\t")
    }
    fn chosen(&self, id: &str) -> Option<&Vec<Chord>> {
        self.0
            .iter()
            .find(|(one, _)| *one == id)
            .map(|(_, keys)| keys)
    }
    /// The keys of `shortcut`: those chosen for it, or its own but for one that was given to another.
    fn of(&self, shortcut: &Shortcut) -> Vec<Chord> {
        if let Some(chosen) = self.chosen(shortcut.id) {
            return chosen.clone();
        }
        let given = |key: &Chord| self.0.iter().any(|(_, keys)| keys.contains(key));
        let own = shortcut.keys.iter().filter_map(|key| Chord::parse(key));
        own.filter(|key| !given(key)).collect()
    }
    fn holder(&self, key: &Chord) -> Option<&'static Shortcut> {
        SHORTCUTS.iter().find(|one| self.of(one).contains(key))
    }
    /// The same with `keys` for this one, or with its own again.
    fn with(&self, id: &'static str, keys: Option<Vec<Chord>>) -> Self {
        let mut next = self.clone();
        next.0.retain(|(one, _)| *one != id);
        next.0.extend(keys.map(|keys| (id, keys)));
        next
    }
}

impl App {
    fn show(&mut self, page: Page) {
        // Also what lies over the page gives way.
        (self.overlay, self.confirm) = (false, None);
        self.apply(Action::Nav(page));
    }
    /// Where something is looked for on the page that is shown, or else among the settings.
    fn search(&mut self) {
        if self.page == Page::Console && self.console_log {
            return self.apply(Action::Edit(Field::LogSearch, self.log_query.clone()));
        }
        if self.page != Page::Computer {
            self.show(Page::Computer);
        }
        self.apply(Action::Edit(Field::Settings, self.sought.clone()));
    }
    /// One step larger or smaller, or as it is made: the terminal where one is shown, and everything elsewhere.
    fn resize(&mut self, steps: i16) {
        let axis = match self.page {
            Page::Terminal => scale::Axis::Terminal,
            _ => scale::Axis::Interface,
        };
        match steps {
            0 => self.reset_size(axis),
            _ => self.step_size(axis, steps),
        }
    }
    /// Does what this stroke is for in the window. What it is not for goes on, to the terminal or a field.
    pub fn shortcut(&mut self, stroke: &Keystroke<'_>) -> bool {
        if self.rekeying.is_some() {
            return self.rekey(stroke);
        }
        let Some(key) = Chord::of(stroke) else {
            return false;
        };
        // A question is answered before anything else is done.
        if self.confirm.is_some()
            || self.field.is_some() && key.is_of_a_field()
            || self.live_hears() && key.is_of_the_shell()
        {
            return false;
        }
        let Some(found) = self.keys.holder(&key).filter(|found| found.is_there(self)) else {
            return false;
        };
        if !stroke.repeat {
            (found.does)(self);
        }
        true
    }
    /// The stroke is the new key of what was asked for on the page.
    fn rekey(&mut self, stroke: &Keystroke<'_>) -> bool {
        let (Some(id), Some(key)) = (self.rekeying, Chord::of(stroke)) else {
            return false;
        };
        // The key that chose the line may still be down.
        if stroke.repeat {
            return true;
        }
        let bare = key.held == Held::default();
        let keys = match stroke.key {
            KeyValue::Named(NamedKey::Escape) if bare => {
                self.rekeying = None;
                return true;
            }
            KeyValue::Named(NamedKey::Backspace) if bare => vec![],
            _ => {
                let kept = OF_THE_TERMINAL
                    .iter()
                    .find(|(_, own)| Chord::parse(own).as_ref() == Some(&key));
                let other = self.keys.holder(&key).filter(|other| other.id != id);
                if let Some(does) = other
                    .map(|other| other.title)
                    .or(kept.map(|(title, _)| *title))
                {
                    let does = Sentence::titled(does);
                    let why = t!(
                        "{key} already does something: {does}",
                        key = key.name(),
                        does = does
                    );
                    self.notices.post(why, Kind::Error);
                    return true;
                }
                vec![key]
            }
        };
        self.keep_keys(self.keys.with(id, Some(keys)));
        true
    }
    fn keep_keys(&mut self, keys: Keys) {
        self.rekeying = None;
        match self.backend.set_preference(Keys::PREFERENCE, &keys.line()) {
            Ok(()) => self.keys = keys,
            Err(why) => self.notices.post(why, Kind::Error),
        }
    }
    /// Its own keys again, for this one or for all of them.
    pub fn own_keys(&mut self, id: Option<&'static str>) {
        self.keep_keys(id.map_or_else(Keys::default, |id| self.keys.with(id, None)));
    }
}

impl Ui<'_> {
    /// The way to them, among the settings.
    pub fn keyboard(&mut self) {
        self.section(t!("Keyboard"));
        self.group([(t!("Shortcuts  ›"), Action::Nav(Page::Shortcuts), false)]);
    }
    pub fn shortcuts(&mut self) {
        self.heading(t!("Keyboard"), t!("Shortcuts"));
        self.text(t!("Press a line, and then the key it is to have. Backspace leaves it without one, and Escape as it was."));
        let all = self.area;
        let top = self.y;
        let wide = all.w >= 650.;
        let [left, right] = if wide { all.columns(26.) } else { [all, all] };
        self.area = left;
        self.shortcuts_of(Group::Pages, t!("Pages"));
        let end = self.y;
        self.area = right;
        self.y = if wide { top } else { end };
        self.shortcuts_of(Group::Window, t!("Window"));
        self.section(t!("In a terminal"));
        for (title, key) in OF_THE_TERMINAL {
            let key = Chord::parse(key).map(|key| key.name()).unwrap_or_default();
            self.key_line(Sentence::titled(title), key, None);
        }
        self.text(t!("While a terminal has the keyboard, what a shell can hear goes there: Ctrl with a letter, for one."));
        self.area = all;
        self.y = self.y.max(end);
        if !self.app.keys.0.is_empty() {
            let all = Action::OwnKeys(None).confirm(t!("Give every shortcut its own key again?"));
            self.group([(t!("Every key as it was"), all, false)]);
        }
    }
    fn shortcuts_of(&mut self, group: Group, title: Sentence) {
        self.section(title);
        let app = self.app;
        let there = |one: &&Shortcut| one.group == group && one.is_there(app);
        for one in SHORTCUTS.iter().filter(there) {
            let keys = app
                .keys
                .of(one)
                .iter()
                .map(Chord::name)
                .collect::<Vec<_>>()
                .join("   ");
            self.key_line(Sentence::titled(one.title), keys, Some(one.id));
        }
    }
    /// What a key does, and the key. With an `id` it can be given another.
    fn key_line(&mut self, title: Sentence, keys: String, id: Option<&'static str>) {
        let p = self.p;
        let line = self.row(46.).inset(0., 2.);
        let waits = id.is_some() && self.app.rekeying == id;
        let changed = id.filter(|id| self.app.keys.chosen(id).is_some());
        if let Some(id) = id {
            self.surface(
                line,
                Action::Rekey(id),
                if waits { p.selected } else { p.card },
            );
        }
        let end = if changed.is_some() { 48. } else { 14. };
        let room = line.at(14., 0., line.w - 14. - end, line.h);
        self.label(room.at(0., 0., room.w * 0.55, room.h), title, 14., p.ink);
        let (keys, ink) = match (waits, keys.is_empty()) {
            (true, _) => (self.say(t!("Press a key…")), p.gold),
            (_, true) => (self.say(t!("None")), p.muted),
            _ => (keys, if id.is_some() { p.gold } else { p.muted }),
        };
        xen::Label::new(&keys, 13., ink)
            .align(xen::Align::End)
            .shrink_to_fit(10.)
            .paint(self.s, room.at(room.w * 0.55, 0., room.w * 0.45, room.h));
        if let Some(id) = changed {
            let own = line.at(line.w - 42., 0., 40., line.h);
            self.surface(own, Action::OwnKeys(Some(id)), p.card);
            self.icon(own, "\u{f0e2}", p.muted);
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_os = "macos"))]
    use super::super::tests::{PhoneFixture, frame};
    use super::*;
    use xen::{KeyCode, Modifiers};

    const CTRL: Modifiers = Modifiers::CONTROL;
    const ALT: Modifiers = Modifiers::ALT;
    const SHIFT: Modifiers = Modifiers::SHIFT;

    fn sign(sign: &str, held: Modifiers) -> Keystroke<'_> {
        Keystroke::new(KeyValue::Character(sign)).modifiers(held)
    }
    fn named(name: NamedKey, held: Modifiers) -> Keystroke<'static> {
        Keystroke::new(KeyValue::Named(name)).modifiers(held)
    }
    /// Presses what stands somewhere on the page.
    #[cfg(not(target_os = "macos"))]
    fn press(app: &mut App, action: Action) {
        frame(app, 4000.);
        let found = app.actions.current.iter().find(|(_, one)| *one == action);
        let id = found.expect("it stands on the page").0;
        app.event(id, UiEvent::Press);
    }
    #[cfg(not(target_os = "macos"))]
    fn app() -> App {
        App::new(Arc::new(PhoneFixture::default()), None).unwrap()
    }

    #[test]
    fn every_key_of_the_list_is_read_as_it_is_written_and_does_one_thing() {
        let mut seen = std::collections::HashSet::new();
        let own = SHORTCUTS.iter().flat_map(|one| one.keys).copied();
        for key in own.chain(OF_THE_TERMINAL.iter().map(|(_, key)| *key)) {
            let read = Chord::parse(key).map(|key| key.to_string());
            assert_eq!(read.as_deref(), Some(key));
            assert!(seen.insert(key), "{key} does two things");
        }
        let ids: std::collections::HashSet<_> = SHORTCUTS.iter().map(|one| one.id).collect();
        assert_eq!(ids.len(), SHORTCUTS.len());
        for wrong in ["", "Ctrl", "Ctrl+Ctrl+A", "Strg+A", "Shift", "Ctrl+Alt"] {
            assert_eq!(Chord::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_key_is_the_same_on_every_layout() {
        let of = |stroke: Keystroke<'_>| {
            Chord::of(&stroke)
                .map(|key| key.to_string())
                .unwrap_or_default()
        };
        if cfg!(target_os = "macos") {
            return;
        }
        assert_eq!(of(sign("f", CTRL)), "Ctrl+F");
        assert_eq!(of(sign("F", CTRL | SHIFT)), "Ctrl+Shift+F");
        assert_eq!(
            of(sign("&", ALT).code(KeyCode::Digit1)),
            "Alt+1",
            "a French keyboard"
        );
        assert_eq!(
            of(sign("\u{441}", CTRL).code(KeyCode::KeyC)),
            "Ctrl+C",
            "a Cyrillic one"
        );
        assert_eq!(
            of(sign("+", CTRL | SHIFT)),
            "Ctrl++",
            "the sign says that Shift is held"
        );
        assert_eq!(of(sign(" ", CTRL)), "Ctrl+Space");
        assert_eq!(of(named(NamedKey::Shift, SHIFT)), "");
        assert_eq!(of(sign("l", Modifiers::META)), "", "the system's");
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn a_terminal_gets_what_a_shell_can_hear_and_the_window_the_rest() {
        let mut app = app();
        app.go(Page::Terminal);
        let (live, mut io) = live::Live::new(None, (20, 40));
        app.live = Some(live);
        let typed = |io: &mut crate::desktop::TerminalIo| match io.keys.try_recv() {
            Ok(athena_api::shell::Keys::Typed(bytes)) => Some(bytes),
            _ => None,
        };
        let before = app.sizes;
        assert!(app.key(&sign("w", CTRL)));
        assert_eq!(
            typed(&mut io),
            Some(vec![23]),
            "a word is deleted, no window closed"
        );
        assert!(app.key(&sign("f", CTRL)));
        assert_eq!(typed(&mut io), Some(vec![6]));
        assert!(app.key(&named(NamedKey::F1, Modifiers::default())));
        assert_eq!(typed(&mut io), Some(b"\x1bOP".to_vec()));
        assert!(app.window_command.is_none() && app.page == Page::Terminal);
        // What a shell cannot hear, or what every terminal window keeps.
        app.keys = Keys::read("menu Ctrl+Shift+M");
        assert!(app.key(&sign("-", CTRL)));
        assert_ne!(app.sizes, before);
        assert_eq!(typed(&mut io), None);
        assert!(app.key(&sign("2", ALT).code(KeyCode::Digit2)));
        assert_eq!((typed(&mut io), app.page), (None, Page::Terminal));
        assert!(app.key(&sign("W", CTRL | SHIFT)));
        assert_eq!(app.window_command, Some(WindowCommand::Close));
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn a_letter_goes_to_the_field_that_is_written_in_and_a_question_is_answered_first() {
        let mut app = app();
        app.keys = Keys::read("computer D");
        app.go(Page::Access);
        app.apply(Action::Edit(Field::Search, String::new()));
        assert!(!app.key(&sign("d", Modifiers::default())), "it is typed");
        app.field = None;
        app.confirm = Some((t!("Sure?"), Action::Fold));
        assert!(!app.key(&sign("d", Modifiers::default())));
        app.confirm = None;
        assert!(app.key(&sign("d", Modifiers::default())));
        assert_eq!(app.page, Page::Computer);
        // Held down, it does nothing again.
        app.go(Page::Access);
        assert!(app.key(&sign("d", Modifiers::default()).repeat(true)));
        assert_eq!(app.page, Page::Access);
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn a_line_waits_for_its_new_key_and_refuses_one_that_is_taken() {
        let mut app = app();
        let close = SHORTCUTS.iter().find(|one| one.id == "close").unwrap();
        app.go(Page::Shortcuts);
        press(&mut app, Action::Rekey("close"));
        assert!(app.key(&sign("f", CTRL)), "it is the search's");
        assert_eq!((app.rekeying, app.keys.0.len()), (Some("close"), 0));
        assert!(
            app.key(&sign("C", CTRL | SHIFT)),
            "the terminal copies with it"
        );
        assert_eq!(app.rekeying, Some("close"));
        assert!(app.key(&sign("q", CTRL)));
        assert_eq!(app.rekeying, None);
        assert_eq!(app.keys.line(), "close Ctrl+Q");
        assert_eq!(
            app.window_command, None,
            "the stroke that chose it did nothing else"
        );
        assert!(app.key(&sign("q", CTRL)) && app.window_command.take().is_some());
        assert!(!app.key(&sign("w", CTRL)), "it has the one that was chosen");
        // What was free by that can be another's, and stays that one's when this is as it was.
        app.keys = app
            .keys
            .with("search", Chord::parse("Ctrl+W").map(|key| vec![key]));
        press(&mut app, Action::OwnKeys(Some("close")));
        let names = |app: &App| {
            app.keys
                .of(close)
                .iter()
                .map(Chord::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&app), ["Ctrl+Shift+W"]);
        press(&mut app, Action::Rekey("close"));
        assert!(app.key(&named(NamedKey::Backspace, Modifiers::default())));
        assert!(names(&app).is_empty());
        assert_eq!(Keys::read(&app.keys.line()), app.keys, "as it is kept");
        press(&mut app, Action::Rekey("close"));
        assert!(app.key(&named(NamedKey::Escape, Modifiers::default())));
        assert_eq!((app.rekeying, app.page), (None, Page::Shortcuts));
        frame(&mut app, 810.);
    }

    #[test]
    fn what_is_kept_and_not_understood_is_as_if_it_were_not_there() {
        let keys = Keys::read("gone Ctrl+Q\tclose Ctrl+Q Strg+X\t\tback");
        assert_eq!(keys.line(), "close Ctrl+Q\tback");
        assert_eq!(Keys::read(""), Keys::default());
    }
}
