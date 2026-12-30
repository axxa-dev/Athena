//! One Xen application for both platforms. Platform services stay behind Backend.
mod actions;
mod catalog;
mod controls;
mod devices;
mod diagnostics;
mod extensions;
#[cfg(target_os = "linux")]
mod lend;
mod live;
mod menu;
mod mobile;
mod notices;
mod permissions;
mod scale;
mod seek;
use notices::{Kind, Notices};
mod settings;
#[cfg(not(target_os = "android"))]
mod shortcuts;
mod support;
mod terminal;
#[cfg(test)]
mod tests;
mod updates;
mod window;
use crate::{
    desktop::{Called, DesktopBackend, Matter, PhoneLink, PhonePairing},
    layout::{CardId, Layout},
    text::{Text, plain, t},
    *,
};
use controls::{Assets, Ui};
#[cfg(target_os = "linux")]
pub use lend::{Lends, Told, lend, was_called};
use std::{sync::Arc, time::Duration};
pub use xen::Handover;
use xen::{
    DragPhase, Editor, Element, Event as UiEvent, Input, InputKind, Key, Rect, Redraw, Render,
    Scene, Scroll, Touch, TouchPhase,
};
use xen_terminal::Key as TermKey;

/// The identity the desktop knows this window by: the Wayland `app_id` and the X11 class. It names the desktop entry
/// (`dev.axxa.Athena.desktop`, `StartupWMClass`) and the icon the installer places, so the window shows as Athena with
/// its icon instead of as an unknown application.
#[cfg(not(target_os = "android"))]
pub const DESKTOP_ID: &str = "dev.axxa.Athena";
#[cfg(not(target_os = "android"))]
pub fn desktop(backend: Arc<dyn DesktopBackend>) -> Result<(), String> {
    backend.observe(crate::desktop::Feed::Devices);
    let app = App::new(
        Arc::new(crate::desktop::Bridge::new(backend.clone())),
        Some(backend),
    )?;
    xen::run_with_options(
        xen::WindowOptions::new("Athena")
            .app_id(DESKTOP_ID)
            .renderer(app.renderer),
        app,
    )
}
/// What [`preview`] draws.
#[doc(hidden)]
#[cfg(not(target_os = "android"))]
pub enum Preview {
    Console {
        log: bool,
    },
    /// The list of devices, with the menu of the one with this key open.
    Devices {
        menu: String,
    },
    /// The terminal, with the choice of device open or not.
    Terminal {
        menu: bool,
    },
    /// This computer's page, with this dropdown open.
    Computer {
        menu: String,
    },
    /// The same while this is looked for.
    Sought(String),
    Shortcuts,
    Diagnostics,
    Extensions,
    /// One of them.
    Extension(String),
    /// A page of what is read about the one that is offered.
    Offered(usize),
    Permissions,
    Appearance,
    Languages,
    /// A page of one, for this computer or for the device with this key, after this was done on it.
    Opened {
        id: String,
        page: String,
        device: Option<String>,
        calls: Vec<athena_plugin_api::Call>,
    },
}
/// One page of the desktop window, drawn once without a screen: what a test of a backend looks at.
#[doc(hidden)]
#[cfg(not(target_os = "android"))]
pub fn preview(
    backend: Arc<dyn DesktopBackend>,
    what: Preview,
    width: u32,
    height: u32,
) -> Result<Vec<u32>, String> {
    let mut app = App::new(
        Arc::new(crate::desktop::Bridge::new(backend.clone())),
        Some(backend),
    )?;
    match what {
        Preview::Console { log } => {
            app.go(Page::Console);
            app.console_log = log;
        }
        Preview::Devices { menu } => {
            app.go(Page::Devices);
            app.apply(Action::Expand(menu));
        }
        Preview::Terminal { menu } => {
            app.go(Page::Terminal);
            if menu {
                app.apply(Action::Expand("targets".to_owned()));
            }
        }
        Preview::Computer { menu } => {
            app.go(Page::Computer);
            app.apply(Action::Expand(menu));
        }
        Preview::Sought(words) => {
            app.go(Page::Computer);
            app.sought = words;
        }
        Preview::Shortcuts => app.go(Page::Shortcuts),
        Preview::Diagnostics => app.go(Page::Diagnostics),
        Preview::Extensions => app.go(Page::Extensions),
        Preview::Extension(id) => app.apply(Action::Extend(extensions::Extend::Show(id))),
        Preview::Offered(page) => app.preview_offered(page),
        Preview::Permissions => app.preview_permissions(),
        Preview::Appearance => app.go(Page::Appearance),
        Preview::Languages => app.go(Page::Languages),
        Preview::Opened {
            id,
            page,
            device,
            calls,
        } => app.preview_opened(id, page, device, calls),
    }
    let mut window = xen::Headless::new(app, width, height);
    window.frame();
    window.advance(Duration::from_secs(2));
    window.frame();
    Ok(window.pixels().to_vec())
}
#[cfg(target_os = "android")]
pub fn android(backend: Arc<dyn Backend>, android: xen::AndroidApp) -> Result<(), String> {
    let desk = backend.desk();
    let app = App::new(backend, desk)?;
    xen::run_with_renderer("Athena", app.renderer, app, android)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TerminalChoice {
    /// The device Athena runs on.
    Own,
    /// A paired one, by its key.
    Device(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Devices,
    Terminal,
    Console,
    Computer,
    Connect,
    Access,
    Activity,
    Device,
    About,
    Licences,
    Diagnostics,
    /// What keys do.
    #[cfg(not(target_os = "android"))]
    Shortcuts,
    /// Which extensions there are.
    Extensions,
    /// One of them.
    Extension,
    /// A page of one, open.
    Opened,
    /// What each of them may do, and did.
    Permissions,
    /// How everything looks.
    Appearance,
    /// What everything is written in.
    Languages,
}
impl Page {
    fn name(self) -> Sentence {
        match self {
            Self::Devices => t!("Devices"),
            Self::Terminal => t!("Terminal"),
            Self::Console => t!("Console"),
            Self::Computer => t!("Computer"),
            Self::Connect => t!("Connect"),
            Self::Access => t!("Access"),
            Self::Activity => t!("Activity"),
            Self::Device => t!("Device"),
            Self::About => t!("About"),
            Self::Licences => t!("Licences"),
            Self::Diagnostics => t!("Diagnostics"),
            #[cfg(not(target_os = "android"))]
            Self::Shortcuts => t!("Shortcuts"),
            Self::Extensions | Self::Extension | Self::Opened => t!("Extensions"),
            Self::Permissions => t!("Permissions"),
            Self::Appearance => t!("Appearance"),
            Self::Languages => t!("Languages"),
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Devices | Self::Device => "",
            Self::Terminal => "",
            Self::Console => "",
            Self::Computer => "",
            Self::Access => "",
            Self::Activity => "",
            Self::Extensions | Self::Extension | Self::Opened => "",
            Self::Permissions => "",
            Self::Appearance => "",
            Self::Languages => "",
            _ => "",
        }
    }
}
/// Where the page that the person made is kept while another one is chosen.
const OWN_PAGE: &str = "theme.own";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shade {
    Background,
    Text,
}
#[derive(Clone, PartialEq, Eq)]
enum Field {
    Add,
    Name,
    Rename(String),
    Relay,
    Search,
    /// What is looked for among the settings.
    Settings,
    Command,
    Accent,
    /// The background of a page of one's own, or its text.
    Page(Shade),
    /// A theme that somebody passed on.
    Theme,
    /// The words the console's log tab shows lines with.
    LogSearch,
    /// One on the page of an extension, by what that calls it.
    Extension(String),
}
#[derive(Clone, PartialEq, Eq)]
enum Peer {
    Out(String),
    Incoming(DeviceId),
}
#[derive(Clone, PartialEq, Eq)]
enum Phone {
    Connect,
    Disconnect,
    Pair,
    Forget,
    Target,
    Terminal,
    Picture,
    ClearPicture,
    Nearby,
}
#[derive(Clone, PartialEq, Eq)]
enum Action {
    Window(xen::WindowCommand),
    Renderer(xen::Renderer),
    RefreshDiagnostics,
    CopyDiagnostics,
    Failure(FailureStep),
    CopyFailure(String),
    Update(UpdateStep),
    Extend(extensions::Extend),
    Scale(scale::Track),
    Scrollbar {
        top: i32,
        height: i32,
        thumb: i32,
    },
    ResetSize(scale::Axis),
    Separate(bool),
    Reconnect,
    CommandMode(bool),
    Terminal(TermKey),
    PlainInput,
    Attach,
    Dictate,
    Nav(Page),
    Fold,
    Back,
    ClearNotice(u64),
    ClearNotices,
    ViewNotice(u64, Page, bool),
    Confirm(Sentence, Box<Action>),
    Accept,
    Cancel,
    Host(bool),
    Copy(String),
    Edit(Field, String),
    Submit,
    CloseField,
    /// Look for nothing among the settings any more.
    StopSeeking,
    /// The next key is the new one of this shortcut.
    #[cfg(not(target_os = "android"))]
    Rekey(&'static str),
    /// Its own key again, for one or for all of them.
    #[cfg(not(target_os = "android"))]
    OwnKeys(Option<&'static str>),
    Expand(String),
    /// The terminal of the device Athena runs on.
    OwnTerminal,
    /// Let other applications ask for the terminal (true) or not.
    Lending(bool),
    /// Show the window for other applications.
    Applications,
    /// What is pressed in that window.
    #[cfg(target_os = "linux")]
    Lent(lend::Press),
    Phone(String, Phone),
    Tap(Peer, Vec<u8>, u8),
    Answer(Peer, Option<Vec<u8>>),
    ClearSequence,
    History(bool),
    Suggest(String),
    Stop(u64),
    ClearRuns,
    ClearConsole,
    CopyConsole,
    /// Show the followed phone's log (true) or Athena's events.
    ConsoleLog(bool),
    /// Follow the log of a phone, by key, or stop following.
    FollowLog(Option<String>),
    /// The least priority of the log lines shown: 0 every line, 1 information, 2 warnings, 3 errors.
    LogLevel(u8),
    /// Freeze the shown log (true) or let it run.
    PauseLog(bool),
    ClearLog,
    Appearance(Appearance),
    Language(LanguageStep),
    Accent(Accent),
    Motion(Motion),
    Preference(&'static str, &'static str),
    Font(&'static str),
    InstalledFont(String),
    PickFont,
    Picture,
    ClearPicture,
    Reset,
    Startup(bool),
    Network(NetworkChoices),
    Url(String),
    Access(AccessTab),
    Sort(AccessSort),
    Revoke(DeviceId),
    RevokeService(DeviceId, String),
    RevokeApp(AppId),
    RevokeAppLink(AppLinkRow),
    Grant(AppId, Allow),
    Dismiss(AppId),
    ClearActivity,
    Start(StartMethod),
    StopService,
    PairService,
    Overlay,
    Battery,
    BatteryManager,
    Restore,
    OpenManager(String),
    StopRivals,
    Flag(Flag, bool),
    /// Held: the card lifts and follows the finger; the cards stay in arranging until Done.
    Lift(CardId),
    /// While arranging: 2 sends the card to the other page, 0 hides or shows it.
    Arrange(CardId, i8),
    ResetLayout,
    DoneArranging,
}
impl Action {
    fn confirm(self, prompt: Sentence) -> Self {
        Self::Confirm(prompt, Box::new(self))
    }
}

// Editor lifetimes are independent of frame-local controls and of scroll areas 0..=2.
fn editor_target() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

// A pointer-down stays tied to the same semantic operation across asynchronous
// list changes. A row index alone can refer to a different device on release.
#[derive(Default)]
struct Actions {
    next: u64,
    old: Vec<(u64, Action)>,
    current: Vec<(u64, Action)>,
}
impl Actions {
    fn begin(&mut self) {
        std::mem::swap(&mut self.old, &mut self.current);
        self.current.clear();
    }
    fn bind(&mut self, action: Action) -> u64 {
        let id = if let Some(i) = self.old.iter().position(|(_, a)| *a == action) {
            // The navigation row and profile both open Computer. Preserve the
            // order of equal actions so a redraw cannot swap their hit IDs.
            self.old.remove(i).0
        } else {
            self.next += 1;
            self.next + 2
        };
        self.current.push((id, action));
        id
    }
}

#[test]
fn duplicate_controls_keep_their_own_press_across_redraws() {
    let mut ids = Actions::default();
    let mut frame = || {
        ids.begin();
        ids.bind(Action::Fold);
        let row = ids.bind(Action::Nav(Page::Computer));
        let profile = ids.bind(Action::Nav(Page::Computer));
        (row, profile)
    };
    let original = frame();
    assert_ne!(original.0, original.1);
    assert_eq!(frame(), original);
    assert_eq!(frame(), original);
}
struct Watch {
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Watch {
    /// Calls `redraw` at a change of any of `changes`, until all of them are gone.
    fn new(
        changes: Vec<tokio::sync::watch::Receiver<u64>>,
        redraw: impl Fn() + Send + 'static,
    ) -> Self {
        let (cancel, mut done) = tokio::sync::oneshot::channel();
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("watch runtime");
            runtime.block_on(async {
                let each = changes.into_iter().map(|mut changes| {
                    let redraw = &redraw;
                    Box::pin(async move {
                        while changes.changed().await.is_ok() {
                            redraw();
                        }
                    })
                });
                let mut each: Vec<_> = each.collect();
                let all = std::future::poll_fn(|context| {
                    each.retain_mut(|one| one.as_mut().poll(context).is_pending());
                    match each.is_empty() {
                        true => std::task::Poll::Ready(()),
                        false => std::task::Poll::Pending,
                    }
                });
                tokio::select! {
                    _ = &mut done => {}
                    () = all => {}
                }
            });
        });
        Self {
            cancel: Some(cancel),
            thread: Some(thread),
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.cancel.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
#[derive(Clone, Copy)]
struct ThumbDrag {
    origin: f32,
    travel: f32,
}
impl ThumbDrag {
    fn new(y: f32, top: f32, height: f32, thumb: f32, fraction: f32) -> Self {
        let travel = (height - thumb).max(1.);
        let grip = y - top - fraction * travel;
        Self {
            origin: top
                + if (0.0..=thumb).contains(&grip) {
                    grip
                } else {
                    thumb * 0.5
                },
            travel,
        }
    }
    fn fraction(self, y: f32) -> f32 {
        ((y - self.origin) / self.travel).clamp(0., 1.)
    }
}
struct App {
    backend: Arc<dyn Backend>,
    /// What everything is written in.
    words: Words,
    desk: Option<Arc<dyn DesktopBackend>>,
    assets: Assets,
    page: Page,
    navigation: Vec<Page>,
    exit_until: Option<std::time::Instant>,
    fold: Option<bool>,
    sizes: scale::Sizes,
    renderer: xen::Renderer,
    renderer_status: Option<xen::RendererStatus>,
    renderer_change: Option<xen::Renderer>,
    diagnostic_summary: String,
    watchdog: Option<Arc<incidents::Watchdog>>,
    /// The frame under way.
    drawing: Option<incidents::Work>,
    compositions: u64,
    longest_composition: Duration,
    frame_start: Option<std::time::Instant>,
    frames: u64,
    longest_frame: Duration,
    max_ui: u16,
    scaling: Option<(scale::Track, scale::Sizes)>,
    thumb_drag: Option<ThumbDrag>,
    rail: std::cell::RefCell<xen::Transition>,
    window_command: Option<xen::WindowCommand>,
    compact: bool,
    narrow: bool,
    overlay: bool,
    offset: f32,
    limit: f32,
    viewport: f32,
    font_list: std::cell::RefCell<xen::ListState>,
    menu_list: std::cell::RefCell<xen::ListState>,
    terminal_devices: Vec<crate::desktop::PhoneItem>,
    marker: xen_kit::motion::Marker,
    switches: std::cell::RefCell<std::collections::HashMap<String, xen::Transition>>,
    actions: Actions,
    watch: Option<Watch>,
    notices: Notices,
    events: tokio::sync::watch::Receiver<u64>,
    entered: Option<std::time::Instant>,
    expanded_at: Option<std::time::Instant>,
    live: Option<live::Live>,
    terminal_target: Option<(String, String)>,
    /// Whose terminal it is: settled when the terminal is first shown, and then only by choice. When that device goes away the
    /// terminal must not become another one's under the hands of whoever types.
    terminal_choice: Option<TerminalChoice>,
    redraw: Option<Redraw>,
    /// The window has the keyboard.
    focused: bool,
    confirm: Option<(Sentence, Action)>,
    expanded: Option<String>,
    sequence: Option<(Peer, Vec<u8>, Vec<u8>)>,
    field: Option<(Field, Editor)>,
    field_target: u64,
    history: Option<usize>,
    commands: bool,
    default_shell: bool,
    follow: bool,
    draft: String,
    access: AccessTab,
    sort: AccessSort,
    query: String,
    /// What is looked for among the settings.
    sought: String,
    #[cfg(not(target_os = "android"))]
    keys: shortcuts::Keys,
    /// The shortcut that waits for its new key.
    #[cfg(not(target_os = "android"))]
    rekeying: Option<&'static str>,
    #[cfg(not(target_os = "android"))]
    fullscreen: bool,
    /// The console shows the followed phone's log rather than Athena's events.
    console_log: bool,
    log_level: u8,
    log_query: String,
    /// The log as it was when the person paused it.
    log_paused: Option<Vec<crate::desktop::ConsoleItem>>,
    layout: Layout,
    /// Cards show where they can go (other page, hide) and hidden cards wait at the page's foot, entered by holding a card.
    arranging: bool,
    /// The card following the finger.
    lifted: Option<CardId>,
    /// Each drawn card's top and bottom in the last frame, in scene pixels, for the lifted card to pass its neighbours.
    card_spans: std::cell::RefCell<Vec<(CardId, f32, f32)>>,
    /// Where the finger lifted the card and where it is now, in scene pixels; the origin moves with each place passed.
    drag_y: (f32, f32),
    /// Where the console header left room for the device picker this frame.
    picker_slot: std::cell::Cell<Option<Rect>>,
    motion: Motion,
    view: mobile::ViewData,
    left: bool,
    ligatures: bool,
    font: &'static str,
    picking: Option<tokio::sync::oneshot::Receiver<Result<Option<Vec<u8>>, Sentence>>>,
    /// The page the person made, also while another one is chosen.
    own: Option<theme::Own>,
    background: bool,
    /// The person is told on the desktop of what waits for them.
    announced: bool,
    startup: Result<bool, Sentence>,
    extended: extensions::Extended,
    /// The newer Athena that was told of last, and what of it.
    told_update: Option<(std::mem::Discriminant<UpdateStage>, String)>,
}
fn initial_layout() -> Layout {
    let mut layout = Layout::default();
    layout.place(CardId::Phones, 0);
    layout
}
impl App {
    fn new(b: Arc<dyn Backend>, desk: Option<Arc<dyn DesktopBackend>>) -> Result<Self, Sentence> {
        let page = if b.is_computer() {
            Page::Devices
        } else {
            Page::Connect
        };
        let pref = |key| b.preference(key).unwrap_or_default();
        let layout = b
            .preference(Layout::PREFERENCE)
            .filter(|line| !line.is_empty())
            .map_or_else(initial_layout, |line| Layout::from_line(&line));
        let access = AccessTab::from_id(&pref(AccessTab::PREFERENCE)).unwrap_or_default();
        let background = b.preference("background").map_or(cfg!(unix), |v| v == "on");
        let announced = b.preference("announce").is_none_or(|v| v == "on");
        let startup = if b.is_computer() {
            desk.as_ref().unwrap().startup()
        } else {
            Err(t!("Unavailable"))
        };
        let assets = Assets::new()?;
        let mut app = Self {
            renderer: settings::renderer_from_id(&pref("renderer")),
            renderer_status: None,
            renderer_change: None,
            diagnostic_summary: String::new(),
            watchdog: b.watchdog(),
            drawing: None,
            compositions: 0,
            longest_composition: Duration::ZERO,
            frame_start: None,
            frames: 0,
            longest_frame: Duration::ZERO,
            events: b.changes(),
            sizes: Default::default(),
            max_ui: 200,
            scaling: None,
            thumb_drag: None,
            rail: Default::default(),
            default_shell: !b.is_computer() && pref("terminal.shell") == "default",
            words: b.words(),
            backend: b,
            desk,
            assets,
            page,
            navigation: Vec::new(),
            exit_until: None,
            fold: None,
            window_command: None,
            compact: false,
            narrow: false,
            overlay: false,
            offset: 0.,
            limit: 0.,
            viewport: 0.,
            font_list: Default::default(),
            menu_list: Default::default(),
            terminal_devices: Vec::new(),
            marker: Default::default(),
            switches: Default::default(),
            actions: Default::default(),
            watch: None,
            notices: Notices::default(),
            entered: None,
            expanded_at: None,
            live: None,
            terminal_target: None,
            terminal_choice: None,
            redraw: None,
            focused: false,
            confirm: None,
            expanded: None,
            sequence: None,
            field: None,
            field_target: 0,
            history: None,
            commands: false,
            follow: false,
            draft: String::new(),
            access,
            sort: AccessSort::Newest,
            query: String::new(),
            sought: String::new(),
            #[cfg(not(target_os = "android"))]
            keys: Default::default(),
            #[cfg(not(target_os = "android"))]
            rekeying: None,
            #[cfg(not(target_os = "android"))]
            fullscreen: false,
            console_log: false,
            log_level: 0,
            log_query: String::new(),
            log_paused: None,
            layout,
            arranging: false,
            lifted: None,
            card_spans: Default::default(),
            drag_y: (0., 0.),
            picker_slot: Default::default(),
            motion: Default::default(),
            view: Default::default(),
            left: false,
            ligatures: true,
            font: "jetbrains",
            picking: None,
            own: None,
            background,
            announced,
            startup,
            extended: Default::default(),
            told_update: None,
        };
        app.recall();
        Ok(app)
    }
    /// Takes up how the person wants things to look, as it is kept now.
    fn recall(&mut self) {
        let b = self.backend.clone();
        let pref = |key| b.preference(key).unwrap_or_default();
        self.sizes = scale::Sizes::load(b.as_ref());
        #[cfg(not(target_os = "android"))]
        {
            self.keys = shortcuts::Keys::load(b.as_ref());
        }
        self.motion = Motion::from_id(&pref(Motion::PREFERENCE)).unwrap_or_default();
        self.left = pref("switch_side") == "left";
        self.ligatures = pref("terminal.ligatures") != "off";
        self.own = match Appearance::from_id(&pref(OWN_PAGE)) {
            Some(Appearance::Own(own)) => Some(own),
            _ => None,
        };
        let saved = pref("terminal.font");
        self.font = match saved.as_str() {
            "fira" => "fira",
            "custom" => "custom",
            "system" => "system",
            s if s.starts_with("family:") => "installed",
            _ => "jetbrains",
        };
        self.assets.installed = saved.strip_prefix("family:").map(str::to_owned);
        self.assets.custom = (b.fonts())
            .and_then(FontPicker::saved)
            .and_then(|bytes| xen::Typeface::new(bytes).ok());
    }
    fn open_field(&mut self, field: Field, editor: Editor) {
        self.field_target = editor_target();
        self.field = Some((field, editor));
    }
    /// The pages that are always in reach. A phone has room for four.
    fn pages(&self) -> &'static [Page] {
        const COMPUTER: [Page; 8] = [
            Page::Devices,
            Page::Terminal,
            Page::Console,
            Page::Extensions,
            Page::Permissions,
            Page::Appearance,
            Page::Languages,
            Page::Computer,
        ];
        const WITHOUT: [Page; 6] = [
            Page::Devices,
            Page::Terminal,
            Page::Console,
            Page::Appearance,
            Page::Languages,
            Page::Computer,
        ];
        const PHONE: [Page; 4] = [Page::Connect, Page::Access, Page::Activity, Page::Device];
        match (self.backend.is_computer(), self.backend.extensions()) {
            (true, Some(_)) => &COMPUTER,
            (true, None) => &WITHOUT,
            (false, _) => &PHONE,
        }
    }
    /// Work of the window's thread, which is noticed when it does not end.
    fn working(&self, what: &'static str) -> Option<incidents::Work> {
        Some(self.watchdog.as_ref()?.work(what))
    }
    fn reduced_motion(&self) -> bool {
        self.motion.reduced(
            *self
                .view
                .system_motion
                .get_or_init(|| self.backend.reduced_motion()),
        )
    }
    fn duration(&self, ms: u64) -> Duration {
        if self.reduced_motion() {
            Duration::ZERO
        } else {
            Duration::from_millis(ms)
        }
    }
    fn hear_the_call(&mut self) {
        if let Some(called) = self.desk.as_ref().and_then(|desk| desk.called()) {
            self.come_forward(&called);
        }
    }
    /// Brings the window to the front, with what the person is asked. A phone brings it by itself.
    fn come_forward(&mut self, called: &Called) {
        let leave = called.leave.as_deref().and_then(xen::Handover::from_text);
        if let (Some(leave), Some(redraw)) = (leave, &self.redraw) {
            redraw.handed(leave);
        }
        let computer = self.backend.is_computer();
        if computer {
            self.window_command = Some(xen::WindowCommand::Focus);
        }
        match called.matter {
            Matter::Pairing if computer => self.go(Page::Devices),
            Matter::Pairing => self.go(Page::Connect),
            Matter::Update => {
                self.go(Page::Computer);
                // Among all the settings there, as if it was looked for.
                self.sought = CardId::Updates.name().said_in(self.words).into_owned();
            }
        }
    }
    fn go(&mut self, page: Page) {
        self.leave_extension(page);
        self.view = Default::default();
        if let Some(desk) = &self.desk {
            use crate::desktop::Feed;
            desk.observe(match page {
                Page::Devices | Page::Extension | Page::Opened | Page::Permissions => Feed::Devices,
                Page::Terminal => Feed::Terminal,
                Page::Console => Feed::Console,
                Page::Computer | Page::Appearance | Page::Languages => Feed::Computer,
                _ => Feed::Profile,
            });
        }
        if page == Page::Languages {
            // Whoever comes here wants to see which there are now.
            if let Err(why) = self.backend.language(LanguageStep::Look) {
                self.notices.post(why, notices::Kind::Error);
            }
        }
        if page == Page::Diagnostics && self.backend.is_computer() {
            self.read_diagnostics();
        }
        self.overlay = false;
        self.exit_until = None;
        if !self.backend.is_computer() && self.page != page {
            if let Some(live) = &mut self.live {
                live.hide_keyboard();
            }
            // Revisiting a tab pops to it rather than building a cycle of tabs.
            if let Some(i) = self.navigation.iter().position(|p| *p == page) {
                self.navigation.truncate(i);
            } else {
                self.navigation.push(self.page);
            }
        }
        self.page = page;
        self.offset = 0.;
        self.expanded = None;
        self.field = None;
        self.sought.clear();
        #[cfg(not(target_os = "android"))]
        {
            self.rekeying = None;
        }
        if page == Page::Terminal
            && self.backend.is_computer()
            && (self.live.is_none() || self.commands)
        {
            self.open_field(Field::Command, Editor::new(InputKind::Text, ""));
        }
        self.entered = Some(std::time::Instant::now());
        self.confirm = None;
        self.history = None;
        self.follow = matches!(page, Page::Terminal | Page::Console);
    }
    fn back(&mut self) {
        if self.arranging {
            self.arranging = false;
            self.lifted = None;
            return;
        }
        if self.overlay {
            self.overlay = false;
            return;
        }
        if self.targets_open() {
            self.expanded = None;
            return;
        }
        if self.confirm.take().is_some()
            || self.field.take().is_some()
            || self.expanded.take().is_some()
        {
            return;
        }
        if !self.sought.is_empty() {
            self.sought.clear();
            return;
        }
        if self.page == Page::Terminal && self.live.as_ref().is_some_and(|l| l.active(TermKey::Pad))
        {
            self.apply(Action::Terminal(TermKey::Pad));
            return;
        }
        if self.page == Page::Terminal
            && !self.commands
            && !self.backend.is_computer()
            && self
                .live
                .as_ref()
                .is_some_and(|l| l.active(TermKey::Keyboard))
        {
            self.apply(Action::Terminal(TermKey::Keyboard));
            return;
        }
        if self.back_from_extension().is_some() {
            return;
        }
        if self.backend.is_computer() {
            self.go(match self.page {
                Page::Licences => Page::About,
                Page::Diagnostics => Page::Computer,
                #[cfg(not(target_os = "android"))]
                Page::Shortcuts => Page::Computer,
                _ => Page::Devices,
            });
        } else if let Some(page) = self.navigation.last().copied() {
            self.go(page);
        } else if self.page != Page::Connect {
            self.go(Page::Connect);
        } else {
            let now = std::time::Instant::now();
            if self.exit_until.take().is_some_and(|until| now < until) {
                self.window_command = Some(xen::WindowCommand::Close);
            } else {
                self.exit_until = Some(now + Duration::from_secs(2));
            }
        }
    }
}
impl App {
    fn begin_drag(&mut self, action: u64, point: (f32, f32)) -> bool {
        if let Some((_, Action::Scrollbar { top, height, thumb })) =
            self.actions.current.iter().find(|(id, _)| *id == action)
        {
            if self.limit <= 0. {
                return false;
            }
            self.thumb_drag = Some(ThumbDrag::new(
                point.1,
                *top as f32,
                *height as f32,
                *thumb as f32,
                self.offset / self.limit,
            ));
            self.drag(point, false);
            return true;
        }
        self.begin_scale(action, point.0)
    }
    fn drag(&mut self, point: (f32, f32), released: bool) {
        if let Some(drag) = self.thumb_drag {
            self.offset = drag.fraction(point.1) * self.limit;
            self.follow =
                matches!(self.page, Page::Terminal | Page::Console) && self.offset == self.limit;
            if released {
                self.thumb_drag = None;
            }
            return;
        }
        self.move_scale(point.0, released);
    }
    fn cancel_drag(&mut self) {
        self.thumb_drag = None;
        if let Some((_, old)) = self.scaling.take() {
            self.sizes = old;
        }
    }
    fn edited(&mut self, edit: Input) {
        if self.page == Page::Terminal
            && !self.commands
            && self.field.is_none()
            && let Some(live) = &mut self.live
        {
            if let Err(e) = live.edited(edit) {
                self.notices.post(e, Kind::Error);
            }
            return;
        }
        self.handle_edit(edit);
    }
    fn swipe(&mut self, _: u64, dx: f32) -> bool {
        if self.field.is_some() || self.targets_open() {
            return false;
        }
        let pages = self.pages();
        let Some(i) = pages.iter().position(|p| *p == self.page) else {
            return false;
        };
        let Some(next) = pages.get(i.saturating_add_signed(if dx < 0. { 1 } else { -1 })) else {
            return false;
        };
        if self.page == *next {
            return false;
        }
        self.go(*next);
        true
    }
    fn scroll(&mut self, target: u64, by: Scroll) -> bool {
        let dismissed = self.exit_until.take().is_some();
        if self.targets_open() || self.menu_open() {
            return target == 2 && self.menu_list.get_mut().scroll(by);
        }
        if self.page == Page::Terminal
            && !self.commands
            && self.expanded.is_none()
            && let Some(live) = &mut self.live
        {
            return live.scroll(by);
        }
        if target == 1 && self.expanded.as_deref() == Some("fonts") {
            return self.font_list.get_mut().scroll(by);
        }
        let old = self.offset;
        let seeks = |(field, _): &(Field, Editor)| {
            matches!(field, Field::Search | Field::Settings | Field::LogSearch)
        };
        if !self.backend.is_computer() && self.field.as_ref().is_some_and(seeks) {
            // The keyboard goes, and what was found stays.
            self.field = None;
        }
        self.offset = match by {
            Scroll::Lines(y) => old + y * 42.,
            Scroll::Pixels(y) => old + y,
            Scroll::Pages(y) => old + y * self.viewport * 0.9,
            Scroll::Home => 0.,
            Scroll::End => self.limit,
        }
        .clamp(0., self.limit);
        self.follow =
            matches!(self.page, Page::Terminal | Page::Console) && self.offset == self.limit;
        dismissed || old != self.offset
    }
}

impl Render for App {
    type Action = u64;
    fn frame_started(&mut self) {
        self.drawing = self.working("a frame");
        self.frame_start = Some(std::time::Instant::now());
    }
    /// A lifted card follows the finger; letting go keeps where it landed.
    fn touch(&mut self, touch: &Touch) -> bool {
        let Some(card) = self.lifted else {
            return false;
        };
        match touch.phase {
            TouchPhase::Move => self.carry(card, touch.point.1),
            TouchPhase::End | TouchPhase::Cancel => {
                self.lifted = None;
                if let Err(error) = self.keep_layout(self.layout.clone()) {
                    self.notices.post(error, Kind::Error);
                }
            }
            _ => return false,
        }
        true
    }
    fn frame_finished(&mut self) {
        self.drawing = None;
        let Some(start) = self.frame_start.take() else {
            return;
        };
        let elapsed = start.elapsed();
        self.frames = self.frames.saturating_add(1);
        self.longest_frame = self.longest_frame.max(elapsed);
        if elapsed >= Duration::from_millis(100)
            && let Some(desk) = &self.desk
        {
            desk.record_event(athena_api::diagnostics::Event::SlowFrame);
        }
    }
    fn take_renderer_change(&mut self) -> Option<xen::Renderer> {
        self.renderer_change.take()
    }
    fn renderer_changed(&mut self, status: xen::RendererStatus) {
        if let Some(desk) = &self.desk {
            use athena_api::diagnostics::Event;
            if !status.failures.is_empty() {
                desk.record_event(Event::RendererFallback);
            }
            if status.software_adapter {
                desk.record_event(Event::EmulatedAdapter);
            }
            desk.record_event(settings::backend_event(status.active));
        }
        self.renderer_status = Some(status);
    }
    fn ui_scale(&self, width: f32, height: f32) -> f32 {
        self.sizes.zoom(width, height)
    }
    fn caption_height(&self) -> Option<f32> {
        self.backend.is_computer().then_some(54.)
    }
    /// What it is called for is not left for the next frame: a window that is covered or minimized may have none.
    fn woken(&mut self) -> xen::Changed<u64> {
        self.hear_the_call();
        xen::Changed::All
    }
    fn focus_changed(&mut self, focused: bool) -> bool {
        self.focused = focused;
        if let Some(desk) = &self.desk {
            desk.in_front(focused);
        }
        // All that a phone says of a window that is put away is that the keys go elsewhere.
        #[cfg(target_os = "android")]
        self.notices.seen(focused, std::time::Instant::now());
        let gone = !focused && self.exit_until.take().is_some();
        // The cursor of a terminal says where the keys go.
        gone || self.page == Page::Terminal && self.live.is_some()
    }
    #[cfg(not(target_os = "android"))]
    fn window_changed(&mut self, state: &xen::WindowState) -> bool {
        self.fullscreen = state.fullscreen;
        self.notices.seen(state.visible, std::time::Instant::now());
        self.backend.system_is_dark(state.dark)
    }
    fn take_window_command(&mut self) -> Option<xen::WindowCommand> {
        let asked = self.window_command.take();
        asked.or_else(|| self.live.as_mut()?.asks.take())
    }
    fn mounted(&mut self, redraw: Redraw) {
        self.redraw = Some(redraw.clone());
        // On a phone the devices it reaches are kept apart from who may reach it, and each says its own changes.
        let mut changes = vec![self.backend.changes()];
        if !self.backend.is_computer() {
            changes.extend(self.desk.as_ref().map(|desk| desk.changes()));
        }
        self.watch = Some(Watch::new(changes, move || redraw.request()));
        // It may have been opened for that.
        self.hear_the_call();
    }
    fn native_ime(&self) -> bool {
        cfg!(target_os = "android")
    }
    #[cfg(not(target_os = "android"))]
    fn key(&mut self, stroke: &xen::Keystroke<'_>) -> bool {
        let _work = self.working("a key");
        self.shortcut(stroke) || self.live_key(stroke)
    }
    #[cfg(not(target_os = "android"))]
    fn pasted(&mut self, text: &str) -> bool {
        let _work = self.working("something pasted");
        self.live_pasted(text)
    }
    fn editor(&mut self) -> Option<(u64, &mut Editor)> {
        if self.targets_open() {
            return None;
        }
        if self.page == Page::Terminal
            && !self.commands
            && !self.overlay
            && self.confirm.is_none()
            && self.field.is_none()
            && let Some(live) = &mut self.live
        {
            return live.focused_editor(self.backend.is_computer());
        }
        self.field
            .as_mut()
            .map(|(_, editor)| (self.field_target, editor))
    }
    fn event(&mut self, id: u64, event: UiEvent) -> bool {
        let _work = self.working("a press or a letter");
        match event {
            UiEvent::Press => {
                let Some((_, action)) = self
                    .actions
                    .current
                    .iter()
                    .find(|(target, _)| *target == id)
                else {
                    return false;
                };
                let action = action.clone();
                // A choice made in a menu closes it.
                let chosen = self.menu_open() && !matches!(action, Action::Expand(_));
                let menu = self.expanded.clone();
                self.apply(action);
                if chosen && self.expanded == menu {
                    self.expanded = None;
                }
            }
            UiEvent::Scroll(by) => return self.scroll(id, by),
            #[cfg(not(target_os = "android"))]
            UiEvent::Button(input) => return self.live_button(&input),
            UiEvent::Swipe { dx } => return self.swipe(id, dx),
            UiEvent::Hold { point } => {
                let Some((_, Action::Lift(card))) = self
                    .actions
                    .current
                    .iter()
                    .find(|(target, _)| *target == id)
                else {
                    return false;
                };
                self.lifted = Some(*card);
                self.arranging = true;
                self.drag_y = (point.1, point.1);
            }
            UiEvent::Drag(drag) => match drag.phase {
                DragPhase::Start => return self.begin_drag(id, drag.point),
                DragPhase::Move | DragPhase::End => {
                    self.drag(drag.point, drag.phase == DragPhase::End)
                }
                DragPhase::Cancel => self.cancel_drag(),
            },
            UiEvent::Input(input) => {
                if self.editor().is_none_or(|(target, _)| target != id) {
                    return false;
                }
                self.edited(input);
            }
            _ => return false,
        }
        true
    }
    fn render(&mut self, s: &mut Scene<u64>, r: Rect) -> Option<Duration> {
        let _work = self.working("what a frame shows");
        self.poll_font();
        if self.events.has_changed().unwrap_or(false) {
            self.events.borrow_and_update();
            self.view = Default::default();
            self.words = self.backend.words();
            self.look_at_offer();
            self.look_at_updates();
            let devices = self.backend.device_requests().into_iter();
            let mut asking: Vec<_> = devices
                .map(|one| format!("{} {:?}", one.key, one.numbers))
                .collect();
            let applications = || self.backend.app_requests();
            let applications = self.view.requests.get_or_init(applications).iter();
            asking.extend(applications.map(|one| one.id.0.clone()));
            self.notices.requests(asking);
        }
        self.max_ui = scale::Sizes::max_ui(r.w * s.ui_scale, r.h * s.ui_scale);
        s.text_scale = self.sizes.text(s.ui_scale);
        if let Some(f) = &self.assets.symbols {
            f.fallback(s);
        }
        self.assets.icons.fallback(s);
        self.assets.wide.install(s);
        self.narrow = self.backend.is_computer() && r.w < 550.;
        self.overlay &= self.narrow;
        self.compact = self.fold.unwrap_or(r.w < 740.) || self.narrow;
        let body = self.content_bounds(s, r);
        if self.page == Page::Terminal {
            self.sync_terminal(body.inset(12., 2.), s.ui_scale);
            if let Some(live) = &mut self.live
                && live.picking()
            {
                if let Some(result) = self.backend.terminal_result() {
                    if let Err(e) = live.picked(&result) {
                        self.notices.post(e, Kind::Error);
                    }
                } else {
                    s.request_frame_in(Duration::from_millis(120));
                }
            }
        }
        let mut actions = std::mem::take(&mut self.actions);
        actions.begin();
        let mut marker = std::mem::take(&mut self.marker);
        let mut field = self.field.take();
        let mut ui = Ui::new(s, &mut actions, self);
        let (height, viewport) = ui.window(r, body, &mut marker, &mut field);
        // A modal clears earlier controls, but must never disable the window chrome.
        if self.backend.is_computer() {
            ui.caption_buttons(r);
        }
        if self.confirm.is_none() && !self.overlay {
            self.limit = (height - viewport).max(0.);
            self.viewport = viewport;
            if self.offset > self.limit || (self.follow && self.offset != self.limit) {
                self.offset = self.limit;
                s.request_frame_in(Duration::ZERO);
            }
            // The IME shrinks the viewport, sometimes below the active row.
            // Reveal the original editor, rather than tearing it down and
            // making the keyboard expand/collapse the viewport indefinitely.
            if !self.backend.is_computer()
                && let Some((
                    Field::Name
                    | Field::Rename(_)
                    | Field::Search
                    | Field::Settings
                    | Field::LogSearch
                    | Field::Extension(_),
                    editor,
                )) = &field
            {
                let dy = editor.reveal_y(body.inset(0., 8.));
                let offset = (self.offset + dy).clamp(0., self.limit);
                if (offset - self.offset).abs() > 0.5 {
                    self.offset = offset;
                    s.request_frame_in(Duration::ZERO);
                }
            }
        }
        self.field = field;
        self.marker = marker;
        self.actions = actions;
        self.compositions = self.compositions.saturating_add(1);
        let duration = s.now().elapsed();
        self.longest_composition = self.longest_composition.max(duration);
        if self.picking.is_some() {
            Some(Duration::from_millis(120))
        } else {
            None
        }
    }
}
