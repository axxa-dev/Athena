//! One Xen application for both platforms. Platform services stay behind Backend.
mod actions;
mod catalog;
mod controls;
mod devices;
mod diagnostics;
mod live;
mod menu;
mod mobile;
mod notices;
mod scale;
use notices::{Kind, Notices};
mod settings;
mod support;
mod terminal;
#[cfg(test)]
mod tests;
mod window;
use crate::{
    desktop::{DesktopBackend, PhoneLink, PhonePairing},
    layout::{CardId, Layout},
    *,
};
use controls::{Assets, Ui};
use std::{sync::Arc, time::Duration};
use xen::{
    DragPhase, Editor, Element, Event as UiEvent, Input, InputKind, Key, Rect, Redraw, Render,
    Scene, Scroll, Touch, TouchPhase,
};
use xen_terminal::Key as TermKey;

/// The identity the desktop knows this window by: the Wayland `app_id` and the X11 class. It names the desktop entry
/// (`ro.athena.Desktop.desktop`, `StartupWMClass`) and the icon the installer places, so the window shows as Athena with
/// its icon instead of as an unknown application.
#[cfg(not(target_os = "android"))]
pub const DESKTOP_ID: &str = "ro.athena.Desktop";
#[cfg(not(target_os = "android"))]
pub fn desktop(backend: Arc<dyn DesktopBackend>) -> Result<(), String> {
    backend.observe(crate::desktop::Feed::Devices);
    let app = App::new(
        Arc::new(crate::desktop::Bridge(backend.clone())),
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
        Arc::new(crate::desktop::Bridge(backend.clone())),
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
}
impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Devices => "Devices",
            Self::Terminal => "Terminal",
            Self::Console => "Console",
            Self::Computer => "Computer",
            Self::Connect => "Connect",
            Self::Access => "Access",
            Self::Activity => "Activity",
            Self::Device => "Device",
            Self::About => "About",
            Self::Licences => "Licences",
            Self::Diagnostics => "Diagnostics",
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
            _ => "",
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
enum Field {
    Add,
    Name,
    Rename(String),
    Relay,
    Search,
    Command,
    Accent,
    /// The words the console's log tab shows lines with.
    LogSearch,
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
    Confirm(String, Box<Action>),
    Accept,
    Cancel,
    Host(bool),
    Copy(String),
    Edit(Field, String),
    Submit,
    CloseField,
    Expand(String),
    /// The terminal of the device Athena runs on.
    OwnTerminal,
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
    Url(&'static str),
    Access(AccessTab),
    Sort(AccessSort),
    Revoke(DeviceId),
    RevokeApp(AppId),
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
    fn confirm(self, prompt: impl Into<String>) -> Self {
        Self::Confirm(prompt.into(), Box::new(self))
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
    fn new(mut changes: tokio::sync::watch::Receiver<u64>, redraw: Redraw) -> Self {
        let (cancel, mut done) = tokio::sync::oneshot::channel();
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("watch runtime");
            runtime.block_on(async{loop{tokio::select!{_=&mut done=>break,result=changes.changed()=>{if result.is_err(){break;}redraw.request();}}}});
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
    switches: std::cell::RefCell<std::collections::HashMap<&'static str, xen::Transition>>,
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
    confirm: Option<(String, Action)>,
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
    picking: Option<tokio::sync::oneshot::Receiver<Result<Option<Vec<u8>>, String>>>,
    background: bool,
    startup: Result<bool, String>,
}
fn initial_layout() -> Layout {
    let mut layout = Layout::default();
    layout.place(CardId::Phones, 0);
    layout
}
impl App {
    fn new(b: Arc<dyn Backend>, desk: Option<Arc<dyn DesktopBackend>>) -> Result<Self, String> {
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
        let motion = Motion::from_id(&pref(Motion::PREFERENCE)).unwrap_or_default();
        let access = AccessTab::from_id(&pref(AccessTab::PREFERENCE)).unwrap_or_default();
        let ligatures = pref("terminal.ligatures") != "off";
        let saved = pref("terminal.font");
        let font = match saved.as_str() {
            "fira" => "fira",
            "custom" => "custom",
            "system" => "system",
            s if s.starts_with("family:") => "installed",
            _ => "jetbrains",
        };
        let left = pref("switch_side") == "left";
        let background = b.preference("background").map_or(cfg!(unix), |v| v == "on");
        let startup = if b.is_computer() {
            desk.as_ref().unwrap().startup()
        } else {
            Err("Unavailable".into())
        };
        let mut assets = Assets::new(b.as_ref())?;
        if let Some(name) = saved.strip_prefix("family:") {
            assets.installed = Some(name.to_owned());
        }
        Ok(Self {
            renderer: settings::renderer_from_id(&pref("renderer")),
            renderer_status: None,
            renderer_change: None,
            diagnostic_summary: String::new(),
            compositions: 0,
            longest_composition: Duration::ZERO,
            frame_start: None,
            frames: 0,
            longest_frame: Duration::ZERO,
            events: b.changes(),
            sizes: scale::Sizes::load(b.as_ref()),
            max_ui: 200,
            scaling: None,
            thumb_drag: None,
            rail: Default::default(),
            default_shell: !b.is_computer() && pref("terminal.shell") == "default",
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
            motion,
            view: Default::default(),
            left,
            ligatures,
            font,
            picking: None,
            background,
            startup,
        })
    }
    fn open_field(&mut self, field: Field, editor: Editor) {
        self.field_target = editor_target();
        self.field = Some((field, editor));
    }
    fn pages(&self) -> [Page; 4] {
        if self.backend.is_computer() {
            [Page::Devices, Page::Terminal, Page::Console, Page::Computer]
        } else {
            [Page::Connect, Page::Access, Page::Activity, Page::Device]
        }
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
    fn go(&mut self, page: Page) {
        self.view = Default::default();
        if let Some(desk) = &self.desk {
            use crate::desktop::Feed;
            desk.observe(match page {
                Page::Devices => Feed::Devices,
                Page::Terminal => Feed::Terminal,
                Page::Console => Feed::Console,
                Page::Computer => Feed::Computer,
                _ => Feed::Profile,
            });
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
        if self.backend.is_computer() {
            self.go(match self.page {
                Page::Licences => Page::About,
                Page::Diagnostics => Page::Computer,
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
    fn focus_changed(&mut self, focused: bool) -> bool {
        !focused && self.exit_until.take().is_some()
    }
    fn take_window_command(&mut self) -> Option<xen::WindowCommand> {
        self.window_command.take()
    }
    fn mounted(&mut self, redraw: Redraw) {
        self.redraw = Some(redraw.clone());
        self.watch = Some(Watch::new(self.backend.changes(), redraw));
    }
    fn native_ime(&self) -> bool {
        cfg!(target_os = "android")
    }
    #[cfg(not(target_os = "android"))]
    fn key(&mut self, stroke: &xen::Keystroke<'_>) -> bool {
        self.live_key(stroke)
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
        self.poll_font();
        if self.events.has_changed().unwrap_or(false) {
            self.events.borrow_and_update();
            self.view = Default::default();
            self.notices.requests(
                self.backend.device_requests().len()
                    + self
                        .view
                        .requests
                        .get_or_init(|| self.backend.app_requests())
                        .len(),
            );
        }
        self.max_ui = scale::Sizes::max_ui(r.w * s.ui_scale, r.h * s.ui_scale);
        s.text_scale = self.sizes.text(s.ui_scale);
        if let Some(f) = &self.assets.symbols {
            f.fallback(s);
        }
        self.assets.icons.fallback(s);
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
                    Field::Name | Field::Rename(_) | Field::Search | Field::LogSearch,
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
        if self.page == Page::Terminal {
            self.assets.terminal_fallback(s);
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
