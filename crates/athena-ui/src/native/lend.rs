//! The terminal in the windows of other applications: a run of its own (`athena-desktop --lend`), which the service keeps
//! while the person has that on.
//!
//! Another application of the person asks for it (`xen-lend`), the person agrees here, and from then on a shell of this
//! computer is a window of this run that the other one shows: as a page, a panel, over a page, beside its window or in one
//! of its own. That is the other application's choice, and nothing here knows it. Each has a shell of its own, and says
//! above it whose that is once another device is paired: the person can have that one's there instead.
//!
//! The run has a window on the desktop, the panel, only while there is something to say in it: somebody wants to be paired
//! or asks for a terminal, or the person wants to see who may ask. Without it nothing here has a graphics device open.
use super::{
    controls::Paint,
    live::{self, Live, Way},
    terminal::choices,
    *,
};
use crate::desktop::{Feed, PhoneItem};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use xen::{
    Align, Around, Changed, FileHover, Label, WindowCommand, WindowOptions, WindowState, Windows,
};
pub use xen_lend::was_called;
use xen_lend::{
    Digits, Friends, Id, InFile, Introduction, Key as Known, Lasts, Lender, Loan, LoanId, Name,
    News, Offer, Question, Rights, Stranger, Topic,
};

#[cfg(test)]
mod tests;

/// What other applications find this one by, and the view they ask it for.
const ID: &str = "dev.axxa.athena";
const VIEW: &str = "terminal";
/// How long another application has to introduce itself.
const PAIRING: Duration = Duration::from_secs(120);
/// How long a question is there before yes can be said to it. It comes up in front of whatever the person was about to
/// press, and nobody is to say yes to what was not there a moment before.
const LOOK: Duration = Duration::from_millis(700);
/// How long the place of a terminal has to be of one size before a shell begins in it: a panel that slides open has many.
const STEADY: Duration = Duration::from_millis(50);
/// How often the service is asked what became of the other devices, while the person looks at that. It tells this run
/// nothing by itself.
const AGAIN: Duration = Duration::from_secs(1);
/// The height of what says whose shell it is.
const STRIP: f32 = 30.;

/// What a run of [`lend`] is started with.
pub struct Lends {
    pub backend: Arc<dyn DesktopBackend>,
    /// The file with what is known of other applications.
    pub keep: PathBuf,
    /// Called on a thread of its own, once the run can be told something.
    pub listen: Box<dyn FnOnce(Told) + Send>,
    /// Told whether anything of the run is open, a terminal or the panel, whenever that changes.
    pub open: Box<dyn FnMut(bool)>,
}

/// Tells a run of [`lend`] something, from any thread.
#[derive(Clone)]
pub struct Told {
    orders: Arc<Orders>,
    redraw: Redraw,
}
#[derive(Default)]
struct Orders {
    show: AtomicBool,
    look: AtomicBool,
    end: AtomicBool,
}
impl Told {
    /// Show the panel.
    pub fn show(&self) {
        self.orders.show.store(true, Ordering::Release);
        self.redraw.request();
    }
    /// Take up how the person wants things to look now.
    pub fn look(&self) {
        self.orders.look.store(true, Ordering::Release);
        self.redraw.request();
    }
    /// End every loan, and the run.
    pub fn end(&self) {
        self.orders.end.store(true, Ordering::Release);
        self.redraw.request();
    }
}

/// Lends the terminal until it is told to end. An error says why it cannot.
pub fn lend(run: Lends) -> Result<(), Sentence> {
    let own = Introduction {
        id: Id::new(ID).expect("a valid identity"),
        name: Name::new("Athena").expect("a valid name"),
    };
    let friends = Friends::open(own, InFile::new(run.keep)).map_err(Sentence::quoted)?;
    let app = App::new(
        Arc::new(crate::desktop::Bridge(run.backend.clone())),
        Some(run.backend),
    )?;
    let mut lend = Lend::new(app, Lender::new(friends));
    lend.listen = Some(run.listen);
    lend.open = run.open;
    let shut = lend.shut.clone();
    // All there is to draw on this desktop is one small panel.
    let ran = xen::run_windows(xen::Renderer::Prefer(xen::Backend::Software), lend);
    ran.map_err(Sentence::quoted)?;
    let shut = shut.lock().unwrap_or_else(|e| e.into_inner()).take();
    shut.map_or(Ok(()), Err)
}

/// What is pressed in the panel.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Press {
    /// Let an application introduce itself, or no longer.
    Pair(bool),
    /// Whether the application that shows these digits is the one that was meant.
    Same(Digits, bool),
    Lend(LoanId, Lasts),
    Refuse(LoanId),
    End(LoanId),
    /// Forget an application: once to ask, and once more to do it.
    Forget(Known),
}

/// A terminal that another application shows.
struct Lent {
    loan: Loan,
    /// The name of its window.
    window: u64,
    actions: Actions,
    /// Whose shell it is, if not this computer's.
    on: Option<There>,
    /// The folder it goes back to on this computer.
    folder: Option<PathBuf>,
    /// Since when the person chooses another device, if they do.
    choosing: Option<Instant>,
    list: xen::ListState,
    /// The shell, from the first frame on that has room for one.
    live: Option<Live>,
    way: Way,
    /// How many rows and columns there are in its place, and since when, until the shell begins.
    place: Option<((u16, u16), Instant)>,
    /// The colours around that, if the other application says them.
    around: Option<Around>,
    /// It has the keyboard there.
    focused: bool,
    /// What the window is called, until the other application was told.
    title: Option<String>,
}
impl Lent {
    /// `title` is what its window is called until the shell says something.
    fn new(loan: Loan, window: u64, title: String) -> Self {
        Self {
            loan,
            window,
            actions: Default::default(),
            on: None,
            folder: None,
            choosing: None,
            list: Default::default(),
            live: None,
            way: Way::new(None),
            place: None,
            around: None,
            focused: false,
            title: Some(title),
        }
    }
}
/// A device that is paired with this computer.
#[derive(Clone, PartialEq, Eq)]
struct There {
    key: String,
    /// What it was called when it was chosen: it may be paired no more.
    name: String,
}
/// How it stands with the shell of a device.
enum Reach<'d> {
    /// It can begin, with what its phone is known by to `adb` if it is one.
    Open(&'d str),
    /// The way to it is not open, or it is not there any more.
    Shut(Option<&'d PhoneItem>),
}
impl There {
    /// What a terminal of its is called: whose it is, unless the shell says so.
    fn call(&self, title: String) -> String {
        if title.is_empty() {
            self.name.clone()
        } else if title.to_lowercase().contains(&self.name.to_lowercase()) {
            title
        } else {
            format!("{}: {title}", self.name)
        }
    }

    fn reach<'d>(&self, devices: &'d [PhoneItem]) -> Reach<'d> {
        let device = devices.iter().find(|ph| ph.key == self.key && ph.paired);
        match device.map(|ph| (ph.computer, &ph.link)) {
            // The service has the way to a computer opened once its shell is asked for.
            Some((true, _)) => Reach::Open(""),
            Some((_, PhoneLink::Open { serial })) => Reach::Open(serial),
            _ => Reach::Shut(device),
        }
    }
}

#[derive(Default)]
struct Panel {
    /// Its name among the windows: another one each time it has to come to the front.
    window: u64,
    focused: bool,
    actions: Actions,
    /// The person wants to see it.
    wanted: bool,
    stranger: Option<Stranger>,
    /// The person said yes to the stranger here, and the other application has yet to hear it there.
    agreed: bool,
    questions: VecDeque<Question>,
    /// What is asked, and since when it is seen.
    asked: Option<(Asked, Instant)>,
    /// Until when an application can introduce itself.
    pairing: Option<Instant>,
    /// The one that is forgotten if the person presses once more.
    forgets: Option<Known>,
    offset: f32,
    limit: f32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Same(Digits),
    Lend(LoanId),
}
impl Panel {
    /// What it asks, if it asks anything.
    fn asks(&self) -> Option<Asked> {
        match (&self.stranger, self.questions.front()) {
            (Some(stranger), _) => Some(Asked::Same(stranger.digits)),
            (None, Some(question)) => Some(Asked::Lend(question.loan)),
            _ => None,
        }
    }
    /// Whether it is seen.
    fn shows(&self) -> bool {
        self.wanted || self.stranger.is_some() || !self.questions.is_empty()
    }
}

struct Lend {
    /// How things look, and the service behind it.
    app: App,
    lender: Lender,
    orders: Arc<Orders>,
    listen: Option<Box<dyn FnOnce(Told) + Send>>,
    /// Who is told whether anything is open, and what it was told last.
    open: Box<dyn FnMut(bool)>,
    was_open: bool,
    /// Why nobody can ask, if nobody can.
    shut: Arc<Mutex<Option<Sentence>>>,
    /// The window at hand.
    at: Option<u64>,
    panel: Panel,
    lent: Vec<Lent>,
    /// The name that was given to a window last. None is given twice.
    named: u64,
    /// The window that shows the notices.
    said: Option<u64>,
    /// When the service was asked for the other devices last.
    asked: Option<Instant>,
    over: bool,
}
impl Lend {
    fn new(app: App, mut lender: Lender) -> Self {
        // What another application may write in a menu of its own.
        let title = terminal(app.words);
        let title = Name::new(&title).or_else(|| Name::new("Terminal"));
        let offer = Offer::new(VIEW).titled(title.expect("a valid name"));
        lender.offers(vec![offer.about_a_folder().runs_commands()]);
        if let Some(face) = app.assets.mono(app.font) {
            lender = lender.face(face);
        }
        Self {
            app,
            lender,
            orders: Default::default(),
            listen: None,
            open: Box::new(|_| {}),
            was_open: false,
            shut: Default::default(),
            at: None,
            panel: Panel {
                window: 1,
                ..Default::default()
            },
            lent: Vec::new(),
            named: 1,
            said: None,
            asked: None,
            over: false,
        }
    }

    /// Asks the service what other devices there are. The answer is a change.
    fn look_around(&mut self) {
        if let Some(desk) = &self.app.desk {
            desk.observe(Feed::Devices);
        }
        self.asked = Some(Instant::now());
    }

    /// There is something new to say in the panel. One that is open already may be behind another window, and no window
    /// can bring itself to the front everywhere: one that opens is there.
    fn call_up(&mut self) {
        if self.panel.shows() && !self.panel.focused {
            self.named += 1;
            self.panel.window = self.named;
        }
        self.panel.offset = 0.;
    }

    /// Whether the panel is the window at hand.
    fn on_panel(&self) -> bool {
        self.at == Some(self.panel.window)
    }

    /// Whether other applications find the door, which is opened again if anybody took it away.
    fn stands_open(&mut self) -> Result<(), Sentence> {
        let Some(redraw) = self.app.redraw.clone().filter(|_| !self.lender.is_open()) else {
            return Ok(());
        };
        self.lender.open(redraw).map_err(Sentence::quoted)
    }

    /// Says in this window what went wrong.
    fn say(&mut self, window: Option<u64>, words: Sentence) {
        self.app.notices.clear();
        self.app.notices.post(words, Kind::Error);
        self.said = window;
    }

    /// Takes in what other applications did. Returns whether they did anything.
    fn hear(&mut self) -> bool {
        let mut heard = false;
        while let Some(news) = self.lender.news() {
            heard = true;
            match news {
                News::Meets(stranger) => {
                    self.call_up();
                    self.panel.stranger = Some(stranger);
                    self.panel.agreed = false;
                }
                News::Paired(_) => {
                    self.panel.stranger = None;
                    self.panel.pairing = None;
                }
                News::Unpaired => {
                    self.panel.stranger = None;
                    // Whoever pressed no knows it already.
                    if self.panel.pairing.take().is_some() {
                        self.say(Some(self.panel.window), t!("The two are not paired."));
                    }
                }
                News::Asks(question) => {
                    self.look_around();
                    self.call_up();
                    self.panel.questions.push_back(question);
                }
                News::Withdrawn(loan) => self.answered(loan),
                News::Lends(loan) => {
                    self.answered(loan.id);
                    match self.lent.iter_mut().find(|one| one.loan.id == loan.id) {
                        Some(one) => one.loan = loan,
                        None => {
                            self.look_around();
                            self.named += 1;
                            let title = terminal(self.app.words);
                            self.lent.push(Lent::new(loan, self.named, title));
                        }
                    }
                }
                News::Turned(loan, topic) => self.turn(loan, topic),
                News::Ended(loan, _) => {
                    self.answered(loan);
                    self.lent.retain(|one| one.loan.id != loan);
                }
            }
        }
        heard
    }

    /// The person went on to something else in the application around a terminal, which goes along if it can. Whoever has
    /// it may type there, so this gives them nothing they could not do.
    fn turn(&mut self, loan: LoanId, topic: Topic) {
        let Some(one) = self.lent.iter_mut().find(|one| one.loan.id == loan) else {
            return;
        };
        let Topic::Folder(folder) = &topic else {
            return;
        };
        if one.on.is_some() {
            // It is a folder of this computer.
            one.folder = Some(folder.clone());
            return;
        }
        match one.live.as_mut().filter(|live| !live.has_ended()) {
            Some(live) => one.way.turn(live, folder.clone()),
            // The shell begins there, or the next one does.
            None => {
                self.lender.about(loan, topic.clone());
                one.loan.about = topic;
            }
        }
    }

    /// The question about this loan needs no answer any more.
    fn answered(&mut self, loan: LoanId) {
        self.panel.questions.retain(|one| one.loan != loan);
        self.panel.offset = 0.;
    }

    /// Takes in what the shells did. Returns the window that looks different by it, or that several do.
    fn listen(&mut self) -> Changed<u64> {
        let (mut changed, mut lost) = (Changed::Nothing, false);
        for one in &mut self.lent {
            let Some(live) = one.live.as_mut().filter(|live| live.stirred()) else {
                continue;
            };
            one.way.go_on(live);
            // Where the shell went, by itself or not. The other application shows it, and can begin there another time.
            let known = match &one.loan.about {
                Topic::Folder(folder) => Some(folder.as_path()),
                _ => None,
            };
            let names: Vec<_> = known.into_iter().chain(one.way.asked.as_deref()).collect();
            if let Some(folder) = live.folder(&names)
                && Some(folder.as_path()) != known
            {
                one.loan.about = Topic::Folder(folder);
                self.lender.about(one.loan.id, one.loan.about.clone());
                changed = Changed::All;
            }
            if let Some(title) = live.title() {
                one.title = Some(match &one.on {
                    Some(there) => there.call(title),
                    None => title,
                });
            }
            // The person left the shell, and with it the place it had in the other application. That of another device ends
            // also when the way there does, and can be tried again.
            if one.on.is_none() && live.left() {
                self.lender.end(one.loan.id);
            }
            lost |= one.on.is_some() && live.has_ended();
            changed = changed.and(Changed::Window(Some(one.window)));
        }
        if lost {
            self.look_around();
        }
        changed
    }

    fn press(&mut self, press: Press) -> Result<(), Sentence> {
        match press {
            Press::Pair(true) => {
                self.stands_open()?;
                self.lender.pair(PAIRING);
                self.panel.pairing = Some(Instant::now() + PAIRING);
                self.panel.forgets = None;
            }
            Press::Pair(false) => {
                self.panel.pairing = None;
                self.panel.stranger = None;
                self.lender.stop_pairing();
            }
            Press::Same(digits, yes) => {
                self.lender.agree(digits, yes);
                self.panel.agreed = yes;
                if !yes {
                    self.panel.stranger = None;
                    self.panel.pairing = None;
                }
            }
            Press::Lend(loan, lasts) => {
                self.answered(loan);
                let lent = self.lender.lend(loan, Rights::PASTE, lasts);
                lent.map_err(Sentence::quoted)?;
            }
            Press::Refuse(loan) => {
                self.answered(loan);
                self.lender.refuse(loan);
            }
            Press::End(loan) => self.lender.end(loan),
            Press::Forget(key) if self.panel.forgets.as_ref() == Some(&key) => {
                self.panel.forgets = None;
                let forgot = self.lender.friends().part(&key);
                forgot.map_err(Sentence::quoted)?;
            }
            Press::Forget(key) => self.panel.forgets = Some(key),
        }
        Ok(())
    }

    /// The person closes the panel: what stands in it is a no.
    fn put_away(&mut self) {
        if self.panel.stranger.is_some() || self.panel.pairing.is_some() {
            let _ = self.press(Press::Pair(false));
        } else if let Some(question) = self.panel.questions.front() {
            let _ = self.press(Press::Refuse(question.loan));
        }
        self.panel.wanted = false;
        self.panel.focused = false;
        self.panel.forgets = None;
        self.panel.offset = 0.;
    }

    /// Tells whoever wants to know whether anything is open.
    fn report(&mut self) {
        let open = !self.over && (self.panel.shows() || !self.lent.is_empty());
        if std::mem::replace(&mut self.was_open, open) != open {
            (self.open)(open);
        }
    }

    /// The terminal at hand.
    fn at_hand(&mut self) -> Option<&mut Lent> {
        let window = self.at?;
        self.lent.iter_mut().find(|one| one.window == window)
    }
    /// The one at hand that is written in. While the person chooses a device, nothing goes to a shell.
    fn writes(&mut self) -> Option<&mut Live> {
        let one = self.at_hand().filter(|one| one.choosing.is_none())?;
        one.live.as_mut()
    }

    /// The person wants the shell of this device in the terminal at hand, or that of this computer.
    fn choose(&mut self, on: Option<There>) {
        let own = terminal(self.app.words);
        let Some(one) = self.at_hand() else {
            return;
        };
        one.choosing = None;
        if one.on.as_ref().map(|there| &there.key) == on.as_ref().map(|there| &there.key) {
            return;
        }
        // The shell that was there ends, as in Athena's own window.
        (one.live, one.place) = (None, None);
        let about = match &on {
            Some(there) => {
                one.title = Some(there.name.clone());
                if let Topic::Folder(folder) = &one.loan.about {
                    one.folder = Some(folder.clone());
                }
                Topic::Nothing
            }
            None => {
                one.title = Some(own);
                one.folder.take().map_or(Topic::Nothing, Topic::Folder)
            }
        };
        one.on = on;
        one.loan.about = about.clone();
        let loan = one.loan.id;
        self.lender.about(loan, about);
        self.connect();
    }

    /// Has the way opened to the device at hand, if that is a phone: one that is open stays so.
    fn connect(&mut self) {
        let Some(there) = self.at_hand().and_then(|one| one.on.clone()) else {
            return;
        };
        let device = |ph: &&PhoneItem| ph.key == there.key;
        let known = self.app.terminal_devices.iter().find(device);
        if let Some(desk) = &self.app.desk
            && known.is_some_and(|ph| !ph.computer)
        {
            desk.connect(&there.key);
        }
        self.look_around();
    }

    fn act(&mut self, action: Action) -> Result<(), Sentence> {
        match action {
            Action::Lent(press) => return self.press(press),
            Action::Cancel => self.put_away(),
            Action::ClearNotice(_) | Action::ViewNotice(..) => self.app.notices.clear(),
            Action::Reconnect => {
                if let Some(one) = self.at_hand() {
                    one.live = None;
                }
                self.connect();
            }
            Action::Expand(_) => {
                if let Some(one) = self.at_hand() {
                    let opens = one.choosing.is_none();
                    one.choosing = opens.then(Instant::now);
                    one.list.scroll(Scroll::Home);
                    self.look_around();
                }
            }
            Action::OwnTerminal => self.choose(None),
            Action::Phone(key, Phone::Target) => {
                let mut devices = self.app.terminal_devices.iter();
                if let Some(ph) = devices.find(|ph| ph.key == key) {
                    let name = ph.name.clone();
                    self.choose(Some(There { key, name }));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn paint_terminal(&mut self, s: &mut Scene<u64>, r: Rect) {
        let (at, devices) = (self.at, &self.app.terminal_devices);
        let Some(one) = self.lent.iter_mut().find(|one| Some(one.window) == at) else {
            return;
        };
        // Whoever has no other device is not told whose shell it is.
        let several = one.on.is_some() || devices.iter().any(|ph| ph.paired);
        one.choosing = one.choosing.filter(|_| several);
        let strip = r.band(0., if several { STRIP } else { 0. });
        let screen = r.at(0., strip.h, r.w, (r.h - strip.h).max(0.));
        let area = screen.inset(8., 6.);
        let size = live::fits(&self.app, s.ui_scale, area);
        let reach = one.on.as_ref().map(|there| there.reach(devices));
        let opens = match &reach {
            Some(Reach::Shut(Some(ph))) => matches!(ph.link, PhoneLink::Opening(_)),
            _ => false,
        };
        if one.choosing.is_some() || opens {
            let next = self.asked.map_or(s.now(), |last| last + AGAIN);
            let mut wait = next.saturating_duration_since(s.now());
            if let Some(desk) = self.app.desk.as_ref().filter(|_| wait.is_zero()) {
                desk.observe(Feed::Devices);
                self.asked = Some(s.now());
                wait = AGAIN;
            }
            s.request_frame_in(wait);
        }
        // A shell writes its prompt for the size it begins with: it waits for a place it can be used in.
        let begins = one.live.is_none() && !matches!(reach, Some(Reach::Shut(_)));
        if begins && size.0.min(size.1) >= 2 {
            let since = match one.place {
                Some((same, since)) if same == size => since,
                _ => s.now(),
            };
            one.place = Some((size, since));
            let steady = s.now().saturating_duration_since(since);
            if steady < STEADY {
                s.request_frame_in(STEADY - steady);
            } else if let Some(desk) = &self.app.desk {
                let (live, mut io) = Live::new(self.app.redraw.clone(), size);
                let opened = match (&one.on, &reach) {
                    (Some(there), Some(Reach::Open(serial))) => {
                        one.way = Way::new(None);
                        desk.terminal(&there.key, serial, io)
                    }
                    _ => {
                        if let Topic::Folder(folder) = &one.loan.about {
                            io.folder = Some(folder.clone());
                        }
                        one.way = Way::new(io.folder.clone());
                        desk.own_terminal(io)
                    }
                };
                one.live = opened.then_some(live);
            }
        }
        one.actions.begin();
        let mut u = Ui::new(s, &mut one.actions, &self.app);
        if let Some(around) = one.around {
            u.p = Paint::among(around);
        }
        u.s.quad(r, 0., u.p.bg);
        if let Some(live) = &one.live {
            u.s.on_scroll(screen, 0);
            u.live_screen(live, area, one.focused);
        } else if let (Some(there), Some(Reach::Shut(device))) = (&one.on, &reach) {
            u.area = area;
            u.no_way(there, *device);
        }
        if self.said == at {
            u.notices(screen);
        }
        if several {
            let device = match &one.on {
                Some(there) => devices.iter().find(|ph| ph.key == there.key),
                None => None,
            };
            u.chooser(
                r,
                strip,
                one.on.as_ref(),
                device,
                one.choosing,
                &mut one.list,
            );
        }
        self.app.assets.terminal_fallback(s);
    }

    fn paint_panel(&mut self, s: &mut Scene<u64>, r: Rect) {
        const HEAD: f32 = 54.;
        const FOOT: f32 = 62.;
        let panel = &mut self.panel;
        let mut actions = std::mem::take(&mut panel.actions);
        actions.begin();
        if panel.pairing.is_some_and(|until| until <= s.now()) {
            panel.pairing = None;
        }
        let asks = panel.asks();
        if panel.asked.map(|(what, _)| what) != asks {
            panel.asked = asks.map(|what| (what, s.now()));
        }
        let there = |since| s.now().saturating_duration_since(since);
        let wait = (panel.asked).map_or(Duration::ZERO, |(_, since)| {
            LOOK.saturating_sub(there(since))
        });
        if !wait.is_zero() {
            s.request_frame_in(wait);
        }
        let mut u = Ui::new(s, &mut actions, &self.app);
        let p = u.p;
        // The system paints no edge around it.
        u.s.quad(r, 0., p.line);
        let r = r.inset(1., 1.);
        u.s.quad(r, 0., p.bg);
        let close = u.ids.bind(Action::Cancel);
        u.s.on_key(Key::Back, close);
        u.button(
            r.at(r.w - 44., 9., 36., 36.),
            plain("×"),
            Action::Cancel,
            false,
        );
        let title = match (&panel.stranger, panel.questions.front()) {
            (Some(_), _) => t!("The same number?"),
            (None, Some(_)) => t!("Open a terminal?"),
            _ => t!("Other applications"),
        };
        let title = u.say(title);
        let serif = &self.app.assets.serif;
        serif.paint(u.s, r.at(20., 13., r.w - 70., 32.), 22., p.ink, &title);

        u.area = r.at(20., 0., r.w - 40., r.h);
        u.y = r.h - FOOT;
        let ready = wait.is_zero();
        match (&panel.stranger, panel.questions.front()) {
            (Some(stranger), _) if !panel.agreed => {
                let same = |yes| Press::Same(stranger.digits, yes);
                let yes = (t!("Yes, the same"), same(true), true);
                u.answers([(t!("No"), same(false), false), yes], ready);
            }
            (None, Some(question)) => {
                let lend = |lasts| Press::Lend(question.loan, lasts);
                let answers = [
                    (t!("No"), Press::Refuse(question.loan), false),
                    (t!("This once"), lend(Lasts::Once), true),
                    (t!("While both run"), lend(Lasts::WhileBothRun), true),
                ];
                u.answers(answers, ready);
            }
            _ if panel.stranger.is_some() || panel.pairing.is_some() => {
                u.answers([(t!("Stop"), Press::Pair(false), false)], true);
            }
            _ => u.answers(
                [(t!("Pair an application"), Press::Pair(true), false)],
                true,
            ),
        }

        let body = r.at(0., HEAD, r.w, (r.h - HEAD - FOOT).max(0.));
        u.s.on_scroll(body, 0);
        let (app, offset) = (&self.app, panel.offset);
        let mut height = 0.;
        s.clip(body, |s| {
            let mut u = Ui::new(s, &mut actions, app);
            u.area = body.at(20., 0., body.w - 40., body.h);
            u.y = -offset;
            if let Some(stranger) = &panel.stranger {
                u.stranger(stranger, panel.agreed);
            } else if let Some(question) = panel.questions.front() {
                u.question(question);
            } else {
                u.list(panel, &self.lent, self.lender.friends());
            }
            height = u.y + offset;
        });
        panel.limit = (height - body.h).max(0.);
        if panel.offset > panel.limit {
            panel.offset = panel.limit;
            s.request_frame_in(Duration::ZERO);
        }
        if let Some(until) = panel.pairing {
            s.request_frame_in(until.saturating_duration_since(s.now()));
        }
        if self.said == Some(self.panel.window) {
            Ui::new(s, &mut actions, &self.app).notices(body);
        }
        self.panel.actions = actions;
    }
}

/// What a terminal is called that says nothing of itself.
fn terminal(words: Words) -> String {
    t!("Terminal").said_in(words).into_owned()
}

/// The program at the other end, in words.
fn runs(program: Option<&std::path::Path>) -> Sentence {
    // Written out as the package writes what somebody else chose: nothing in a name hides.
    let shown = |program: &std::path::Path| Topic::Folder(program.to_owned()).to_string();
    program.map_or_else(
        || t!("The system does not say which program it is."),
        |program| t!("It runs {program}", program = shown(program)),
    )
}

impl Ui<'_> {
    /// Why there is no shell of this device yet, and what can be done about it.
    fn no_way(&mut self, there: &There, device: Option<&PhoneItem>) {
        let Some(ph) = device else {
            let gone = t!(
                "{device} is not paired with this computer any more.",
                device = &there.name
            );
            return self.paragraph(gone, self.p.danger);
        };
        let (state, ink) = self.state_of(ph);
        self.paragraph(plain(format!("{}: {}", ph.name, self.say(state))), ink);
        match &ph.link {
            PhoneLink::Opening(doing) => return self.text(self.begin(doing)),
            PhoneLink::Failed(why) => self.text(self.begin(why)),
            _ => {}
        }
        let button = self.row(36.);
        let button = button.at(0., 0., button.w.min(120.), button.h);
        self.button(button, t!("Reconnect"), Action::Reconnect, true);
    }

    /// Says in `strip` whose shell it is. Pressed, it shows the others there are, `since` when it does.
    fn chooser(
        &mut self,
        window: Rect,
        strip: Rect,
        on: Option<&There>,
        device: Option<&PhoneItem>,
        since: Option<Instant>,
        list: &mut xen::ListState,
    ) {
        let (p, app) = (self.p, self.app);
        self.s.quad(strip, 0., p.card);
        self.s.quad(strip.band(strip.h - 1., 1.), 0., p.line);
        let id = self.ids.bind(Action::Expand("targets".to_owned()));
        if since.is_some() {
            // A press beside the list closes it, and is no business of the shell.
            self.s.modal(|s| {
                s.on_key(Key::Back, id);
                s.hit(window, id);
            });
        }
        let own = self.say(self.own_name());
        let name = match (device, on) {
            (Some(ph), _) => &ph.name,
            (None, Some(there)) => &there.name,
            (None, None) => &own,
        };
        let ink = match (device, on) {
            (Some(ph), _) => self.state_of(ph).1,
            (None, Some(_)) => p.muted,
            (None, None) => p.ok,
        };
        let wide = Label::new(name, 13., p.ink).measure_in(self.s).width + 48.;
        let button = strip.at(4., 0., wide.min(strip.w - 8.).max(0.), strip.h);
        self.s.control(button, id);
        let feedback = self.s.feedback;
        let hot = [feedback.hovered, feedback.focused].contains(&Some(id));
        self.s
            .quad(button.at(8., strip.h * 0.5 - 3., 6., 6.), 3., ink);
        let words = if hot || since.is_some() {
            p.gold
        } else {
            p.ink
        };
        let label = button.at(22., 0., (button.w - 42.).max(0.), strip.h);
        Label::new(name, 13., words)
            .shrink_to_fit(10.)
            .paint(self.s, label);
        let arrow = if since.is_some() { "" } else { "" };
        let place = button.at(button.w - 18., strip.h * 0.5 - 10., 16., 20.);
        (app.assets.icons).paint(self.s, place, 14., p.muted, arrow);
        let Some(since) = since else {
            return;
        };
        let choices = choices(&app.terminal_devices, on.map(|there| there.key.as_str()));
        let count = choices.len() + usize::from(on.is_some());
        let (width, room) = ((window.w - 12.).min(288.), window.h - strip.h - 10.);
        let height = (count.clamp(1, 7) as f32 * 46. + 12.).min(room);
        if width < 60. || height < 40. {
            return;
        }
        let down = 4. * self.s.entrance(since, app.duration(160));
        let popup = window.at(6., strip.h + down, width, height);
        self.panel(popup);
        self.target_rows(popup.inset(6., 6.), on.is_some(), &choices, list);
    }

    /// The answers at the foot of the panel: what each says, does, and whether it is a yes, which can be pressed once it is
    /// `ready`.
    fn answers<const N: usize>(&mut self, answers: [(Sentence, Press, bool); N], ready: bool) {
        let row = self.row(48.).inset(0., 4.);
        for (r, (title, press, yes)) in row.columns::<N>(6.).into_iter().zip(answers) {
            if ready || !yes {
                self.button(r, title, Action::Lent(press), yes);
            } else {
                Label::new(&self.say(title), 13., self.p.muted)
                    .align(Align::Center)
                    .paint(self.s, r.inset(4., 0.));
            }
        }
    }

    fn stranger(&mut self, stranger: &Stranger, agreed: bool) {
        let name = stranger.says.name.as_str();
        if agreed {
            self.text(t!("Now say yes in {name} too.", name = name));
        } else {
            self.paragraph(
                t!("Say yes only if {name} shows this number now.", name = name),
                self.p.ink,
            );
        }
        let row = self.row(64.);
        let digits = stranger.digits.to_string();
        Label::new(&digits, 38., self.p.gold)
            .align(Align::Center)
            .paint(self.s, row);
        self.text(runs(stranger.program.as_deref()));
        if let Some(friend) = &stranger.replaces {
            self.paragraph(
                t!(
                    "It takes the place of {friend}, which is paired now.",
                    friend = friend.to_string()
                ),
                self.p.danger,
            );
        }
    }

    fn question(&mut self, question: &Question) {
        let who = question.friend.name.as_str();
        let folder = question.about.to_string();
        let asks = if folder.is_empty() {
            t!(
                "{who} wants to show a terminal of this computer in your home folder.",
                who = who
            )
        } else {
            t!(
                "{who} wants to show a terminal of this computer in {folder}.",
                who = who,
                folder = folder
            )
        };
        self.paragraph(asks, self.p.ink);
        self.text(
            t!("What is typed there runs as you, with all you may do here and on the devices paired with this computer."),
        );
        if let Some(program) = &question.moved {
            self.paragraph(t!("It is not the program you paired."), self.p.danger);
            self.paragraph(runs(program.as_deref()), self.p.danger);
        }
    }

    fn list(&mut self, panel: &Panel, lent: &[Lent], friends: &Friends) {
        if panel.pairing.is_some() {
            self.paragraph(
                t!("Choose Athena in the other application now. Both show the same number then."),
                self.p.ink,
            );
        }
        if !lent.is_empty() {
            self.section(t!("Open now"));
        }
        for one in lent {
            let folder = one.loan.about.to_string();
            let place = match &one.on {
                Some(there) => plain(&there.name),
                None if folder.is_empty() => t!("Home").into(),
                None => plain(folder),
            };
            let end = Press::End(one.loan.id);
            self.application(one.loan.friend.name.as_str(), place, t!("End"), end);
        }
        self.section(t!("Paired"));
        let all = friends.all();
        if all.is_empty() {
            self.text(t!("No application yet."));
        }
        for friend in all {
            let sure = panel.forgets.as_ref() == Some(&friend.key);
            let says = if sure { t!("Sure?") } else { t!("Forget") };
            let forget = Press::Forget(friend.key);
            self.application(
                friend.name.as_str(),
                plain(friend.id.as_str()),
                says,
                forget,
            );
        }
    }

    /// One application, and what can be done about it.
    fn application(&mut self, name: &str, more: Text<'_>, says: Sentence, press: Press) {
        let row = self.row(52.);
        let words = (row.w - 96.).max(0.);
        self.label(row.at(0., 4., words, 22.), plain(name), 15., self.p.ink);
        self.label(row.at(0., 26., words, 20.), more, 12., self.p.muted);
        let button = row.at(row.w - 88., 9., 88., 34.);
        self.button(button, says, Action::Lent(press), false);
        self.s.quad(row.band(51., 1.), 0., self.p.line);
    }
}

impl Render for Lend {
    type Action = u64;
    fn mounted(&mut self, redraw: Redraw) {
        let changes = self.app.backend.changes();
        self.app.watch = Some(Watch::new(changes, redraw.clone()));
        self.app.redraw = Some(redraw.clone());
        if let Err(why) = self.lender.open(redraw.clone()) {
            *self.shut.lock().unwrap_or_else(|e| e.into_inner()) = Some(Sentence::quoted(why));
            self.over = true;
        }
        if let Some(listen) = self.listen.take() {
            let orders = self.orders.clone();
            std::thread::spawn(move || listen(Told { orders, redraw }));
        }
    }
    fn woken(&mut self) -> Changed<u64> {
        let mut all = self.hear();
        if self.orders.end.load(Ordering::Acquire) && !self.over {
            self.lender.close();
            self.over = true;
            all = true;
        }
        if self.orders.show.swap(false, Ordering::AcqRel) {
            self.call_up();
            self.panel.wanted = true;
            all = true;
            if let Err(why) = self.stands_open() {
                self.say(Some(self.panel.window), why);
            }
        }
        if self.orders.look.swap(false, Ordering::AcqRel) {
            self.app.recall();
            all = true;
        }
        if self.app.events.has_changed().unwrap_or(false) {
            self.app.events.borrow_and_update();
            self.app.view = Default::default();
            self.app.words = self.app.backend.words();
            if let Some(desk) = &self.app.desk {
                self.app.terminal_devices = desk.phones();
            }
            all = true;
        }
        let changed = self.listen();
        self.report();
        if all { Changed::All } else { changed }
    }
    fn windows(&self, windows: &mut Windows<u64>) {
        if self.over {
            return;
        }
        // Most of the time nobody has anything to see here, and others can ask all the same.
        windows.keep_running();
        if self.panel.shows() {
            windows.show(self.panel.window, || {
                WindowOptions::new("Athena")
                    .app_id(DESKTOP_ID)
                    .size(420., 330.)
                    .min_size(Some((340., 260.)))
                    .software_first(true)
            });
        }
        // Only loans that `hear` was told of are named here.
        self.lender.windows(windows, |loan| {
            let one = self.lent.iter().find(|one| one.loan.id == loan);
            one.map_or(u64::MAX, |one| one.window)
        });
    }
    fn in_window(&mut self, window: Option<u64>) {
        self.at = window;
    }
    fn close_asked(&mut self) -> bool {
        // Whether the panel goes is said by what is left to ask in it.
        let panel = self.on_panel();
        if panel {
            self.put_away();
            self.report();
        }
        !panel
    }
    fn window_changed(&mut self, state: &WindowState) -> bool {
        let Some(one) = self.at_hand() else {
            return false;
        };
        std::mem::replace(&mut one.around, state.around) != state.around
    }
    fn take_window_command(&mut self) -> Option<WindowCommand> {
        self.at_hand()?.live.as_mut()?.asks.take()
    }
    fn take_window_title(&mut self) -> Option<String> {
        self.at_hand()?.title.take()
    }
    fn caption_height(&self) -> Option<f32> {
        self.on_panel().then_some(54.)
    }
    fn ui_scale(&self, width: f32, height: f32) -> f32 {
        // How large a terminal is in another application is that one's to say.
        if self.on_panel() {
            self.app.sizes.zoom(width, height)
        } else {
            1.
        }
    }
    fn key(&mut self, stroke: &xen::Keystroke<'_>) -> bool {
        let backend = self.app.backend.clone();
        if let Some(one) = self.at_hand() {
            // One that opened in a window with the keyboard is not told that it has that.
            one.focused = true;
        }
        let Some(live) = self.writes() else {
            return false;
        };
        live.stroke(stroke, backend.as_ref()).unwrap_or_else(|why| {
            self.say(self.at, why);
            true
        })
    }
    fn pasted(&mut self, text: &str) -> bool {
        let Some(live) = self.writes() else {
            return false;
        };
        if let Err(why) = live.pasted(text) {
            self.say(self.at, why);
        }
        true
    }
    fn files_hovered(&mut self, hover: Option<FileHover>) -> bool {
        // Their names mean nothing on another device.
        let one = self.at_hand().filter(|one| one.on.is_none());
        let live = one.and_then(|one| one.live.as_ref());
        hover.is_some() && live.is_some_and(|live| !live.has_ended())
    }
    fn files_dropped(&mut self, paths: &[PathBuf], _: (f32, f32)) -> bool {
        let one = self.at_hand().filter(|one| one.on.is_none());
        let Some(live) = one.and_then(|one| one.live.as_mut()) else {
            return false;
        };
        if let Err(why) = live.given(paths) {
            self.say(self.at, why);
        }
        true
    }
    fn focus_changed(&mut self, focused: bool) -> bool {
        if self.on_panel() {
            self.panel.focused = focused;
            return false;
        }
        if focused {
            self.look_around();
        }
        // Its cursor says where the keys go.
        let one = self.at_hand().map(|one| one.focused = focused);
        one.is_some()
    }
    fn editor(&mut self) -> Option<(u64, &mut Editor)> {
        self.writes()?.focused_editor(true)
    }
    fn event(&mut self, id: u64, event: UiEvent) -> bool {
        let done = match event {
            UiEvent::Press => {
                let actions = if self.on_panel() {
                    &self.panel.actions
                } else if let Some(one) = self.at_hand() {
                    &one.actions
                } else {
                    return false;
                };
                let pressed = actions.current.iter().find(|(target, _)| *target == id);
                let Some(action) = pressed.map(|(_, action)| action.clone()) else {
                    return false;
                };
                self.act(action)
            }
            UiEvent::Scroll(by) if self.on_panel() => {
                let (old, limit) = (self.panel.offset, self.panel.limit);
                self.panel.offset = match by {
                    Scroll::Lines(y) => old + y * 42.,
                    Scroll::Pixels(y) => old + y,
                    Scroll::Pages(y) => old + y * 180.,
                    Scroll::Home => 0.,
                    Scroll::End => limit,
                }
                .clamp(0., limit);
                return old != self.panel.offset;
            }
            UiEvent::Scroll(by) => {
                let Some(one) = self.at_hand() else {
                    return false;
                };
                if one.choosing.is_some() {
                    return id == 2 && one.list.scroll(by);
                }
                return one.live.as_mut().is_some_and(|live| live.scroll(by));
            }
            UiEvent::Button(input) => {
                let live = self.at_hand().and_then(|one| one.live.as_mut());
                return live.is_some_and(|live| live.button(&input));
            }
            UiEvent::Input(input) => {
                let Some(live) = self.at_hand().and_then(|one| one.live.as_mut()) else {
                    return false;
                };
                live.edited(input)
            }
            _ => return false,
        };
        if let Err(why) = done {
            self.say(self.at, why);
        }
        self.report();
        true
    }
    fn render(&mut self, s: &mut Scene<u64>, r: Rect) -> Option<Duration> {
        s.text_scale = self.app.sizes.text(s.ui_scale);
        if let Some(symbols) = &self.app.assets.symbols {
            symbols.fallback(s);
        }
        self.app.assets.icons.fallback(s);
        if self.on_panel() {
            self.paint_panel(s, r);
        } else {
            self.paint_terminal(s, r);
        }
        None
    }
}
