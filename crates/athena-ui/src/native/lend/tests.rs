//! Athena and another application of the same person, in one process and through a real channel. The shell is the test.
use super::*;
use crate::desktop::{ConsoleItem, DevicePresence, RunItem, TerminalIo};
use athena_api::shell::Keys;
use std::{collections::HashMap, path::Path, sync::atomic::AtomicUsize};
use xen::{Headless, KeyValue, Keystroke, Modifiers, NamedKey};
use xen_lend::{Borrower, Ended, InMemory, Meeting, Pairing, Standing, View, wire::Reason};

/// This computer: what the person chose, and the shells that were opened.
struct Desk {
    chosen: Mutex<HashMap<String, String>>,
    shells: Mutex<Vec<TerminalIo>>,
    changes: tokio::sync::watch::Sender<u64>,
    devices: Mutex<Vec<PhoneItem>>,
    /// How often it was asked for them.
    asked: AtomicUsize,
    /// What was asked of other devices: their shells, and the way to a phone.
    went: Mutex<Vec<String>>,
}
impl Desk {
    /// Other devices of the person: their keys, how the way to each is, and whether it is a computer.
    fn has(&self, devices: &[(&str, PhoneLink, bool)]) {
        let item = |(key, link, computer): &(&str, PhoneLink, bool)| PhoneItem {
            key: (*key).to_owned(),
            name: format!("The {key}"),
            face: None,
            link: link.clone(),
            seen: t!("never reached"),
            target: false,
            paired: *key != "stranger",
            presence: Some(DevicePresence::Online),
            pairing: None,
            here: true,
            computer: *computer,
        };
        *self.devices.lock().unwrap() = devices.iter().map(item).collect();
        self.changes.send_modify(|n| *n += 1);
    }
    fn went(&self) -> Vec<String> {
        std::mem::take(&mut self.went.lock().unwrap())
    }
}
impl DesktopBackend for Desk {
    fn observe(&self, feed: Feed) {
        assert_eq!(feed, Feed::Devices);
        self.asked.fetch_add(1, Ordering::Relaxed);
        self.changes.send_modify(|n| *n += 1);
    }
    fn phones(&self) -> Vec<PhoneItem> {
        self.devices.lock().unwrap().clone()
    }
    fn connect(&self, key: &str) {
        self.went.lock().unwrap().push(format!("way to {key}"));
    }
    fn terminal(&self, key: &str, serial: &str, io: TerminalIo) -> bool {
        self.went.lock().unwrap().push(format!("{key}:{serial}"));
        self.own_terminal(io)
    }
    fn profile_face(&self) -> Option<Face> {
        None
    }
    fn own_terminal(&self, io: TerminalIo) -> bool {
        self.shells.lock().unwrap().push(io);
        true
    }
    fn preference(&self, name: &str) -> Option<String> {
        self.chosen.lock().unwrap().get(name).cloned()
    }
    fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changes.subscribe()
    }
    fn appearance(&self) -> Appearance {
        Default::default()
    }
    fn accent(&self) -> Accent {
        Default::default()
    }
    // Nothing else of this computer is any business of a terminal in another application.
    fn identity(&self) -> String {
        unreachable!()
    }
    fn set_appearance(&self, _: Appearance) -> Result<(), Sentence> {
        unreachable!()
    }
    fn set_accent(&self, _: Accent) -> Result<(), Sentence> {
        unreachable!()
    }
    fn set_preference(&self, _: &str, _: &str) -> Result<(), Sentence> {
        unreachable!()
    }
    fn open_url(&self, _: &str) -> Result<(), Sentence> {
        unreachable!()
    }
    fn profile_name(&self) -> String {
        unreachable!()
    }
    fn set_profile_name(&self, _: &str) -> Result<(), Sentence> {
        unreachable!()
    }
    fn choose_profile_picture(&self) {
        unreachable!()
    }
    fn clear_profile_picture(&self) -> Result<(), Sentence> {
        unreachable!()
    }
    fn reset_identity(&self) -> Result<(), Sentence> {
        unreachable!()
    }
    fn add_phone(&self, _: &str) -> Result<(), Sentence> {
        unreachable!()
    }
    fn disconnect(&self, _: &str) {
        unreachable!()
    }
    fn pair(&self, _: &str) {
        unreachable!()
    }
    fn answer_pairing(&self, _: &str, _: Option<Vec<u8>>) {
        unreachable!()
    }
    fn forget(&self, _: &str) -> Result<(), Sentence> {
        unreachable!()
    }
    fn rename(&self, _: &str, _: &str) -> Result<(), Sentence> {
        unreachable!()
    }
    fn choose_phone_picture(&self, _: &str) {
        unreachable!()
    }
    fn clear_phone_picture(&self, _: &str) -> Result<(), Sentence> {
        unreachable!()
    }
    fn set_target(&self, _: &str) {
        unreachable!()
    }
    fn run(&self, _: &str, _: &str) -> Result<(), Sentence> {
        unreachable!()
    }
    fn stop_run(&self, _: u64) {
        unreachable!()
    }
    fn runs(&self) -> Vec<RunItem> {
        unreachable!()
    }
    fn clear_runs(&self) {
        unreachable!()
    }
    fn console(&self) -> Vec<ConsoleItem> {
        unreachable!()
    }
    fn clear_console(&self) {
        unreachable!()
    }
    fn logcat(&self) -> Option<String> {
        unreachable!()
    }
    fn set_logcat(&self, _: Option<String>) -> Result<(), Sentence> {
        unreachable!()
    }
    fn log(&self) -> Vec<ConsoleItem> {
        unreachable!()
    }
    fn clear_log(&self) {
        unreachable!()
    }
}

/// Another application, which knows nothing of terminals: all there is in its window is a view of somebody else, or two
/// of them beside each other, each in a window of its own inside that one.
struct Host {
    borrower: Borrower,
    pairing: Option<Pairing>,
    view: Option<View<Shown>>,
    second: Option<View<Shown>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    First,
    Second,
}
impl Render for Host {
    type Action = Shown;
    fn mounted(&mut self, redraw: Redraw) {
        self.borrower.mounted(redraw);
    }
    fn woken(&mut self) -> Changed<Shown> {
        let mut news = self.pairing.as_mut().is_some_and(Pairing::woken);
        for view in [&mut self.view, &mut self.second].into_iter().flatten() {
            news |= view.news();
        }
        if news { Changed::All } else { Changed::Nothing }
    }
    fn windows(&self, windows: &mut Windows<Shown>) {
        if self.second.is_some() {
            windows.inside(Shown::First);
            windows.inside(Shown::Second);
        }
    }
    fn content(&mut self, window: Option<Shown>) -> Option<&mut dyn Render<Action = Shown>> {
        let view = match window {
            None if self.second.is_some() => return None,
            None | Some(Shown::First) => &mut self.view,
            Some(Shown::Second) => &mut self.second,
        };
        Some(view.as_mut()? as _)
    }
    fn render(&mut self, s: &mut Scene<Shown>, r: Rect) -> Option<Duration> {
        if self.second.is_some() {
            let half = r.w / 2.;
            s.window(Shown::First, Rect::new(0., 0., half, r.h));
            s.window(Shown::Second, Rect::new(half, 0., half, r.h));
        }
        None
    }
}

/// What the system would tell of the shell: the test says where it is and whether it reads a line.
#[derive(Default)]
struct Sits {
    place: Mutex<PathBuf>,
    busy: AtomicBool,
}
impl crate::desktop::Shell for Sits {
    fn folder(&self, _: &[&Path]) -> Option<PathBuf> {
        Some(self.place.lock().unwrap().clone())
    }
    fn reads(&self) -> bool {
        !self.busy.load(Ordering::Relaxed)
    }
    fn way_to(&self, folder: &Path) -> Option<String> {
        Some(format!("go {}", folder.display()))
    }
    fn names(&self, files: &[PathBuf]) -> Option<String> {
        let names = files.iter().map(|file| file.to_str().unwrap());
        Some(names.collect::<Vec<_>>().join("+"))
    }
}

struct Both {
    lend: Headless<Lend>,
    host: Headless<Host>,
    desk: Arc<Desk>,
    _place: tempfile::TempDir,
}

fn friends(id: &str, name: &str) -> Friends {
    let own = Introduction {
        id: Id::new(id).unwrap(),
        name: Name::new(name).unwrap(),
    };
    Friends::open(own, InMemory::default()).unwrap()
}

impl Both {
    /// Two that never met.
    fn new() -> Self {
        // Two applications meet only where nobody else can go.
        use std::os::unix::fs::PermissionsExt;
        let private = std::fs::Permissions::from_mode(0o700);
        let place = (tempfile::Builder::new().permissions(private))
            .tempdir()
            .unwrap();
        let desk = Arc::new(Desk {
            chosen: Default::default(),
            shells: Default::default(),
            changes: tokio::sync::watch::channel(0).0,
            devices: Default::default(),
            asked: Default::default(),
            went: Default::default(),
        });
        let app = App::new(
            Arc::new(crate::desktop::Bridge::new(desk.clone())),
            Some(desk.clone()),
        );
        let lender = Lender::new(friends(ID, "Athena")).at(place.path());
        let lend = Headless::without_window(Lend::new(app.unwrap(), lender));
        let host = Host {
            borrower: Borrower::new(friends("dev.example.host", "Host")).at(place.path()),
            pairing: None,
            view: None,
            second: None,
        };
        let mut both = Self {
            lend,
            host: Headless::new(host, 640, 400),
            desk,
            _place: place,
        };
        both.host.focus(true);
        both.settle();
        both
    }

    /// Two that the person paired, in the windows of both.
    fn paired() -> Self {
        let mut both = Self::new();
        both.told(|told| told.show());
        both.press(Action::Lent(Press::Pair(true)));
        let host = both.host.app_mut();
        let id = Id::new(ID).unwrap();
        host.pairing = Some(host.borrower.pair(&id, Duration::from_secs(10)));
        let there = both.wait(|_, host| match host.pairing.as_ref()?.meeting() {
            Meeting::Meets(stranger) => Some(stranger),
            _ => None,
        });
        both.until(|lend, _| lend.panel.stranger.is_some());
        both.settle();
        assert!(both.says(&there.digits.to_string()), "{}", both.words());
        both.press(Action::Lent(Press::Same(there.digits, true)));
        both.host.app_mut().pairing.as_mut().unwrap().agree(true);
        both.until(|lend, _| lend.lender.friends().all().len() == 1);
        both.settle();
        both
    }

    /// The other application asks for a terminal, and the person is asked here.
    fn asks(&mut self, about: Topic) -> LoanId {
        let host = self.host.app_mut();
        let id = Id::new(ID).unwrap();
        host.view = Some(host.borrower.ask(&id, VIEW, about, Shown::First));
        self.host.frame();
        self.wait(|lend, _| lend.panel.questions.front().map(|one| one.loan))
    }

    /// The other application has a terminal, with a shell in it.
    fn lent() -> Self {
        let mut both = Self::paired();
        let loan = both.asks(Topic::Nothing);
        both.settle();
        both.press(Action::Lent(Press::Lend(loan, Lasts::Once)));
        both.until(|_, host| host.view.as_ref().unwrap().standing() == &Standing::Shows);
        both.begin();
        both
    }

    /// The place of every terminal stays as large as it is, and the shells begin.
    fn begin(&mut self) {
        self.settle();
        for window in self.lent_windows() {
            assert!(self.lend.turn_to(Some(window)));
            self.lend.advance(STEADY);
            self.settle();
        }
    }

    /// The shell, which reads its first line in this folder.
    fn sits(&mut self, place: &str) -> Arc<Sits> {
        let sits = Arc::new(Sits::default());
        *sits.place.lock().unwrap() = place.into();
        let begun = self.shell(|io| std::mem::replace(&mut io.begun, Box::new(|_| {})));
        begun(sits.clone());
        self.says_it(b"\x1b[?2004h$ ");
        self.typed();
        sits
    }

    /// The shell writes this.
    fn says_it(&mut self, text: &[u8]) {
        self.shell(|io| (io.output)(text));
        self.settle();
    }

    /// The person goes on to this folder in the other application.
    fn turns(&mut self, folder: &str) {
        let view = self.host.app_mut().view.as_mut().unwrap();
        assert!(view.turn(&Topic::Folder(folder.into())));
        self.settle();
    }

    /// What the other application knows the terminal to be about.
    fn about(&self) -> Topic {
        self.host.app().view.as_ref().unwrap().about().clone()
    }

    fn told(&mut self, tell: impl FnOnce(&Told)) {
        let app = self.lend.app();
        tell(&Told {
            orders: app.orders.clone(),
            redraw: app.app.redraw.clone().unwrap(),
        });
        self.settle();
    }

    fn turn(&mut self) {
        if self.lend.needs_frame() {
            self.lend.frame();
        }
        // `Headless` composes what is due in the window at hand, and in no other that is lent.
        if self.lend.needs_frame() {
            let at = self.lend.app().at;
            for window in self.lent_windows() {
                if self.lend.turn_to(Some(window)) {
                    self.lend.frame();
                }
            }
            self.lend.turn_to(at);
        }
        if self.host.needs_frame() {
            self.host.frame();
        }
    }

    #[track_caller]
    fn wait<R>(&mut self, mut found: impl FnMut(&Lend, &Host) -> Option<R>) -> R {
        let late = Instant::now() + Duration::from_secs(20);
        loop {
            self.turn();
            if let Some(found) = found(self.lend.app(), self.host.app()) {
                return found;
            }
            assert!(
                Instant::now() < late,
                "it never came: {:?}",
                self.host.app().view.as_ref().map(View::standing)
            );
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    #[track_caller]
    fn until(&mut self, mut it_is: impl FnMut(&Lend, &Host) -> bool) {
        self.wait(|lend, host| it_is(lend, host).then_some(()));
    }

    /// Goes on until nothing is under way any more.
    #[track_caller]
    fn settle(&mut self) {
        let late = Instant::now() + Duration::from_secs(20);
        // Counted in turns and not in time: where the machine has much to do, the threads between the two get theirs as late
        // as this one does.
        let mut quiet = 0;
        while quiet < 200 {
            assert!(
                Instant::now() < late,
                "it never rests: lender {}, host {}, {:?}, {:?}",
                self.lend.needs_frame(),
                self.host.needs_frame(),
                self.lend.windows(),
                self.host.app().view.as_ref().map(View::standing)
            );
            let busy = self.lend.needs_frame() || self.host.needs_frame();
            quiet = if busy { 0 } else { quiet + 1 };
            self.turn();
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn lent_windows(&self) -> Vec<u64> {
        let lent = self.lend.app().lent.iter();
        lent.map(|one| one.window).collect()
    }
    fn panel(&self) -> u64 {
        self.lend.app().panel.window
    }
    fn panel_is_seen(&self) -> bool {
        self.lend.windows().contains(&(self.panel(), true))
    }

    /// What is written in the panel.
    fn words(&mut self) -> String {
        assert!(self.lend.turn_to(Some(self.panel())));
        self.lend.scene().text.clone()
    }
    fn says(&mut self, words: &str) -> bool {
        self.words().contains(words)
    }

    /// Presses what does `action` in the panel, where it is.
    #[track_caller]
    fn press(&mut self, action: Action) {
        assert!(self.lend.turn_to(Some(self.panel())) && self.panel_is_seen());
        self.look();
        let ids = offered(&self.lend.app().panel.actions, &action);
        self.click(&ids);
    }

    /// Presses what does `action` in the window of the terminal.
    #[track_caller]
    fn press_there(&mut self, action: &Action) {
        let ids = offered(&self.there().actions, action);
        self.click(&ids);
    }

    /// The terminal, whose window is at hand from now on.
    #[track_caller]
    fn there(&mut self) -> &Lent {
        let window = self.lend.app().lent[0].window;
        assert!(self.lend.turn_to(Some(window)));
        &self.lend.app().lent[0]
    }

    /// Whether that is written in its window.
    #[track_caller]
    fn says_there(&mut self, words: &str) -> bool {
        self.there();
        self.lend.scene().text.contains(words)
    }

    /// The person takes in what is asked.
    fn look(&mut self) {
        self.lend.advance(LOOK);
        self.settle();
    }

    /// Presses the first place at hand that has one of these targets.
    #[track_caller]
    fn click(&mut self, ids: &[u64]) {
        let scene = self.lend.scene();
        let mut places =
            (0..200).flat_map(|y| (0..200).map(move |x| (x as f32 * 4., y as f32 * 4.)));
        let place = places.find(|(x, y)| scene.target(*x, *y).is_some_and(|id| ids.contains(&id)));
        let (x, y) = place.expect("something that can be pressed");
        self.lend.click(x, y);
        self.settle();
    }

    fn shell<R>(&self, with: impl FnOnce(&mut TerminalIo) -> R) -> R {
        with(self.desk.shells.lock().unwrap().last_mut().unwrap())
    }

    /// What reached the shell since it was looked at last, but for the size.
    fn typed(&self) -> String {
        self.shell(typed_into)
    }

    fn standing(&self) -> Standing {
        self.host.app().view.as_ref().unwrap().standing().clone()
    }
}

fn typed_into(shell: &mut TerminalIo) -> String {
    let mut typed = Vec::new();
    while let Ok(keys) = shell.keys.try_recv() {
        if let Keys::Typed(bytes) = keys {
            typed.extend(bytes);
        }
    }
    String::from_utf8(typed).unwrap()
}

/// The targets that do `action`: a key and a button may do the same.
fn offered(actions: &Actions, action: &Action) -> Vec<u64> {
    let same = actions.current.iter().filter(|(_, one)| one == action);
    same.map(|(id, _)| *id).collect()
}

fn stroke(key: KeyValue<'_>, modifiers: Modifiers) -> Keystroke<'_> {
    Keystroke::new(key).modifiers(modifiers)
}

#[test]
fn an_application_that_was_paired_gets_a_shell_in_its_folder_and_types_into_it() {
    let mut both = Both::paired();
    let folder = tempfile::tempdir().unwrap();
    both.told(|_| {});
    both.lend.turn_to(Some(both.panel()));
    assert!(both.says("Host"), "{}", both.words());
    // The person looks elsewhere. The question brings the panel back.
    both.lend.close();
    both.settle();
    assert!(!both.panel_is_seen());
    let loan = both.asks(Topic::Folder(folder.path().to_owned()));
    both.settle();
    assert!(both.panel_is_seen());
    // Whoever was pressing something else as it came up said nothing.
    assert!(both.lend.turn_to(Some(both.panel())));
    let once = Action::Lent(Press::Lend(loan, Lasts::Once));
    assert!(offered(&both.lend.app().panel.actions, &once).is_empty());
    assert_eq!(both.standing(), Standing::Asks);
    assert!(both.desk.shells.lock().unwrap().is_empty());
    both.press(Action::Lent(Press::Lend(loan, Lasts::Once)));
    both.until(|_, host| host.view.as_ref().unwrap().standing() == &Standing::Shows);
    both.settle();
    assert!(!both.panel_is_seen());
    // Its place may still slide open. A shell begins once that has the size it stays with.
    assert!(both.desk.shells.lock().unwrap().is_empty());
    both.begin();

    let (asked, size) = both.shell(|io| (io.folder.clone(), io.size));
    assert_eq!(asked.as_deref(), Some(folder.path()));
    // It begins as large as its place over there, and is not told of another size.
    assert!(size.0 > 10 && size.1 > 40, "{size:?}");
    assert!(both.shell(|io| io.keys.try_recv().is_err()));
    assert_eq!(both.host.app().view.as_ref().unwrap().title(), "Terminal");

    both.shell(|io| (io.output)(b"\x1b]2;build\x07$ "));
    both.settle();
    let before = both.host.pixels().to_vec();
    both.shell(|io| (io.output)(b"hello"));
    both.settle();
    both.host.frame();
    assert!(
        before != both.host.pixels(),
        "what the shell writes is seen"
    );

    both.host.click(300., 200.);
    both.settle();
    both.host
        .key(stroke(KeyValue::Character("l"), Modifiers::default()));
    both.host.key(stroke(
        KeyValue::Named(NamedKey::Enter),
        Modifiers::default(),
    ));
    both.host
        .key(stroke(KeyValue::Character("c"), Modifiers::CONTROL));
    both.settle();
    assert_eq!(both.typed(), "l\r\x03");
    assert_eq!(both.host.app().view.as_ref().unwrap().title(), "build");

    // What is on the clipboard over there comes in one piece. The two share a thread here, which has the clipboard of the
    // window at hand: one on the desktop.
    both.told(|told| told.show());
    assert!(both.lend.turn_to(Some(both.panel())));
    xen::clipboard::write("two\nlines");
    both.says_it(b"\x1b[?2004h");
    let paste = Modifiers::CONTROL | Modifiers::SHIFT;
    both.host.key(stroke(KeyValue::Character("V"), paste));
    both.settle();
    assert_eq!(both.typed(), "\x1b[200~two\nlines\x1b[201~");
}

#[test]
fn what_the_mouse_marks_over_there_is_copied_and_pasted_with_the_middle_button() {
    use xen::PointerButton::{Middle, Primary};
    let mut both = Both::lent();
    // The two share a thread here, which has the clipboard of the window at hand: one on the desktop.
    both.told(|told| told.show());
    assert!(both.lend.turn_to(Some(both.panel())));
    both.says_it(b"first line\r\nsecond");
    // All in the first row, from its first letter to the right edge.
    assert!(both.host.button(Primary, true, 9., 16.));
    both.host.move_to(xen::Pointer::Mouse, 600., 16.);
    both.settle();
    both.host.button(Primary, false, 600., 16.);
    both.settle();
    let selected = xen::clipboard::read_primary();
    assert_eq!(selected.as_deref(), Some("first line"));
    let copy = Modifiers::CONTROL | Modifiers::SHIFT;
    both.host.key(stroke(KeyValue::Character("C"), copy));
    both.settle();
    assert_eq!(xen::clipboard::read().as_deref(), Some("first line"));
    assert_eq!(both.typed(), "", "marking is no business of the shell");

    both.host.button(Middle, true, 300., 100.);
    both.host.button(Middle, false, 300., 100.);
    both.settle();
    assert_eq!(both.typed(), "first line");
    // What was typed ends it: now everything is copied.
    both.host.key(stroke(KeyValue::Character("C"), copy));
    both.settle();
    let all = xen::clipboard::read();
    assert_eq!(all.as_deref(), Some("first line\nsecond"));

    // What went wrong lies over the terminal, and goes away with the mouse all the same.
    let window = both.lend.app().lent[0].window;
    both.lend.app_mut().say(Some(window), t!("It went wrong."));
    both.says_it(b"!");
    assert!(both.lend.turn_to(Some(window)));
    let words = |both: &Both| both.lend.scene().text.contains("went wrong");
    assert!(words(&both));
    both.lend.advance(Duration::from_secs(1));
    both.settle();
    both.host.click(603., 38.);
    both.settle();
    assert!(both.lend.turn_to(Some(window)));
    assert!(!words(&both));
}

#[test]
fn a_window_is_as_dark_as_the_system_until_it_says_otherwise() {
    let mut both = Both::lent();
    for dark in [Some(false), Some(true), None] {
        let mut state = WindowState::new((420., 330.), 1.);
        state.dark = dark;
        both.lend.window(state);
        assert_eq!(both.lend.app().app.backend.system_dark(), dark);
    }
}

#[test]
fn the_cursor_says_whether_the_keys_go_there() {
    let mut both = Both::lent();
    let seen = |both: &mut Both| {
        both.settle();
        both.says_it(b"\x1b[2J\x1b[H$ ");
        both.host.frame();
        both.host.pixels().to_vec()
    };
    // The window had the keyboard before the terminal was in it.
    let keyed = seen(&mut both);
    both.host.focus(false);
    let hollow = seen(&mut both);
    assert!(keyed != hollow);
    for _ in 0..2 {
        both.host.focus(false);
        both.host.focus(true);
        assert!(keyed == seen(&mut both));
        both.host.focus(false);
        assert!(hollow == seen(&mut both));
    }
}

#[test]
fn of_two_in_one_window_only_the_one_that_is_written_in_looks_so() {
    let mut both = Both::paired();
    // What stands inside a window is seen if that one is.
    both.host.window(WindowState::new((640., 400.), 1.));
    let host = both.host.app_mut();
    let id = Id::new(ID).unwrap();
    let ask = |shown| Some(host.borrower.ask(&id, VIEW, Topic::Nothing, shown));
    (host.view, host.second) = (ask(Shown::First), ask(Shown::Second));
    both.host.frame();
    for _ in 0..2 {
        let loan = both.wait(|lend, _| lend.panel.questions.front().map(|one| one.loan));
        both.settle();
        both.press(Action::Lent(Press::Lend(loan, Lasts::Once)));
    }
    both.until(|_, host| {
        let mut views = [&host.view, &host.second].into_iter().flatten();
        views.all(|view| view.standing() == &Standing::Shows)
    });
    both.begin();

    // The same is in both, so that they differ by the cursor alone.
    let halves = |both: &mut Both| {
        for shell in both.desk.shells.lock().unwrap().iter_mut() {
            (shell.output)(b"\x1b[2J\x1b[H$ ");
        }
        both.settle();
        both.host.frame();
        let (rows, _) = both.host.pixels().as_chunks::<640>();
        let (left, right): (Vec<_>, Vec<_>) = rows.iter().map(|row| row.split_at(320)).unzip();
        (left.concat(), right.concat())
    };
    let types = |both: &mut Both, key: &str| {
        both.host
            .key(stroke(KeyValue::Character(key), Modifiers::default()));
        both.settle();
        let mut shells = both.desk.shells.lock().unwrap();
        shells.iter_mut().map(typed_into).collect::<Vec<_>>()
    };
    both.host.click(160., 200.);
    let (keyed, hollow) = halves(&mut both);
    assert!(keyed != hollow);
    let first = types(&mut both, "l");
    assert_eq!(first.concat(), "l");
    both.host.click(480., 200.);
    assert!(halves(&mut both) == (hollow.clone(), keyed.clone()));
    let second = types(&mut both, "l");
    assert_eq!([&first[0], &first[1]], [&second[1], &second[0]]);

    both.host.focus(false);
    assert!(halves(&mut both) == (hollow.clone(), hollow.clone()));
    both.host.focus(true);
    assert!(halves(&mut both) == (hollow, keyed));
}

#[test]
fn leaving_the_shell_gives_the_place_back() {
    let mut both = Both::lent();
    let finish = both.shell(|io| std::mem::replace(&mut io.finish, Box::new(|_| {})));
    finish(Ok(Some(0)));
    let gone = Standing::Ended(Ended::Over(Reason::Gone));
    both.until(|_, host| host.view.as_ref().unwrap().standing() == &gone);
    both.until(|lend, _| lend.lent.is_empty());
    assert!(both.shell(|io| io.keys.is_closed()));
}

#[test]
fn a_shell_that_does_not_start_says_why_and_can_be_tried_again() {
    let mut both = Both::lent();
    let finish = both.shell(|io| std::mem::replace(&mut io.finish, Box::new(|_| {})));
    finish(Err(t!(
        "There is no folder {folder} here.",
        folder = "/gone"
    )));
    both.settle();
    assert_eq!(both.standing(), Standing::Shows);
    let window = both.lend.app().lent[0].window;
    assert!(both.lend.turn_to(Some(window)));
    let words = both.lend.scene().text.clone();
    assert!(words.contains("no folder /gone"), "{words}");
    let again = offered(&both.lend.app().lent[0].actions, &Action::Reconnect);
    both.click(&again);
    assert_eq!(both.desk.shells.lock().unwrap().len(), 2);
}

#[test]
fn a_question_brings_a_panel_that_is_behind_to_the_front() {
    let mut both = Both::paired();
    let behind = both.panel();
    assert!(both.panel_is_seen());
    let loan = both.asks(Topic::Nothing);
    both.settle();
    // It is another window, so that it opens in front, and the one behind is gone.
    assert_ne!(both.panel(), behind);
    assert_eq!(both.lend.windows(), [(both.panel(), true)]);
    // One that has the keyboard is in front already, and stays where the person has it.
    assert!(both.lend.turn_to(Some(both.panel())));
    both.lend.focus(true);
    let front = both.panel();
    both.told(|told| told.show());
    assert_eq!(both.panel(), front);
    both.press(Action::Lent(Press::Refuse(loan)));
}

#[test]
fn closing_the_panel_is_a_no() {
    let mut both = Both::paired();
    both.asks(Topic::Nothing);
    both.settle();
    assert!(both.lend.turn_to(Some(both.panel())));
    assert!(!both.lend.close());
    both.until(|_, host| {
        host.view.as_ref().unwrap().standing() == &Standing::Ended(Ended::Refused)
    });
    both.settle();
    assert!(!both.panel_is_seen());
    assert!(both.desk.shells.lock().unwrap().is_empty());
}

#[test]
fn an_application_that_is_forgotten_loses_its_terminal() {
    let mut both = Both::lent();
    both.told(|told| told.show());
    let key = both.lend.app().lender.friends().all()[0].key;
    let forget = Action::Lent(Press::Forget(key));
    both.press(forget.clone());
    assert_eq!(both.standing(), Standing::Shows, "it asks first");
    both.press(forget);
    both.until(|_, host| {
        matches!(
            host.view.as_ref().unwrap().standing(),
            Standing::Ended(Ended::Over(Reason::Withdrawn))
        )
    });
    assert!(both.lend.app().lender.friends().all().is_empty());
    assert!(both.shell(|io| io.keys.is_closed()));
}

#[test]
fn the_size_chosen_at_home_holds_in_other_applications() {
    let mut both = Both::lent();
    let (rows, columns) = both.shell(|io| io.size);
    let sizes = "100:100:200:true".to_owned();
    (both.desk.chosen.lock().unwrap()).insert("scales".to_owned(), sizes);
    let app = both.lend.app();
    let told = Told {
        orders: app.orders.clone(),
        redraw: app.app.redraw.clone().unwrap(),
    };
    told.look();
    let desk = both.desk.clone();
    let now = both.wait(|_, _| {
        let mut shells = desk.shells.lock().unwrap();
        match shells[0].keys.try_recv() {
            Ok(Keys::Resized { rows, columns }) => Some((rows, columns)),
            _ => None,
        }
    });
    let half = |now: u16, before: u16| now.abs_diff(before / 2) <= 1;
    assert!(half(now.0, rows) && half(now.1, columns), "{now:?}");
}

#[test]
fn what_one_shell_writes_composes_no_other_terminal() {
    let mut both = Both::lent();
    let window = both.lend.app().lent[0].window;
    both.shell(|io| (io.output)(b"text"));
    assert_eq!(both.lend.app_mut().woken(), Changed::Window(Some(window)));
    assert_eq!(both.lend.app_mut().woken(), Changed::Nothing);
}

#[test]
fn the_service_is_told_while_anything_is_open() {
    let mut both = Both::new();
    let told = Arc::new(Mutex::new(Vec::new()));
    let hears = told.clone();
    both.lend.app_mut().open = Box::new(move |open| hears.lock().unwrap().push(open));
    both.told(|told| told.show());
    both.press(Action::Cancel);
    assert_eq!(*told.lock().unwrap(), [true, false]);
    // Nothing is seen, and the run goes on until it is told to end.
    assert!(both.lend.windows().is_empty() && !both.lend.is_over());
    both.told(|told| told.end());
    assert!(both.lend.is_over());
}

#[test]
fn an_application_reads_what_it_can_have_without_having_heard_of_it() {
    let mut both = Both::paired();
    let offer = both.wait(|_, host| {
        let friends = host.borrower.friends().all();
        friends.into_iter().flat_map(|friend| friend.offers).next()
    });
    assert_eq!((offer.name(), offer.title()), ("terminal", "Terminal"));
    assert!(offer.takes(&Topic::Folder("/".into())) && offer.has_commands());
}

#[test]
fn a_shell_goes_along_with_the_folder_around_it_and_says_where_it_went_by_itself() {
    let mut both = Both::lent();
    let sits = both.sits("/home/me");
    assert_eq!(both.about(), Topic::Folder("/home/me".into()));
    both.turns("/music");
    // As something pasted, so that no key is pressed.
    assert_eq!(both.typed(), "\x1b[200~go /music\x1b[201~\r");
    assert_eq!(
        both.about(),
        Topic::Folder("/home/me".into()),
        "it has yet to go"
    );
    // Whoever goes on quickly has it go to the last one, once it got to the first.
    both.turns("/films");
    both.turns("/pictures");
    assert_eq!(both.typed(), "");
    *sits.place.lock().unwrap() = "/music".into();
    both.says_it(b"\r\n$ ");
    assert_eq!(both.typed(), "\x1b[200~go /pictures\x1b[201~\r");
    // The person at the terminal goes somewhere, and the application around it hears of that.
    *sits.place.lock().unwrap() = "/pictures/summer".into();
    both.says_it(b"\r\n$ ");
    assert_eq!(both.about(), Topic::Folder("/pictures/summer".into()));
    // It is there already.
    both.turns("/pictures/summer");
    assert_eq!(both.typed(), "");
}

#[test]
fn a_shell_stays_where_it_is_while_a_program_runs_or_the_person_writes() {
    let mut both = Both::lent();
    let sits = both.sits("/home/me");
    // A program has the terminal. It does not go later either: what was run is about the folder it was run in.
    sits.busy.store(true, Ordering::Relaxed);
    both.turns("/music");
    sits.busy.store(false, Ordering::Relaxed);
    both.says_it(b"\r\n$ ");
    assert_eq!(both.typed(), "");
    // One that takes no text in one piece reads no line, whatever the system says.
    both.says_it(b"\x1b[?2004l");
    both.turns("/films");
    both.says_it(b"\x1b[?2004h$ ");
    assert_eq!(both.typed(), "");
    // The person began a line. It is not run with something else behind it.
    both.host.click(300., 200.);
    both.host
        .key(stroke(KeyValue::Character("l"), Modifiers::default()));
    both.settle();
    assert_eq!(both.typed(), "l");
    both.turns("/pictures");
    assert_eq!(both.typed(), "");
}

#[test]
fn a_command_that_is_composed_runs_in_the_folder_it_was_composed_in() {
    let mut both = Both::lent();
    let sits = both.sits("/home/me");
    both.host.click(300., 200.);
    let compose = Modifiers::CONTROL | Modifiers::SHIFT;
    both.host.key(stroke(KeyValue::Character("E"), compose));
    // Nothing is written yet, so nothing is in the way.
    both.turns("/music");
    assert_eq!(both.typed(), "\x1b[200~go /music\x1b[201~\r");
    *sits.place.lock().unwrap() = "/music".into();
    both.says_it(b"\r\n$ ");
    // It is written above the line of the shell, which stays empty meanwhile.
    for letter in ["r", "m"] {
        both.host
            .key(stroke(KeyValue::Character(letter), Modifiers::default()).text(letter));
    }
    both.settle();
    let live = both.lend.app_mut().lent[0].live.as_mut().unwrap();
    assert_eq!(live.editor(true).unwrap().text(), "rm");
    both.turns("/films");
    assert_eq!(both.typed(), "");
    both.host.key(stroke(
        KeyValue::Named(NamedKey::Enter),
        Modifiers::default(),
    ));
    both.settle();
    assert_eq!(both.typed(), "\x1b[200~rm\x1b[201~\r");
    // It ran, and the shell stays where that was meant for.
    std::thread::sleep(live::JUST);
    both.says_it(b"\r\n$ ");
    assert_eq!(both.typed(), "");
}

#[test]
fn whoever_writes_before_the_shell_is_back_keeps_it_where_it_went() {
    let mut both = Both::lent();
    let sits = both.sits("/home/me");
    both.turns("/music");
    // The shell is on its way there as the application goes on, and the person sends a line of their own.
    both.turns("/films");
    both.typed();
    both.host.click(300., 200.);
    for key in [KeyValue::Character("l"), KeyValue::Named(NamedKey::Enter)] {
        both.host.key(stroke(key, Modifiers::default()));
    }
    both.settle();
    assert_eq!(both.typed(), "l\r");
    *sits.place.lock().unwrap() = "/music".into();
    std::thread::sleep(live::JUST);
    both.says_it(b"\r\n$ ");
    assert_eq!(both.typed(), "");
}

#[test]
fn a_line_that_was_sent_may_go_on_and_is_given_up_first() {
    let mut both = Both::lent();
    both.sits("/home/me");
    let enter = || stroke(KeyValue::Named(NamedKey::Enter), Modifiers::default());
    both.host.click(300., 200.);
    both.host.key(enter());
    both.settle();
    assert_eq!(both.typed(), "\r");
    // Right after that nobody knows what became of it.
    both.turns("/music");
    assert_eq!(both.typed(), "");
    std::thread::sleep(live::JUST);
    both.turns("/films");
    assert_eq!(
        both.typed(),
        "\x03",
        "and no more before the shell asks again"
    );
    both.says_it(b"\r\n$ ");
    assert_eq!(both.typed(), "\x1b[200~go /films\x1b[201~\r");
}

#[test]
fn a_shell_that_says_when_it_runs_something_is_believed() {
    let mut both = Both::lent();
    let sits = both.sits("/home/me");
    let sends = |both: &mut Both| {
        both.host.click(300., 200.);
        both.host.key(stroke(
            KeyValue::Named(NamedKey::Enter),
            Modifiers::default(),
        ));
        both.settle();
        both.typed();
        std::thread::sleep(live::JUST);
    };
    both.says_it(b"\x1b]133;A\x07$ \x1b]133;B\x07");
    // It ran nothing since the line was sent: that has more to come. Painted once more, it is the same one.
    sends(&mut both);
    both.says_it(b"\x1b]133;A\x07$ \x1b]133;B\x07");
    both.turns("/music");
    assert_eq!(both.typed(), "");
    // What runs asks something itself, and the terminal looks as if a line was read.
    both.says_it(b"\x1b]133;C\x07name: ");
    both.turns("/films");
    assert_eq!(both.typed(), "");
    // It is done.
    both.says_it(b"\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07");
    both.turns("/pictures");
    assert_eq!(both.typed(), "\x1b[200~go /pictures\x1b[201~\r");
    *sits.place.lock().unwrap() = "/pictures".into();
}

#[test]
fn a_terminal_that_has_not_begun_begins_where_the_person_went_meanwhile() {
    let mut both = Both::paired();
    let loan = both.asks(Topic::Folder("/music".into()));
    both.settle();
    both.press(Action::Lent(Press::Lend(loan, Lasts::Once)));
    both.until(|_, host| host.view.as_ref().unwrap().standing() == &Standing::Shows);
    both.turns("/films");
    assert_eq!(both.about(), Topic::Folder("/films".into()));
    both.begin();
    let folder = both.shell(|io| io.folder.clone());
    assert_eq!(folder.as_deref(), Some(Path::new("/films")));
}

#[test]
fn files_that_are_let_go_over_it_are_named_in_the_line() {
    let mut both = Both::lent();
    both.sits("/home/me");
    let files = ["/a/one".into(), "/a/two".into()];
    let view = both.host.app_mut().view.as_mut().unwrap();
    view.files_dropped(&files, (300., 200.));
    both.settle();
    assert_eq!(both.typed(), "\x1b[200~/a/one+/a/two \x1b[201~");
}

#[test]
fn it_has_the_colours_of_what_it_stands_in_if_that_says_them() {
    let mut both = Both::lent();
    let ground = |both: &mut Both| {
        both.settle();
        both.host.frame();
        both.host.pixels()[5] & 0xffffff
    };
    let own = Paint::resolve(Default::default(), true, Default::default()).bg;
    assert_eq!(ground(&mut both), own);
    let around = Around {
        ground: 0xf4f1ea,
        ink: 0x202020,
        accent: 0x7a3e9d,
    };
    let view = both.host.app_mut().view.as_mut().unwrap();
    view.set_around(Some(around));
    assert_eq!(ground(&mut both), around.ground);
}

fn on(key: &str) -> Action {
    Action::Phone(key.to_owned(), Phone::Target)
}

#[test]
fn the_shell_of_another_computer_is_there_instead_and_this_one_is_where_it_was() {
    let chooser = Action::Expand("targets".to_owned());
    let mut both = Both::lent();
    let sits = both.sits("/home/work");
    // Whoever has one device only has the whole place for its shell.
    assert!(!both.says_there("This computer"));
    let rows = both.shell(|io| io.size.0);
    (both.desk).has(&[
        ("server", PhoneLink::Off, true),
        ("stranger", PhoneLink::Off, true),
    ]);
    both.settle();
    assert!(both.says_there("This computer") && !both.says_there("The server"));
    let now = both.shell(|io| io.keys.try_recv().unwrap());
    assert!(matches!(now, Keys::Resized { rows: now, .. } if now < rows));

    // While the person chooses, nothing they press is for the shell.
    both.press_there(&chooser);
    assert!(both.says_there("The server") && !both.says_there("The stranger"));
    both.host.focus(true);
    both.host
        .key(stroke(KeyValue::Character("l"), Modifiers::default()));
    both.settle();
    assert_eq!(both.typed(), "");
    let escape = stroke(KeyValue::Named(NamedKey::Escape), Modifiers::default());
    both.host.key(escape);
    both.settle();
    assert!(!both.says_there("The server"));
    both.press_there(&chooser);
    both.press_there(&on("server"));
    both.begin();
    assert_eq!(both.desk.went(), ["server:"]);
    assert!(both.desk.shells.lock().unwrap()[0].keys.is_closed());
    assert_eq!(both.about(), Topic::Nothing);
    let title = |both: &Both| both.host.app().view.as_ref().unwrap().title().to_owned();
    assert_eq!(title(&both), "The server");
    both.says_it(b"\x1b]2;make\x07$ ");
    assert_eq!(title(&both), "The server: make");
    both.says_it(b"\x1b]2;me on the server\x07");
    assert_eq!(title(&both), "me on the server");

    // A folder of this computer is nothing to that one.
    both.turns("/home/other");
    assert_eq!(both.typed(), "");
    // Nor are files. That is told once they are held over it.
    both.host.files_hover(Some((200., 200.)));
    both.settle();
    assert!(!both.host.files_hover(Some((200., 210.))));
    both.host.files_hover(None);
    // The way there ended: it can be tried again, and the place in the other application stays.
    both.host
        .key(stroke(KeyValue::Character("l"), Modifiers::default()));
    both.settle();
    let finish = both.shell(|io| std::mem::replace(&mut io.finish, Box::new(|_| {})));
    let asked = both.desk.asked.load(Ordering::Relaxed);
    finish(Err(t!(
        "the remote stream was interrupted, and why is a long story"
    )));
    both.settle();
    assert_eq!(both.standing(), Standing::Shows);
    assert_eq!(both.desk.asked.load(Ordering::Relaxed), asked + 1);
    both.press_there(&Action::Reconnect);
    both.begin();
    assert_eq!(both.desk.went(), ["server:"]);

    both.press_there(&chooser);
    both.press_there(&Action::OwnTerminal);
    both.begin();
    assert!(both.desk.went().is_empty());
    let folder = both.shell(|io| io.folder.clone());
    assert_eq!(folder.as_deref(), Some(Path::new("/home/other")));
    assert_eq!(both.about(), Topic::Folder("/home/other".into()));
    assert_eq!(title(&both), "Terminal");
    drop(sits);

    // The last other one goes while the person looks for it: there is nothing to choose, and the shell has the keys.
    both.typed();
    both.press_there(&chooser);
    both.desk.has(&[]);
    both.settle();
    assert!(!both.says_there("This computer"));
    both.host
        .key(stroke(KeyValue::Character("l"), Modifiers::default()));
    both.settle();
    assert_eq!(both.typed(), "l");
}

#[test]
fn the_way_to_a_phone_is_opened_first_and_followed_while_it_opens() {
    let chooser = Action::Expand("targets".to_owned());
    let mut both = Both::lent();
    both.desk.has(&[("phone", PhoneLink::Off, false)]);
    both.settle();
    let asked = |both: &Both| both.desk.asked.load(Ordering::Relaxed);
    let later = |both: &mut Both| {
        both.there();
        both.lend.advance(AGAIN);
        both.settle();
    };
    // Nothing goes on by itself, however long the terminal is there.
    let before = asked(&both);
    (0..3).for_each(|_| later(&mut both));
    assert_eq!(asked(&both), before);
    both.press_there(&chooser);
    let before = asked(&both);
    (0..3).for_each(|_| later(&mut both));
    assert_eq!(asked(&both), before + 3);

    both.press_there(&on("phone"));
    both.begin();
    assert_eq!(both.desk.went(), ["way to phone"]);
    assert!(both.says_there("The phone: Online"));
    let opening = PhoneLink::Opening(t!("Asking the phone"));
    both.desk.has(&[("phone", opening, false)]);
    both.settle();
    assert!(both.says_there("Connecting") && both.says_there("Asking the phone"));
    let before = asked(&both);
    later(&mut both);
    assert_eq!(asked(&both), before + 1);
    let failed = PhoneLink::Failed(t!("It said no."));
    both.desk.has(&[("phone", failed, false)]);
    both.settle();
    assert!(both.says_there("It said no."));
    let before = asked(&both);
    later(&mut both);
    assert_eq!(asked(&both), before);
    both.press_there(&Action::Reconnect);
    assert_eq!(both.desk.went(), ["way to phone"]);
    let serial = "here:5555".to_owned();
    (both.desk).has(&[("phone", PhoneLink::Open { serial }, false)]);
    both.begin();
    assert_eq!(both.desk.went(), ["phone:here:5555"]);
    // It is paired no more, and says so once its shell is gone.
    both.desk.has(&[]);
    let finish = both.shell(|io| std::mem::replace(&mut io.finish, Box::new(|_| {})));
    finish(Ok(Some(255)));
    both.settle();
    both.press_there(&Action::Reconnect);
    assert!(both.says_there("The phone is not paired"));
}
