//! The window on a computer: the phones it reaches, a terminal that runs on the chosen one, a console of what happened (and
//! the phone's own log when the person asks for it), and the computer's own page with the name and picture a phone is
//! shown. The same shell, rail, palettes and cards as on the phone; the pages are a computer's.
//!
//! It knows a [`DesktopBackend`] and nothing else. What the phone's pages also need (appearance, motion, identity, the
//! About card) goes through a [`Bridge`] that answers them from the desktop backend and has nothing for the rest.
use crate::{
    Accent, ActivityRow, Allow, AppId, AppRequest, AppRow, Appearance, Backend, Ctx, DeviceId,
    DeviceRequest, DeviceRow, Face, Flag, Link, NetworkChoices, ServiceInfo, StartMethod,
    chrome::{WINDOW_RADIUS, resize_zones, title_bar, use_maximised},
    completion,
    dock::{Nav, NavItem, Shell},
    screens::{
        Kind, about_card_saying, appearance_card, body, card, chip, confirm_popup, credits_card,
        device_request_card, guests_card, host_card, identity_card, kicker, mono, motion_card,
        name_editor, network_card, notices_card, page, picture_editor, pill_sized, risks_card,
    },
    segments::Segments,
    theme::tint,
    use_ctx,
};
use freya::{icons::lucide, prelude::*, text_edit::*};
use std::{rc::Rc, sync::Arc};

/// Whether a phone is open for `adb`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PhoneLink {
    Off,
    /// Asking it, opening the port, connecting adb: the words say which.
    Opening(String),
    Open {
        serial: String,
    },
    Failed(String),
}

/// Where a pairing with a phone is.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PhonePairing {
    /// Reaching it and making the code.
    Asking,
    /// Both screens show these five numbers, this one in this order: the person taps them in an order they choose, here and
    /// on the phone.
    Choose(Vec<u8>),
    /// This person tapped their sequence; the phone's is still to come.
    Answered,
}

/// Whether a paired device is there, as it says (see `athena_net::presence`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DevicePresence {
    Online,
    /// There, but it sleeps: a phone's screen is off, a computer suspends or its lid is closed.
    Sleeping,
    Offline,
}

/// One phone this computer knows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PhoneItem {
    pub key: String,
    pub name: String,
    pub face: Option<Face>,
    pub link: PhoneLink,
    /// "reached 2 min ago", "never reached".
    pub seen: String,
    /// The terminal and the phone's log speak to this one.
    pub target: bool,
    /// Both people saw the same pairing code: this device may use the phone's ADB until either side unpairs.
    pub paired: bool,
    /// Whether it is there, for a paired device once it was looked for.
    pub presence: Option<DevicePresence>,
    /// A pairing in progress with it.
    pub pairing: Option<PhonePairing>,
    /// It is announced on this network now. One that is not paired yet is then shown among the devices found here.
    pub here: bool,
}

/// A device found on this network that is not kept here yet.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NearbyItem {
    pub key: String,
    /// The name it announced: a claim until it answers.
    pub name: String,
    /// Where it announced it listens, as a person reads it.
    pub address: String,
}

/// A command run in the terminal.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunItem {
    pub id: u64,
    pub phone: String,
    pub line: String,
    pub output: String,
    pub running: bool,
    pub code: Option<i32>,
    pub cut: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineTone {
    Info,
    Good,
    Warn,
    Bad,
    /// A line of the phone's own log.
    Log,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConsoleItem {
    pub when: String,
    pub tone: LineTone,
    pub text: String,
}

/// Everything the computer's window shows and asks for. Calls return at once; what takes time (connecting, a command, a
/// file dialog) is told through [`DesktopBackend::changes`] when it is done.
pub trait DesktopBackend: Send + Sync + 'static {
    /// The user's login entry, separate from the host's network access switch.
    fn startup(&self) -> Result<bool, String> {
        Err("Startup cannot be changed in this preview.".into())
    }
    fn set_startup(&self, _enabled: bool) -> Result<(), String> {
        Err("Startup cannot be changed in this preview.".into())
    }
    fn fonts(&self) -> Option<&dyn crate::FontPicker> {
        None
    }
    /// This computer's key.
    fn identity(&self) -> String;
    fn appearance(&self) -> Appearance;
    fn set_appearance(&self, appearance: Appearance) -> Result<(), String>;
    fn accent(&self) -> Accent;
    fn set_accent(&self, accent: Accent) -> Result<(), String>;
    fn preference(&self, name: &str) -> Option<String>;
    fn set_preference(&self, name: &str, value: &str) -> Result<(), String>;
    fn reduced_motion(&self) -> bool {
        false
    }
    fn open_url(&self, url: &str) -> Result<(), String>;
    fn changes(&self) -> tokio::sync::watch::Receiver<u64>;
    /// Whether the desktop asks for dark windows, when the backend can tell (the toolkit cannot on Linux); `None` leaves it
    /// to the toolkit.
    fn system_dark(&self) -> Option<bool> {
        None
    }
    /// What this window is when it is not the real thing, shown in its title bar ("Demo · read-only").
    fn note(&self) -> Option<&'static str> {
        None
    }

    /// The name and picture a phone is shown.
    fn profile_name(&self) -> String;
    fn profile_face(&self) -> Option<Face>;
    fn set_profile_name(&self, name: &str) -> Result<(), String>;
    /// Ask the person for a picture file and make it the profile's.
    fn choose_profile_picture(&self);
    fn clear_profile_picture(&self) -> Result<(), String>;
    /// Make this computer a new one: a new key, every phone closed.
    fn reset_identity(&self) -> Result<(), String>;

    fn phones(&self) -> Vec<PhoneItem>;
    /// Remember the phone a connect code names.
    fn add_phone(&self, code: &str) -> Result<(), String>;
    fn connect(&self, key: &str);
    fn disconnect(&self, key: &str);
    /// Pair with the phone `key`, beside it: both screens show a code to compare.
    fn pair(&self, key: &str);
    /// The person tapped `sequence` for the pairing with `key` (none: they cancelled).
    fn answer_pairing(&self, key: &str, sequence: Option<Vec<u8>>);
    /// Unpair the phone (it is told to forget this device when it can be reached) and forget it here.
    fn forget(&self, key: &str) -> Result<(), String>;
    /// Ask the device to take this name: its own, kept on it. `Ok` once it was asked; what it answered is said in the
    /// console, and its name here changes when it has changed there.
    fn rename(&self, key: &str, name: &str) -> Result<(), String>;
    /// Ask the person for a picture file and ask the device to wear it.
    fn choose_phone_picture(&self, key: &str);
    /// Ask the device to wear no picture.
    fn clear_phone_picture(&self, key: &str) -> Result<(), String>;
    fn set_target(&self, key: &str);

    /// Run a line on the target phone: a shell command, or `adb …` for it.
    fn run(&self, line: &str) -> Result<(), String>;
    fn stop_run(&self, id: u64);
    /// Newest first.
    fn runs(&self) -> Vec<RunItem>;
    fn clear_runs(&self);
    /// Newest first.
    fn console(&self) -> Vec<ConsoleItem>;
    fn clear_console(&self);
    /// Whether the console follows the target phone's log.
    fn logcat(&self) -> bool;
    fn set_logcat(&self, on: bool) -> Result<(), String>;
    /// The devices found on this network that are not kept here yet. Listening starts the first time this is asked.
    fn nearby(&self) -> Vec<NearbyItem> {
        Vec::new()
    }
    /// Keep the device `key` found on this network, as adding its connect code would.
    fn add_nearby(&self, _key: &str) -> Result<(), String> {
        Err("Nothing is found on the network here.".to_owned())
    }
    /// Whether this computer's host is on: devices beside it can pair, and paired ones run commands here.
    fn host_on(&self) -> bool {
        false
    }
    /// Switch the host on or off; the error is shown as it is.
    fn set_host(&self, _on: bool) -> Result<(), String> {
        Err("This computer cannot host.".to_owned())
    }
    /// Where the running host can be dialled on this network, as `ip:port`.
    fn endpoints(&self) -> Vec<String> {
        Vec::new()
    }
    /// The devices paired with this computer: they run commands here.
    fn guests(&self) -> Vec<DeviceRow> {
        Vec::new()
    }
    fn unpair_guest(&self, _device: &DeviceId) -> Result<(), String> {
        Err("This computer cannot host.".to_owned())
    }
    /// Devices beside this computer that ask to pair with it.
    fn guest_requests(&self) -> Vec<DeviceRequest> {
        Vec::new()
    }
    /// The person tapped `sequence` for the pairing `device` asked for (none: they cancelled).
    fn answer_guest(&self, _device: &DeviceId, _sequence: Option<Vec<u8>>) -> Result<(), String> {
        Err("This computer cannot host.".to_owned())
    }
    /// The person's choices about the network (see [`Backend::network`]); `None` where there are none.
    fn network(&self) -> Option<NetworkChoices> {
        None
    }
    /// See [`Backend::set_network`].
    fn set_network(&self, _choices: &NetworkChoices) -> Result<bool, String> {
        Err("This computer cannot host.".to_owned())
    }
}

/// The desktop backend, shared; equal when it is the same one.
#[derive(Clone)]
pub struct DeskLink(pub Arc<dyn DesktopBackend>);

impl PartialEq for DeskLink {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The phone pages' backend, answered from the desktop's: what a computer has (appearance, motion, identity, a browser and
/// a clipboard) is its own, and what only a phone has is empty or refused.
struct Bridge(Arc<dyn DesktopBackend>);

impl Backend for Bridge {
    fn fonts(&self) -> Option<&dyn crate::FontPicker> {
        self.0.fonts()
    }
    fn identity(&self) -> String {
        self.0.identity()
    }
    fn host_on(&self) -> bool {
        self.0.host_on()
    }
    fn set_host(&self, on: bool) -> Result<(), String> {
        self.0.set_host(on)
    }
    fn connect_code(&self) -> Option<String> {
        None
    }
    fn endpoints(&self) -> Vec<String> {
        self.0.endpoints()
    }
    fn devices(&self) -> Vec<DeviceRow> {
        self.0.guests()
    }
    fn revoke_device(&self, device: &DeviceId) -> Result<(), String> {
        self.0.unpair_guest(device)
    }
    fn device_requests(&self) -> Vec<DeviceRequest> {
        self.0.guest_requests()
    }
    fn answer_pairing(&self, device: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), String> {
        self.0.answer_guest(device, sequence)
    }
    fn network(&self) -> Option<NetworkChoices> {
        self.0.network()
    }
    fn set_network(&self, choices: &NetworkChoices) -> Result<bool, String> {
        self.0.set_network(choices)
    }
    fn is_computer(&self) -> bool {
        true
    }
    fn apps(&self) -> Vec<AppRow> {
        Vec::new()
    }
    fn revoke_app(&self, _app: &AppId) -> Result<(), String> {
        Err("Not on a computer.".into())
    }
    fn app_requests(&self) -> Vec<AppRequest> {
        Vec::new()
    }
    fn allow_app(&self, _app: &AppId, _how: Allow) -> Result<(), String> {
        Err("Not on a computer.".into())
    }
    fn dismiss_app(&self, _app: &AppId) {}
    fn activity(&self) -> Vec<ActivityRow> {
        Vec::new()
    }
    fn copy(&self, text: &str) -> Result<(), String> {
        freya::clipboard::Clipboard::set_text_deferred(text.to_owned());
        Ok(())
    }
    fn reduced_motion(&self) -> bool {
        self.0.reduced_motion()
    }
    fn appearance(&self) -> Appearance {
        self.0.appearance()
    }
    fn set_appearance(&self, appearance: Appearance) -> Result<(), String> {
        self.0.set_appearance(appearance)
    }
    fn accent(&self) -> Accent {
        self.0.accent()
    }
    fn set_accent(&self, accent: Accent) -> Result<(), String> {
        self.0.set_accent(accent)
    }
    fn service(&self) -> Option<ServiceInfo> {
        None
    }
    fn stop_service(&self) -> Result<(), String> {
        Err("Not on a computer.".into())
    }
    fn start_service(&self, _method: StartMethod) -> Result<(), String> {
        Err("Not on a computer.".into())
    }
    fn start_progress(&self) -> Option<String> {
        None
    }
    fn adb_paired(&self) -> bool {
        false
    }
    fn root_available(&self) -> bool {
        false
    }
    fn begin_pairing(&self) -> Result<(), String> {
        Err("Not on a computer.".into())
    }
    fn service_command(&self) -> String {
        String::new()
    }
    fn flag(&self, flag: Flag) -> bool {
        flag.default()
    }
    fn set_flag(&self, _flag: Flag, _on: bool) -> Result<(), String> {
        Err("Not on a computer.".into())
    }
    fn preference(&self, name: &str) -> Option<String> {
        self.0.preference(name)
    }
    fn set_preference(&self, name: &str, value: &str) -> Result<(), String> {
        self.0.set_preference(name, value)
    }
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.0.open_url(url)
    }
    fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.0.changes()
    }
    fn system_dark(&self) -> Option<bool> {
        self.0.system_dark()
    }
    fn profile_name(&self) -> Option<String> {
        Some(self.0.profile_name())
    }
    fn profile_face(&self) -> Option<Face> {
        self.0.profile_face()
    }
    fn set_profile_name(&self, name: &str) -> Result<(), String> {
        self.0.set_profile_name(name)
    }
    fn choose_profile_picture(&self) -> Result<(), String> {
        self.0.choose_profile_picture();
        Ok(())
    }
    fn clear_profile_picture(&self) -> Result<(), String> {
        self.0.clear_profile_picture()
    }
    fn reset_identity(&self) -> Result<(), String> {
        self.0.reset_identity()
    }
}

/// The computer's window, for the frontend to launch.
pub fn config(backend: Arc<dyn DesktopBackend>) -> LaunchConfig {
    crate::terminal_font::launch().with_window(
        WindowConfig::new(move || DeskRoot::new(backend.clone()))
            .with_title("Athena")
            .with_app_id("ro.athena.Desktop")
            .with_size(520., 880.)
            .with_min_size(380., 560.)
            // As Peersus's: no frame from the system, and a see-through window so that the rounded corners show what
            // is behind them.
            .with_decorations(false)
            .with_transparency(true)
            .with_background(Color::TRANSPARENT)
            .with_resizable(true),
    )
}

/// What the pages about other phones share beyond the [`Ctx`]: the backend that reaches them, whether they are drawn on a
/// phone (the Connect page's Other devices card and the Activity page's Terminal tab) rather than on a computer's own pages,
/// and the states the [`Ctx`] keeps for them.
#[derive(Clone, PartialEq)]
pub(crate) struct Dx {
    ctx: Ctx,
    desk: DeskLink,
    on_phone: bool,
    /// The connect code being typed.
    code: State<String>,
    /// The terminal's line.
    line: State<String>,
    /// The phone whose name is being edited, and the name typed there.
    editing: State<Option<String>>,
    edit_name: State<String>,
    /// The phone asked about: taking its picture away here, or forgetting it.
    asking: State<Option<String>>,
    forgetting: State<Option<String>>,
}

impl Dx {
    fn new(ctx: &Ctx, desk: DeskLink, on_phone: bool) -> Dx {
        Dx {
            ctx: ctx.clone(),
            desk,
            on_phone,
            code: ctx.phone_code,
            line: ctx.terminal_line,
            editing: ctx.editing_phone,
            edit_name: ctx.edit_phone_name,
            asking: ctx.asking_phone,
            forgetting: ctx.forgetting_phone,
        }
    }

    /// The phone's own pages' view of the other phones it reaches, when it reaches any.
    pub(crate) fn on_phone(ctx: &Ctx) -> Option<Dx> {
        ctx.desk.clone().map(|desk| Dx::new(ctx, desk, true))
    }

    fn backend(&self) -> &Arc<dyn DesktopBackend> {
        &self.desk.0
    }

    /// Show the terminal: a computer's Terminal page, or a phone's Activity page on its Terminal tab.
    fn show_terminal(&self) {
        if self.on_phone {
            let mut tab = self.ctx.activity_tab;
            tab.set(crate::screens::TERMINAL_TAB.to_owned());
            self.ctx.go_to(2);
        } else {
            self.ctx.go_to(1);
        }
    }
}

/// The computer's window as a component, for a frontend that hosts it itself (a headless snapshot).
#[derive(PartialEq)]
pub struct DeskRoot {
    link: Link,
    desk: DeskLink,
}

impl DeskRoot {
    pub fn new(backend: Arc<dyn DesktopBackend>) -> Self {
        DeskRoot {
            link: Link(Arc::new(Bridge(backend.clone()))),
            desk: DeskLink(backend),
        }
    }
}

impl Component for DeskRoot {
    fn render(&self) -> impl IntoElement {
        // Under the window's own title bar, a page needs only a little room above it.
        let ctx = use_ctx(&self.link, 14.);
        let maximised = use_maximised();
        let palette = ctx.palette;
        let desk = self.desk.clone();
        let dx = Dx::new(&ctx, desk.clone(), false);
        let nav = Nav {
            drum: [
                NavItem {
                    name: "Devices",
                    icon: lucide::smartphone,
                },
                NavItem {
                    name: "Terminal",
                    icon: lucide::square_terminal,
                },
                NavItem {
                    name: "Console",
                    icon: lucide::scroll_text,
                },
            ],
            fixed: NavItem {
                name: "Computer",
                icon: lucide::laptop,
            },
        };
        let body: Rc<dyn Fn(usize) -> Element> = {
            let dx = dx.clone();
            Rc::new(move |index| match index {
                0 => phones_page(&dx),
                1 => terminal_page(&dx),
                2 => console_page(&dx),
                _ => computer_page(&dx),
            })
        };
        let footer: Rc<dyn Fn(usize) -> Option<Element>> = {
            let dx = dx.clone();
            Rc::new(move |index| match index {
                1 => Some(terminal_foot(&dx)),
                2 => Some(console_controls(&dx)),
                _ => None,
            })
        };
        let on_navigate = {
            let ctx = ctx.clone();
            EventHandler::new(move |_: usize| ctx.bump())
        };
        // The Phones slot is marked while a pairing code waits to be compared.
        let attention = desk
            .0
            .phones()
            .iter()
            .any(|phone| matches!(phone.pairing, Some(PhonePairing::Choose(_))))
            .then_some(0);
        let size = *Platform::get().current_window().root_size.read();
        let radius = if maximised() { 0. } else { WINDOW_RADIUS };
        let note = desk.0.note();
        let frame = rect()
            .width(Size::fill())
            .height(Size::fill())
            .corner_radius(radius)
            .overflow(Overflow::Clip)
            .background(palette.background)
            .color(palette.text)
            .border(
                Border::new()
                    .fill(palette.border)
                    .width(if maximised() { 0. } else { 1. })
                    .alignment(BorderAlignment::Inner),
            )
            .content(Content::flex())
            .child(title_bar(&palette, note, maximised()));
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .child(
                frame.child(
                    rect()
                        .width(Size::fill())
                        .height(Size::flex(1.))
                        .child(Shell {
                            palette,
                            nav,
                            body,
                            footer,
                            // The terminal and the console are read from their end, as a terminal is.
                            follows_end: Rc::new(|index| matches!(index, 1 | 2)),
                            attention,
                            reduced_motion: ctx.reduced_motion,
                            on_navigate,
                            go_to: ctx.go_to,
                        }),
                ),
            )
            // At the top right, under the title bar: clear of the terminal's line and of the rail.
            .child(crate::notices::Notices {
                palette,
                stack: ctx.notices,
                place: crate::notices::Place::TopRight(crate::chrome::BAR_HEIGHT),
                reduced_motion: ctx.reduced_motion,
            })
            .maybe_child((!maximised()).then(|| resize_zones(size.width, size.height)))
    }
}

// ---- Phones ------------------------------------------------------------------------------------------------------------

fn phones_page(dx: &Dx) -> Element {
    let p = &dx.ctx.palette;
    let phones = dx.backend().phones();
    let mut page = page(&dx.ctx);
    // A device beside this computer that asks to pair is answered here, where the person pairing is looking.
    for request in &dx.ctx.link.0.device_requests() {
        page = page.child(device_request_card(&dx.ctx, request));
    }
    let rows = device_rows(dx, &phones, || card(p));
    let none = rows.is_empty();
    for row in rows {
        page = page.child(row);
    }
    // By its connect code: for a phone that is not found, one on another network or one that chose not to be found.
    page = page.child(add_card(dx, phones.is_empty()));
    if none {
        page = page.child(
            body(
                p,
                "Once a device is added, Connect opens it here, from any network it shares with this computer. A phone's ADB: \
                 adb, Android Studio and scrcpy see it as 127.0.0.1:port. A computer's shell: the Terminal page runs \
                 commands on it, and `athena connect NAME` gives a terminal there.",
            )
            .font_size(13.),
        );
    }
    page.into()
}

/// A device kept here that is shown under the line: not paired, and found on this network now.
fn waits_here(phone: &PhoneItem) -> bool {
    !phone.paired && phone.here
}

/// The devices this one reaches, each in a container `hold` makes, in the order they are shown. First the paired ones, with
/// those kept from a connect code that are not on this network now. Then, under a quiet line, what is found on this network
/// and is not paired, kept or not, by name: a device stays where it is from the moment it is found, through its pairing,
/// and moves above the line only once it is paired. Finding a device asks nothing of it; pairing starts when Pair is pressed.
fn device_rows(dx: &Dx, phones: &[PhoneItem], hold: impl Fn() -> Rect) -> Vec<Rect> {
    let p = &dx.ctx.palette;
    let mut rows: Vec<Rect> = phones
        .iter()
        .filter(|phone| !waits_here(phone))
        .map(|phone| phone_into(dx, phone, hold()))
        .collect();
    let mut found: Vec<((String, String), Rect)> = phones
        .iter()
        .filter(|phone| waits_here(phone))
        .map(|phone| {
            (
                (phone.name.to_lowercase(), phone.key.clone()),
                phone_into(dx, phone, hold()),
            )
        })
        .chain(dx.backend().nearby().into_iter().map(|device| {
            (
                (device.name.to_lowercase(), device.key.clone()),
                found_into(dx, device, hold()),
            )
        }))
        .collect();
    if found.is_empty() {
        return rows;
    }
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    rows.push(divider(p, "Discovered on this network"));
    rows.extend(found.into_iter().map(|(_, row)| row));
    rows
}

/// A quiet line across the page with `words` in its middle: where one kind of device ends and another begins.
fn divider(p: &crate::Palette, words: &str) -> Rect {
    let line = || {
        rect()
            .width(Size::flex(1.))
            .height(Size::px(1.))
            .background(p.border)
    };
    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::center())
        .content(Content::flex())
        .spacing(12.)
        .child(line())
        .child(
            label()
                .text(words.to_owned())
                .color(p.muted)
                .font_size(12.)
                .max_lines(1),
        )
        .child(line())
}

/// A device found on this network that is not kept here, shown as a kept one is: who it says it is, where, and Pair.
/// Nothing was asked of it; its name is its own claim until it answers.
fn found_into(dx: &Dx, device: NearbyItem, container: Rect) -> Rect {
    let p = &dx.ctx.palette;
    let pair = {
        let dx = dx.clone();
        let key = device.key.clone();
        move || {
            let result = dx.backend().add_nearby(&key);
            dx.ctx
                .say(result.map(|()| "Pairing: tap the same sequence on both screens.".to_owned()));
        }
    };
    container
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .cross_align(Alignment::center())
                .content(Content::flex())
                .spacing(12.)
                .child(crate::screens::face_avatar(p, &device.key, None, 52.))
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .spacing(3.)
                        .child(crate::sliding_line::scroll(
                            label()
                                .text(device.name)
                                .color(p.text)
                                .font_size(17.)
                                .font_weight(FontWeight::BOLD),
                        ))
                        .child(mono(
                            format!(
                                "{}  ·  {}",
                                device.key.get(..8).unwrap_or(&device.key),
                                device.address
                            ),
                            p.muted,
                            11.,
                        )),
                )
                .child(chip(p, "Not paired", p.muted)),
        )
        .child(
            rect()
                .width(Size::fill())
                .spacing(10.)
                .child(
                    body(
                        p,
                        "Pair: both screens show five numbers to tap in the same order.",
                    )
                    .font_size(13.),
                )
                .child(rect().horizontal().spacing(8.).child(pill_sized(
                    p,
                    "Pair",
                    Kind::Primary,
                    40.,
                    16.,
                    pair,
                ))),
        )
}

fn add_card(dx: &Dx, first: bool) -> Rect {
    let p = &dx.ctx.palette;
    card(p)
        .child(kicker(p, if first { "Add your first device" } else { "Add a device" }))
        .child(add_line(
            dx,
            "On a phone, open Athena, turn the host on and copy the connect code from the Connect page. A server prints its \
             code when `athena serve` starts.",
        ))
}

/// What a phone is added with: `words` on where its connect code is, the field the code is put in, and Add.
fn add_line(dx: &Dx, words: &'static str) -> Rect {
    let p = &dx.ctx.palette;
    let add = {
        let dx = dx.clone();
        move || {
            let code = dx.code.peek().clone();
            let result = dx.backend().add_phone(&code);
            if result.is_ok() {
                let mut code = dx.code;
                code.set(String::new());
            }
            dx.ctx
                .say(result.map(|()| "Pairing: tap the same sequence on both screens.".to_owned()));
        }
    };
    let input = crate::field::field(crate::field::Profile::ADDRESS, dx.code).with(|input| {
        input
            .placeholder("key@ip:port or key@dns:port")
            .width(Size::fill())
    });
    rect()
        .width(Size::fill())
        .spacing(10.)
        .child(body(p, words).font_size(13.))
        .child(crate::field::submit(
            input,
            crate::field::Submit {
                on_submit: EventHandler::new(move |()| add()),
                button: true,
                enabled: true,
                colour: p.accent,
            },
        ))
}

fn link_words(link: &PhoneLink) -> (&'static str, Option<String>) {
    match link {
        PhoneLink::Off => ("Off", None),
        PhoneLink::Opening(words) => ("Connecting", Some(format!("{words}…"))),
        PhoneLink::Open { serial } if serial.is_empty() => ("Open", None),
        PhoneLink::Open { serial } => ("Open", Some(format!("adb -s {serial}"))),
        PhoneLink::Failed(words) => ("Failed", Some(words.clone())),
    }
}

/// The line under a device's name: the start of its key, whether it is there (a paired one), and, when it is not, when it
/// was last reached.
fn presence_line(p: &crate::Palette, phone: &PhoneItem) -> Rect {
    let key = phone.key.get(..8).unwrap_or(&phone.key);
    // On a narrow screen what does not fit takes a second row whole: squeezed into what was left of the first, "reached
    // 44 s ago" stood one letter to a line, down the side of the card.
    let line = rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::center())
        .spacing(6.)
        .content(Content::wrap_spacing(4.));
    let Some(presence) = phone.presence else {
        return line.child(mono(format!("{key}  ·  {}", phone.seen), p.muted, 11.));
    };
    let (word, ink) = match presence {
        DevicePresence::Online => ("Online", p.accent),
        DevicePresence::Sleeping => ("Sleeping", p.attention),
        DevicePresence::Offline => ("Offline", p.muted),
    };
    let mut line = line
        .child(mono(format!("{key}  ·"), p.muted, 11.))
        .child(
            rect()
                .width(Size::px(7.))
                .height(Size::px(7.))
                .corner_radius(3.5)
                .background(ink),
        )
        .child(
            label()
                .text(word)
                .color(ink)
                .font_size(12.)
                .font_weight(FontWeight::BOLD)
                .max_lines(1),
        );
    if presence == DevicePresence::Offline {
        line = line.child(mono(format!("·  {}", phone.seen), p.muted, 11.));
    }
    line
}

/// What is shown of a phone this device reaches, put in `container`: a card of its own on a computer, a part of the Other
/// phones card on a phone.
fn phone_into(dx: &Dx, phone: &PhoneItem, container: Rect) -> Rect {
    let p = &dx.ctx.palette;
    let (state, detail) = match (&phone.pairing, phone.paired) {
        (Some(_), _) => ("Pairing", None),
        (None, false) => ("Not paired", None),
        (None, true) => link_words(&phone.link),
    };
    let ink = match phone.link {
        PhoneLink::Open { .. } => p.accent,
        PhoneLink::Failed(_) => p.danger,
        _ if phone.pairing.is_some() => p.attention,
        _ => p.muted,
    };
    let key = phone.key.clone();
    let renaming = {
        let editing = dx.editing;
        let key = key.clone();
        let set: Rc<dyn Fn(bool)> = Rc::new(move |on| {
            let mut editing = editing;
            editing.set(on.then(|| key.clone()));
        });
        (
            dx.editing.read().as_deref() == Some(phone.key.as_str()),
            set,
        )
    };
    let asking = {
        let state = dx.asking;
        let key = key.clone();
        let set: Rc<dyn Fn(bool)> = Rc::new(move |on| {
            let mut state = state;
            state.set(on.then(|| key.clone()));
        });
        (dx.asking.read().as_deref() == Some(phone.key.as_str()), set)
    };
    // The name and the picture are the device's own, kept on it: changing one asks the device, and what is shown here
    // changes when it answers. So they are changed only on a device that lets this one in and is there now; nothing is
    // kept here to be sent later.
    let changes = phone.paired
        && phone.pairing.is_none()
        && matches!(
            phone.presence,
            Some(DevicePresence::Online | DevicePresence::Sleeping)
        );
    let save = {
        let dx = dx.clone();
        let key = key.clone();
        move |name: String| {
            dx.backend()
                .rename(&key, &name)
                .map(|()| "Asked it to take that name.".to_owned())
        }
    };
    let pick = {
        let dx = dx.clone();
        let key = key.clone();
        move || dx.backend().choose_phone_picture(&key)
    };
    let remove = phone.face.is_some().then(|| {
        let dx = dx.clone();
        let key = key.clone();
        move || {
            dx.ctx.say(
                dx.backend()
                    .clear_phone_picture(&key)
                    .map(|()| "Asked it to take its picture away.".to_owned()),
            )
        }
    });
    let mut words = rect()
        .width(Size::flex(1.))
        .spacing(3.)
        .child(if changes {
            name_editor(&dx.ctx, dx.edit_name, renaming, &phone.name, 17., save)
        } else {
            crate::screens::name_shown(p, &phone.name, 17.)
        })
        .child(presence_line(p, phone));
    if phone.target && matches!(phone.link, PhoneLink::Open { .. }) {
        words = words.child(
            label()
                .text("Terminal and log run here")
                .color(p.accent)
                .font_size(12.),
        );
    }
    let head = rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::center())
        .content(Content::flex())
        .spacing(12.)
        .child(if dx.on_phone || !changes {
            // A picture for another device is chosen on a computer, where a picture file is read; a phone shows the one it
            // has, and so does a computer for a device it cannot ask now.
            crate::screens::face_avatar(p, &phone.key, phone.face.as_ref(), 52.)
        } else {
            picture_editor(
                &dx.ctx,
                &phone.key,
                phone.face.as_ref(),
                52.,
                pick,
                remove,
                asking,
                "Take this device's picture away? It is removed on the device itself.",
            )
            .into()
        })
        .child(words)
        .child(chip(p, state, ink));

    // Not paired yet, or pairing now: the pairing is all this card offers.
    if !phone.paired || phone.pairing.is_some() {
        return container.child(head).child(pairing_part(dx, phone));
    }
    let main = match &phone.link {
        PhoneLink::Off | PhoneLink::Failed(_) => {
            let dx = dx.clone();
            let key = key.clone();
            pill_sized(p, "Connect", Kind::Primary, 40., 16., move || {
                dx.backend().connect(&key);
                dx.ctx.bump();
            })
        }
        PhoneLink::Open { .. } => {
            let dx = dx.clone();
            let key = key.clone();
            pill_sized(p, "Disconnect", Kind::Quiet, 40., 16., move || {
                dx.backend().disconnect(&key);
                dx.ctx.bump();
            })
        }
        PhoneLink::Opening(_) => {
            let dx = dx.clone();
            let key = key.clone();
            pill_sized(p, "Cancel", Kind::Quiet, 40., 16., move || {
                dx.backend().disconnect(&key);
                dx.ctx.bump();
            })
        }
    };
    // On a narrow screen the actions take a second row rather than cut their words.
    let mut actions = rect()
        .width(Size::fill())
        .horizontal()
        .spacing(8.)
        .content(Content::wrap_spacing(8.))
        .child(main);
    if let PhoneLink::Open { serial } = &phone.link {
        if !phone.target {
            let dx = dx.clone();
            let key = phone.key.clone();
            actions = actions.child(pill_sized(
                p,
                "Terminal",
                Kind::Primary,
                40.,
                16.,
                move || {
                    dx.backend().set_target(&key);
                    dx.show_terminal();
                },
            ));
        } else {
            let dx = dx.clone();
            actions = actions.child(pill_sized(
                p,
                "Terminal",
                Kind::Primary,
                40.,
                16.,
                move || dx.show_terminal(),
            ));
        }
        if !serial.is_empty() {
            let ctx = dx.ctx.clone();
            let serial = serial.clone();
            actions = actions.child(pill_sized(
                p,
                "Copy serial",
                Kind::Quiet,
                40.,
                16.,
                move || {
                    ctx.say(
                        ctx.link
                            .0
                            .copy(&serial)
                            .map(|()| "Serial copied.".to_owned()),
                    );
                },
            ));
        }
    }
    let forgetting = *dx.forgetting.read() == Some(phone.key.clone());
    let forget_ask = {
        let state = dx.forgetting;
        let key = key.clone();
        move || {
            let mut state = state;
            state.set(Some(key.clone()));
        }
    };
    let forget_close = {
        let state = dx.forgetting;
        move || {
            let mut state = state;
            state.set(None);
        }
    };
    let forget = {
        let dx = dx.clone();
        let key = key.clone();
        move || {
            let result = dx.backend().forget(&key);
            dx.ctx.say(result.map(|()| "Device unpaired.".to_owned()));
        }
    };
    actions = actions
        .child(pill_sized(p, "Unpair", Kind::Danger, 40., 16., forget_ask))
        .child(confirm_popup(
            &dx.ctx,
            forgetting,
            forget_close,
            "Unpair this device?",
            "It forgets this device too. To use it again, pair with it.",
            "Unpair",
            forget,
        ));

    let mut card = container.child(head);
    if let Some(detail) = detail {
        card = card.child(match phone.link {
            PhoneLink::Open { .. } => mono(detail, p.text, 13.),
            PhoneLink::Failed(_) => label().text(detail).color(p.danger).font_size(13.),
            _ => body(p, detail).font_size(13.),
        });
    }
    card.child(actions)
}

/// A phone that is not paired, or is being paired: the pad the person taps the five numbers on, or a Pair button.
fn pairing_part(dx: &Dx, phone: &PhoneItem) -> Rect {
    let p = &dx.ctx.palette;
    let key = phone.key.clone();
    let part = rect().width(Size::fill()).spacing(10.);
    match &phone.pairing {
        Some(PhonePairing::Asking) => {
            // A phone that left the network is not waited for: the person stops it here.
            let cancel = {
                let dx = dx.clone();
                let key = key.clone();
                move || {
                    dx.backend().answer_pairing(&key, None);
                    dx.ctx.bump();
                }
            };
            part.child(body(p, "Reaching the device and making the numbers…").font_size(13.))
                .child(pill_sized(p, "Cancel", Kind::Quiet, 40., 16., cancel))
        }
        Some(PhonePairing::Choose(numbers)) => {
            let on_done = {
                let dx = dx.clone();
                let key = key.clone();
                EventHandler::new(move |sequence: Option<Vec<u8>>| {
                    dx.backend().answer_pairing(&key, sequence);
                    dx.ctx.bump();
                })
            };
            part.child(
                body(
                    p,
                    "The other device shows the same five numbers in another order. Tap them here in an order you choose, then \
                     tap the same order there. Numbers that are not on its screen mean another device is answering in its place: \
                     cancel.",
                )
                .font_size(13.),
            )
            .child(crate::sequence::SequencePad {
                numbers: numbers.clone(),
                palette: *p,
                on_done,
            })
        }
        Some(PhonePairing::Answered) => {
            let cancel = {
                let dx = dx.clone();
                let key = key.clone();
                move || {
                    dx.backend().answer_pairing(&key, None);
                    dx.ctx.bump();
                }
            };
            part.child(body(p, "Now tap the same sequence on the other device.").font_size(13.))
                .child(pill_sized(p, "Cancel", Kind::Quiet, 40., 16., cancel))
        }
        None => {
            let pair = {
                let dx = dx.clone();
                let key = key.clone();
                move || {
                    dx.backend().pair(&key);
                    dx.ctx.bump();
                }
            };
            let forget = {
                let dx = dx.clone();
                let key = key.clone();
                move || {
                    let result = dx.backend().forget(&key);
                    dx.ctx.say(result.map(|()| "Device forgotten.".to_owned()));
                }
            };
            part.child(
                body(
                    p,
                    "Not paired. Pair with its host on: both screens show five numbers to tap in the same order. A server has no screen: it is allowed there with `athena grant`, and `athena caps` here then shows it.",
                )
                .font_size(13.),
            )
            .child(
                rect()
                    .horizontal()
                    .spacing(8.)
                    .child(pill_sized(p, "Pair", Kind::Primary, 40., 16., pair))
                    .child(pill_sized(p, "Forget", Kind::Danger, 40., 16., forget)),
            )
        }
    }
}

// ---- Terminal ----------------------------------------------------------------------------------------------------------

/// The longest output drawn for one command: its last lines. Copy takes all of it.
const SHOWN_LINES: usize = 400;

fn terminal_page(dx: &Dx) -> Element {
    terminal_into(dx, page(&dx.ctx)).into()
}

/// The terminal, put in `page`: examples until something ran, then each command run, the oldest first and the newest
/// last, above the line where the next is typed, as a terminal shows them. Which open phone runs what is typed, and
/// Clear, stand with that line ([`terminal_foot`]): the page rests at its end, where they would be out of sight above.
fn terminal_into(dx: &Dx, mut page: Rect) -> Rect {
    let p = &dx.ctx.palette;
    let backend = dx.backend();
    let open: Vec<PhoneItem> = backend
        .phones()
        .into_iter()
        .filter(|phone| matches!(phone.link, PhoneLink::Open { .. }))
        .collect();
    if open.is_empty() {
        page = page.child(card(p).child(kicker(p, "Terminal")).child(body(
            p,
            if dx.on_phone {
                "Connect a device in Other devices on the Connect page: what is typed below then runs on it."
            } else {
                "Connect a device on the Devices page: what is typed below then runs on it."
            },
        )));
    }
    let runs = backend.runs();
    // The device the terminal speaks to, when it is a computer (it opens with no adb serial): its shell is its own.
    let computer = open
        .iter()
        .find(|phone| phone.target)
        .or(open.first())
        .is_some_and(
            |phone| matches!(&phone.link, PhoneLink::Open { serial } if serial.is_empty()),
        );
    if runs.is_empty() && computer {
        page = page.child(
            card(p)
                .child(kicker(p, "Try"))
                .child(dx.ctx.terminal_font.read().line("uname -a", p.text, 13.))
                .child(dx.ctx.terminal_font.read().line("df -h", p.text, 13.))
                .child(dx.ctx.terminal_font.read().line("uptime", p.text, 13.))
                .child(
                    body(
                        p,
                        "A line runs in the computer's shell, as the person signed in there. For a terminal on it: \
                         athena connect NAME.",
                    )
                    .font_size(13.),
                ),
        );
    } else if runs.is_empty() {
        let mut tries = card(p)
            .child(kicker(p, "Try"))
            .child(
                dx.ctx
                    .terminal_font
                    .read()
                    .line("getprop ro.product.model", p.text, 13.),
            )
            .child(
                dx.ctx
                    .terminal_font
                    .read()
                    .line("pm list packages -3", p.text, 13.),
            );
        tries = if dx.on_phone {
            // A phone speaks to the other phone's shell itself; there is no adb program to give other commands to.
            tries
                .child(
                    dx.ctx
                        .terminal_font
                        .read()
                        .line("dumpsys battery", p.text, 13.),
                )
                .child(body(p, "A line runs in the other device's shell.").font_size(13.))
        } else {
            tries
                .child(dx.ctx.terminal_font.read().line("adb install app.apk", p.text, 13.))
                .child(dx.ctx.terminal_font.read().line("adb push notes.txt /sdcard/Download/", p.text, 13.))
                .child(
                    body(
                        p,
                        "A line runs in the phone's shell; a line that starts with adb is an adb command for this phone.",
                    )
                    .font_size(13.),
                )
        };
        page = page.child(tries);
    }
    // The backend lists the newest first.
    for run in runs.iter().rev() {
        page = page.child(run_card(dx, run));
    }
    page
}

/// What stands under the terminal, outside its scroll: which open device runs what is typed and Clear, then the line
/// itself. The first is drawn again whenever the page is (the device chosen and what ran change with the backend); the
/// line is a component that keeps what is being typed, and is drawn again only when that changes.
fn terminal_foot(dx: &Dx) -> Element {
    let ran = !dx.backend().runs().is_empty();
    rect()
        .width(Size::fill())
        .maybe_child(terminal_head(dx, ran).map(|head| {
            rect()
                .width(Size::fill())
                .padding((6., 16., 0., 16.))
                .child(head)
        }))
        .child(TerminalLine { dx: dx.clone() })
        .into()
}

/// Which open device runs what is typed, and Clear once something ran. `None` when there is neither.
fn terminal_head(dx: &Dx, ran: bool) -> Option<Rect> {
    let p = &dx.ctx.palette;
    let open: Vec<PhoneItem> = dx
        .backend()
        .phones()
        .into_iter()
        .filter(|phone| matches!(phone.link, PhoneLink::Open { .. }))
        .collect();
    if open.is_empty() && !ran {
        return None;
    }
    let mut head = rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::center())
        .content(Content::flex())
        .spacing(8.);
    head = if open.is_empty() {
        head.child(rect().width(Size::flex(1.)))
    } else {
        let chosen = open
            .iter()
            .find(|phone| phone.target)
            .unwrap_or(&open[0])
            .key
            .clone();
        let dx2 = dx.clone();
        head.child(kicker(p, "Runs on")).child(
            rect().width(Size::flex(1.)).child(Segments {
                options: open
                    .iter()
                    .map(|phone| (phone.key.clone(), phone.name.clone()))
                    .collect(),
                chosen,
                enabled: true,
                fill: true,
                ink: None,
                palette: *p,
                reduced_motion: dx.ctx.reduced_motion,
                on_select: EventHandler::new(move |key: String| {
                    dx2.backend().set_target(&key);
                    dx2.ctx.bump();
                }),
            }),
        )
    };
    if ran {
        let dx2 = dx.clone();
        head = head.child(pill_sized(p, "Clear", Kind::Quiet, 36., 14., move || {
            dx2.backend().clear_runs();
            dx2.ctx.bump();
        }));
    }
    Some(head)
}

// ---- On a phone --------------------------------------------------------------------------------------------------------

/// The Connect page's Other devices card: the phones this phone reaches, each with what a computer's Devices page has for it,
/// and the line where a connect code is added. `None` on a device that reaches no other phone.
pub(crate) fn phones_card(ctx: &Ctx) -> Option<Rect> {
    let dx = Dx::on_phone(ctx)?;
    let p = &ctx.palette;
    let phones = dx.backend().phones();
    let mut card = card(p).spacing(14.).child(kicker(p, "Other devices"));
    for row in device_rows(&dx, &phones, || rect().width(Size::fill()).spacing(10.)) {
        card = card.child(row);
    }
    Some(card.child(add_line(
        &dx,
        if phones.is_empty() {
            "To control another device from this one: on it, open Athena and turn the host on; it shows here on the same \
             network, or add its connect code."
        } else {
            "Another device: found here on the same network, or by its connect code."
        },
    )))
}

/// Whether the Activity page has a Terminal tab: this phone reaches another.
pub(crate) fn has_terminal(ctx: &Ctx) -> bool {
    Dx::on_phone(ctx).is_some_and(|dx| !dx.backend().phones().is_empty())
}

/// The Activity page's Terminal tab, put in `column`.
pub(crate) fn terminal_tab(ctx: &Ctx, column: Rect) -> Rect {
    match Dx::on_phone(ctx) {
        Some(dx) => terminal_into(&dx, column),
        None => column,
    }
}

/// The line where a command is typed, under the Activity page's Terminal tab.
pub(crate) fn terminal_line(ctx: &Ctx) -> Option<Element> {
    Dx::on_phone(ctx).map(|dx| terminal_foot(&dx))
}

/// One line of output as a terminal shows it: a tab moves to the next column that is a multiple of eight, and other control
/// characters, which the font has no glyph for (a box was drawn), are left out. Copy keeps the output as it came.
fn printable(line: &str) -> String {
    use unicode_width::UnicodeWidthStr;
    let mut shown = String::with_capacity(line.len());
    let mut segment = 0;
    for c in line.chars() {
        match c {
            '\t' => {
                // A tab stop is eight display cells, not eight code points. Measure the
                // whole span so combining marks and emoji sequences stay together.
                let spaces = 8 - shown[segment..].width() % 8;
                shown.extend(std::iter::repeat_n(' ', spaces));
                segment = shown.len();
            }
            c if c.is_control() => {}
            c => shown.push(c),
        }
    }
    shown
}

fn run_card(dx: &Dx, run: &RunItem) -> Rect {
    let p = &dx.ctx.palette;
    let (state, ink) = match (run.running, run.code) {
        (true, _) => ("running…".to_owned(), p.attention),
        (false, Some(0)) => ("exit 0".to_owned(), p.accent),
        (false, Some(code)) => (format!("exit {code}"), p.danger),
        (false, None) => ("stopped".to_owned(), p.muted),
    };
    let lines: Vec<String> = run.output.lines().map(printable).collect();
    let skipped = lines.len().saturating_sub(SHOWN_LINES);
    let mut shown = lines[skipped..].join("\n");
    if skipped > 0 {
        shown = format!("… {skipped} lines above; Copy takes them all\n{shown}");
    }
    if run.cut {
        shown.push_str("\n… the rest was too long to keep");
    }
    let mut actions = rect().horizontal().spacing(8.);
    if run.running {
        let dx = dx.clone();
        let id = run.id;
        actions = actions.child(pill_sized(p, "Stop", Kind::Danger, 34., 14., move || {
            dx.backend().stop_run(id);
        }));
    } else {
        let ctx = dx.ctx.clone();
        let output = run.output.clone();
        actions = actions.child(pill_sized(p, "Copy", Kind::Quiet, 34., 14., move || {
            ctx.say(
                ctx.link
                    .0
                    .copy(&output)
                    .map(|()| "Output copied.".to_owned()),
            );
        }));
        let dx = dx.clone();
        let line = run.line.clone();
        actions = actions.child(pill_sized(p, "Again", Kind::Quiet, 34., 14., move || {
            let result = dx.backend().run(&line);
            if let Err(words) = result {
                dx.ctx.say(Err(words));
            }
            dx.ctx.bump();
        }));
    }
    let mut card = card(p).spacing(8.).child(
        rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::flex())
            .spacing(8.)
            .child(
                rect().width(Size::flex(1.)).child(
                    dx.ctx
                        .terminal_font
                        .read()
                        .line(format!("{} $ {}", run.phone, run.line), p.text, 13.)
                        .font_weight(FontWeight::BOLD),
                ),
            )
            .child(chip(p, &state, ink)),
    );
    if !shown.is_empty() {
        card = card.child(
            rect()
                .width(Size::fill())
                .padding(10.)
                .corner_radius(10.)
                .background(tint(p.text, p.background, 0.04))
                .child(dx.ctx.terminal_font.read().line(shown, p.text, 12.)),
        );
    }
    card.child(actions)
}

/// The line under the terminal, above the rail: where a command is typed. Above it, while something is typed, the
/// completions for it (AdbBridge's rule: the commands run before first, then the known ones); a press on one, or Tab for
/// the first, puts it in the line without running it. Up and Down go through the commands run before.
#[derive(PartialEq)]
struct TerminalLine {
    dx: Dx,
}

impl Component for TerminalLine {
    fn render(&self) -> impl IntoElement {
        let dx = self.dx.clone();
        let p = dx.ctx.palette;
        let editor = use_editable(
            {
                let kept = dx.line.peek().clone();
                move || kept
            },
            EditableConfig::new,
        );
        let input_id = use_hook(AccessibilityId::new_unique);
        // How far back Up has gone in the commands run before; `None` is the line being written.
        let back = use_state(|| None::<usize>);
        let text = editor.editor().read().committed_text().to_string();
        // What was written is kept when the page is left, and is there again when it comes back.
        use_drop({
            let line = dx.line;
            move || {
                let mut line = line;
                line.set(editor.editor().peek().committed_text().to_string());
            }
        });
        let mut recent: Vec<String> = Vec::new();
        for run in dx.backend().runs() {
            if !recent.contains(&run.line) {
                recent.push(run.line);
            }
        }
        let suggestions = if text.trim().is_empty() {
            Vec::new()
        } else {
            completion::suggest(&text, &recent)
        };
        let put = move |line: &str| {
            let mut editor = editor;
            let mut writer = editor.editor_mut().write();
            writer.set(line);
            writer.move_cursor_to(line.encode_utf16().count());
        };
        let run = {
            let dx = dx.clone();
            move || {
                let line = editor.editor().peek().committed_text().to_string();
                match dx.backend().run(&line) {
                    Ok(()) => {
                        put("");
                        let mut back = back;
                        back.set(None);
                        dx.ctx.bump();
                    }
                    Err(words) => dx.ctx.say(Err(words)),
                }
            }
        };
        let keys = {
            let first = suggestions.first().cloned();
            let recent = recent.clone();
            Callback::new(move |e: Event<KeyboardEventData>| -> bool {
                match &e.key {
                    Key::Named(NamedKey::Tab) => {
                        if let Some(first) = &first {
                            e.prevent_default();
                            put(first);
                            return false;
                        }
                        true
                    }
                    Key::Named(NamedKey::ArrowUp) if !recent.is_empty() => {
                        let mut back = back;
                        let at = back.peek().map_or(0, |at| (at + 1).min(recent.len() - 1));
                        back.set(Some(at));
                        put(&recent[at]);
                        false
                    }
                    Key::Named(NamedKey::ArrowDown) if back.peek().is_some() => {
                        let mut back = back;
                        let at = back.peek().unwrap_or(0);
                        if at == 0 {
                            back.set(None);
                            put("");
                        } else {
                            back.set(Some(at - 1));
                            put(&recent[at - 1]);
                        }
                        false
                    }
                    _ => true,
                }
            })
        };
        let mut column = dx
            .ctx
            .terminal_font
            .read()
            .style(rect())
            .width(Size::fill())
            .padding((6., 16., 8., 16.))
            .spacing(6.);
        if !suggestions.is_empty() {
            let mut strip = rect().horizontal().spacing(6.);
            for (index, candidate) in suggestions.into_iter().enumerate() {
                let shown = if candidate.chars().count() > 40 {
                    format!("{}…", candidate.chars().take(39).collect::<String>())
                } else {
                    candidate.clone()
                };
                let ground = if index == 0 {
                    tint(p.accent, p.surface, 0.18)
                } else {
                    p.raised
                };
                strip = strip.child(
                    rect()
                        .padding((6., 10.))
                        .corner_radius(10.)
                        .background(ground)
                        .border(
                            Border::new()
                                .fill(p.border)
                                .width(1.)
                                .alignment(BorderAlignment::Inner),
                        )
                        .a11y_role(AccessibilityRole::Button)
                        .a11y_alt(format!("Complete: {candidate}"))
                        .on_press(move |_| {
                            put(&candidate);
                            input_id.request_focus();
                        })
                        .child(
                            dx.ctx
                                .terminal_font
                                .read()
                                .line(shown, p.text, 12.)
                                .max_lines(1),
                        ),
                );
            }
            column = column.child(
                ScrollView::new()
                    .direction(Direction::Horizontal)
                    .width(Size::fill())
                    .height(Size::px(32.))
                    .show_scrollbar(false)
                    .child(strip),
            );
        }
        let input =
            crate::field::field_over(crate::field::Profile::ADDRESS, editor).with(move |input| {
                input
                    .a11y_id(input_id)
                    .placeholder("Shell command, or adb …  (Tab completes, ↑ ↓ history)")
                    .on_pre_key_down(keys)
                    .width(Size::fill())
            });
        column.child(crate::field::submit(
            input,
            crate::field::Submit {
                on_submit: EventHandler::new(move |()| run()),
                button: true,
                enabled: true,
                colour: p.accent,
            },
        ))
    }
}

// ---- Console -----------------------------------------------------------------------------------------------------------

/// The most console lines drawn at once: the newest.
const SHOWN_CONSOLE: usize = 300;

/// What stands under the console, outside its scroll: the page rests at its end, where buttons above its lines would be
/// out of sight.
fn console_controls(dx: &Dx) -> Element {
    let p = &dx.ctx.palette;
    let following = dx.backend().logcat();
    let follow = {
        let dx = dx.clone();
        move || {
            let result = dx.backend().set_logcat(!following);
            match result {
                Ok(()) => dx.ctx.bump(),
                Err(words) => dx.ctx.say(Err(words)),
            }
        }
    };
    let clear = {
        let dx = dx.clone();
        move || {
            dx.backend().clear_console();
            dx.ctx.bump();
        }
    };
    rect()
        .width(Size::fill())
        .horizontal()
        .spacing(8.)
        .child(pill_sized(
            p,
            if following {
                "Stop the phone's log"
            } else {
                "Follow the phone's log"
            },
            if following {
                Kind::Quiet
            } else {
                Kind::Primary
            },
            40.,
            16.,
            follow,
        ))
        .child(pill_sized(p, "Clear", Kind::Quiet, 40., 16., clear))
        .into()
}

fn console_page(dx: &Dx) -> Element {
    let p = &dx.ctx.palette;
    let backend = dx.backend();
    let mut lines = rect().width(Size::fill()).spacing(3.);
    // The backend lists the newest first: the newest [`SHOWN_CONSOLE`] are shown, the oldest of them first and the
    // newest last, as a terminal shows them.
    let console = backend.console();
    for line in console.iter().take(SHOWN_CONSOLE).rev() {
        let ink = match line.tone {
            LineTone::Info => p.muted,
            LineTone::Good => p.accent,
            LineTone::Warn => p.attention,
            LineTone::Bad => p.danger,
            LineTone::Log => p.text,
        };
        let text = if line.tone == LineTone::Log {
            line.text.clone()
        } else {
            format!("{}  {}", line.when, line.text)
        };
        lines = lines.child(dx.ctx.terminal_font.read().line(text, ink, 12.));
    }
    if console.is_empty() {
        lines = lines.child(body(
            p,
            "What Athena does appears here: connecting, the tunnel, adb. Follow the phone's log to see it here too.",
        ));
    }
    page(&dx.ctx).child(card(p).spacing(0.).child(lines)).into()
}

// ---- Computer ----------------------------------------------------------------------------------------------------------

#[derive(PartialEq)]
struct Background(Dx);

impl Component for Background {
    fn render(&self) -> impl IntoElement {
        let dx = &self.0;
        let p = &dx.ctx.palette;
        let startup = use_state(|| dx.backend().startup());
        let keep = use_state(|| {
            dx.backend()
                .preference("background")
                .map_or(cfg!(unix), |s| s == "on")
        });
        let mut panel = card(p).spacing(14.).child(kicker(p, "Background"));
        panel = panel.child(crate::screens::switch_row(
            p,
            "Run in the background",
            "Keep the host and connections running after the last window closes.",
            *keep.read(),
            {
                let dx = dx.clone();
                move |on| {
                    let mut keep = keep;
                    match dx
                        .backend()
                        .set_preference("background", if on { "on" } else { "off" })
                    {
                        Ok(()) => keep.set(on),
                        Err(error) => dx.ctx.say(Err(error)),
                    }
                }
            },
        ));
        let state = startup.read().clone();
        panel = panel.child(crate::screens::switch_row(
            p,
            "Start at login",
            "Start the background service when you sign in, without opening a window.",
            state == Ok(true),
            {
                let dx = dx.clone();
                move |on| {
                    let mut startup = startup;
                    if let Err(error) = dx.backend().set_startup(on) {
                        dx.ctx.say(Err(error));
                    }
                    startup.set(dx.backend().startup());
                }
            },
        ));
        if let Err(reason) = state {
            panel = panel.child(body(p, reason).font_size(13.));
        }
        panel
    }
}

fn computer_page(dx: &Dx) -> Element {
    let p = &dx.ctx.palette;
    page(&dx.ctx)
        .child(identity_card(&dx.ctx))
        .child(host_card(&dx.ctx))
        .child(Background(dx.clone()))
        .child(guests_card(&dx.ctx))
        .maybe_child(network_card(&dx.ctx))
        .child(
            card(p)
                .child(kicker(p, "From a terminal"))
                .child(body(p, "The same, without the window; everything prints to the terminal:").font_size(13.))
                .child(mono("athena devices", p.text, 13.))
                .child(mono("athena shell NAME [command]", p.text, 13.))
                .child(mono("athena adb NAME install app.apk", p.text, 13.))
                .child(mono("athena logcat NAME", p.text, 13.))
                .child(mono("athena connect NAME", p.text, 13.))
                .child(mono("athena profile --name … --picture …", p.text, 13.))
                .child(mono("athena reset-identity --yes", p.text, 13.)),
        )
        .child(appearance_card(&dx.ctx))
        .child(motion_card(&dx.ctx))
        .child(about_card_saying(
            &dx.ctx,
            "Reaches the devices you add here over any network you share with them: a phone's ADB, for this computer's own \
             adb and every tool that uses it, and a computer's shell.",
            "A key for this computer, its name and picture, the devices you added, and your choices. Nothing is sent \
             anywhere else; a device is told this computer's name and picture when it is asked.",
        ))
        .child(risks_card(p))
        .child(credits_card(p))
        .child(notices_card(p))
        .into()
}

#[cfg(test)]
mod tests {
    use super::printable;

    #[test]
    fn a_tab_reaches_the_next_eighth_column_and_controls_draw_nothing() {
        assert_eq!(
            printable("192.168.1.9:5555\tdevice"),
            "192.168.1.9:5555        device"
        );
        assert_eq!(printable("ab\tc"), "ab      c");
        assert_eq!(printable("\tx"), "        x");
        assert_eq!(printable("done\r"), "done");
        assert_eq!(printable("中文\tx"), "中文    x");
        assert_eq!(printable("e\u{301}🌍\tx"), "e\u{301}🌍     x");
    }
}
