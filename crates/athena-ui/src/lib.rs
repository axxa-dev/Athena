//! The interface. It knows a [`Backend`] and nothing else: no network, no key, no permission rule. A frontend
//! (Android entry, desktop window) gives it a backend and launches the configuration it returns.
//!
//! Nothing here runs on a timer. The screen is drawn when a person touches it, and when the backend says something
//! changed from outside (a device asked for access): a task sleeps on that signal, so an open window nobody touches
//! costs nothing and still shows a request the moment it arrives.
mod about;
mod accent_picker;
mod arrange;
mod chrome;
mod completion;
pub mod desktop;
mod dock;
mod face;
mod field;
mod flags;
mod layout;
mod notices;
mod screens;
mod segments;
mod sequence;
mod sliding_line;
mod slime_switch;
mod support;
mod terminal_font;
mod theme;

use dock::{Nav, NavItem, Shell};
pub use flags::Flag;
use freya::{icons::lucide, prelude::*};
pub use slime_switch::Side;
use std::{rc::Rc, sync::Arc};
pub use terminal_font::{FontPicker, FontReply};
use theme::Palette;
pub use theme::{Accent, Appearance};

/// Names a remote computer to the backend. The interface never reads inside it, and it cannot be given where an
/// [`AppId`] is asked for: the two kinds of party are different types from here down to the grant table.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeviceId(pub String);

/// Names an app on this phone to the backend; see [`DeviceId`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppId(pub String);

/// A small square picture another device sent about itself: straight RGBA, `side` pixels square. Drawn only, never decoded:
/// it arrives as pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub side: u32,
    pub rgba: Arc<[u8]>,
}

impl Face {
    /// A face of `side` from `rgba`, when the length is exactly that of the picture.
    pub fn new(side: u32, rgba: Vec<u8>) -> Option<Face> {
        (side > 0 && rgba.len() == (side * side * 4) as usize).then(|| Face {
            side,
            rgba: rgba.into(),
        })
    }
}

/// A face travels as its side and its pixels; one whose pixels are not exactly that picture is refused when it is read.
impl serde::Serialize for Face {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (self.side, &*self.rgba).serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Face {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (side, rgba) = <(u32, Vec<u8>)>::deserialize(deserializer)?;
        Face::new(side, rgba).ok_or_else(|| serde::de::Error::custom("a picture of the wrong size"))
    }
}

/// One computer allowed to reach this phone, as the screen lists it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeviceRow {
    pub id: DeviceId,
    /// What the person reads: the name the computer gave, or a name made from its key.
    pub who: String,
    /// The picture the computer's person chose, if any.
    pub face: Option<Face>,
    /// "until revoked" or the time left.
    pub left: String,
    /// The grant never runs out.
    pub always: bool,
    /// Seconds left, `None` until revoked: what "Time left" sorts by.
    pub seconds_left: Option<u64>,
    /// When it was allowed, in seconds since the epoch: what "Newest" sorts by.
    pub since: u64,
}

/// One app allowed to call this phone's privileged service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRow {
    pub id: AppId,
    /// The name the app shows, or its package when the system gave none.
    pub label: String,
    pub package: String,
    /// Where it is installed when that is not the phone's owner ("Work profile", "User 10"); empty for the owner.
    pub place: String,
    pub left: String,
    pub always: bool,
    pub seconds_left: Option<u64>,
    pub since: u64,
    /// Latest observed API, falling back to compatibility declarations when history is unavailable.
    pub apis: Vec<String>,
}

/// A device beside this one that asks to pair, waiting for the person to compare the code.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeviceRequest {
    pub id: DeviceId,
    /// The device's whole key.
    pub key: String,
    /// The five numbers this screen shows, in its order; the other device shows the same five in another order.
    pub numbers: Vec<u8>,
    /// The name the computer gave when it asked; a claim of its own, shown beside the key and never instead of it.
    pub name: Option<String>,
    pub face: Option<Face>,
}

/// How this device stands on the network, as its person chooses under Network: three separate choices (how far it reaches
/// and through whose relay, where it listens, whether it is found), each value remembered while another applies.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NetworkChoices {
    /// One of [`NetworkChoices::REACHES`].
    pub reach: String,
    /// The person's own relay as typed, `https://host`; empty when none was named. Used with [`NetworkChoices::RELAY`].
    pub relay: String,
    /// The one address listened on; empty is every address. Used with [`NetworkChoices::LAN`].
    pub listen: String,
    /// Whether a running host announces itself on its network.
    pub discoverable: bool,
    /// The addresses this device has now, to choose where it listens. Shown, never kept.
    pub addresses: Vec<String>,
}

impl NetworkChoices {
    /// This network only.
    pub const LAN: &'static str = "lan";
    /// Anywhere, through the public relays.
    pub const PUBLIC: &'static str = "public";
    /// Anywhere, through the person's own relay.
    pub const RELAY: &'static str = "relay";
    /// The words a reach is kept and named by; the backends keep the same.
    pub const REACHES: [&'static str; 3] = [Self::LAN, Self::PUBLIC, Self::RELAY];
}

/// How the system treats Athena when its window is not there: Android's three choices under App info, Battery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryUse {
    /// Left alone: the service that holds the host, and its network, keep working while the phone is idle.
    Unrestricted,
    /// The system's default. The service runs, but the phone (its maker's battery manager above all) may end it while idle.
    Optimised,
    /// Nothing in the background: the system refuses the service that holds the host.
    Restricted,
}

impl BatteryUse {
    pub const ALL: [BatteryUse; 3] = [
        BatteryUse::Unrestricted,
        BatteryUse::Optimised,
        BatteryUse::Restricted,
    ];

    /// Whether the host can be counted on with the window closed.
    pub fn holds(self) -> bool {
        self == BatteryUse::Unrestricted
    }

    /// What the person reads, wherever the choice is shown.
    pub fn words(self) -> &'static str {
        match self {
            BatteryUse::Unrestricted => {
                "Unrestricted: Android leaves the host running while the phone is idle."
            }
            BatteryUse::Optimised => {
                "Optimised: the phone may stop the host while it is idle, and paired devices lose it until you open \
                 Athena. Choose Unrestricted to keep it reachable."
            }
            BatteryUse::Restricted => {
                "Restricted: the phone allows nothing in the background, so the host runs only while this window is \
                 open. Choose Unrestricted to keep it reachable."
            }
        }
    }
}

/// What the person reads when the phone stopped Athena behind its back for `longest` (see `athena_app::still`): what
/// happened, that Android's own choice did not prevent it, and where the choice that does is.
pub fn held_words(longest: std::time::Duration) -> String {
    let seconds = longest.as_secs();
    let time = if seconds >= 120 {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} s")
    };
    format!(
        "This phone stopped Athena for at least {time} while it was idle, and nothing reached it then. Its maker's \
         battery manager does that, whatever is chosen for Android. Allow Athena to run in the background there."
    )
}

/// Another app's privileged service (Shizuku, Stellar or any other), running beside Athena's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rival {
    /// The name the person knows: the owner app's, as the launcher shows it.
    pub name: String,
    /// The owner app's package, which is opened to stop or start its service.
    pub package: String,
    pub pid: u32,
}

impl Rival {
    /// The phone's report, "pid package name" per line; what cannot be read is left out.
    pub fn parse(lines: &str) -> Vec<Rival> {
        lines
            .lines()
            .filter_map(|line| {
                let (pid, rest) = line.trim().split_once(' ')?;
                let (package, name) = rest.split_once(' ').unwrap_or((rest, rest));
                Some(Rival {
                    name: name.trim().to_owned(),
                    package: package.to_owned(),
                    pid: pid.parse().ok()?,
                })
            })
            .collect()
    }
}

/// An app that asked and was refused, waiting for a person's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRequest {
    pub id: AppId,
    pub label: String,
    pub package: String,
    pub place: String,
    /// The first part of the certificate the app is signed with, for telling two apps of one name apart.
    pub signed_by: String,
    /// As in [`AppRow::apis`].
    pub apis: Vec<String>,
}

/// Which kind of party the Access page lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccessTab {
    #[default]
    Computers,
    Apps,
}

impl AccessTab {
    pub const ALL: [AccessTab; 2] = [AccessTab::Computers, AccessTab::Apps];
    /// The name the tab shown is kept under.
    pub const PREFERENCE: &'static str = "access_tab";

    /// What is kept on disk, and the switch's id for it.
    pub fn id(self) -> &'static str {
        match self {
            AccessTab::Computers => "computers",
            AccessTab::Apps => "apps",
        }
    }

    pub fn from_id(id: &str) -> Option<AccessTab> {
        AccessTab::ALL.into_iter().find(|tab| tab.id() == id)
    }
}

/// Whether a row of the Access page answers the search `query`. Every word of the query must be found, without case, in one
/// of the row's `words` (its name, package, key, the APIs it is reached through); "always" matches access until revoked,
/// "expiring" access that ends within the hour, and "via" is only read as a word that joins ("via Stellar").
pub(crate) fn matches_search(
    query: &str,
    words: &[&str],
    always: bool,
    seconds_left: Option<u64>,
) -> bool {
    let words: Vec<String> = words
        .iter()
        .map(|word| word.to_lowercase().replace(' ', ""))
        .collect();
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|term| term != "via")
        .all(|term| match term.as_str() {
            "always" => always,
            "expiring" => seconds_left.is_some_and(|left| left < 3600),
            term => words.iter().any(|word| word.contains(term)),
        })
}

/// Whether the window moves: as the system asks, or always still, or always moving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    System,
    Reduced,
    Full,
}

impl Motion {
    pub const ALL: [Motion; 3] = [Motion::System, Motion::Reduced, Motion::Full];
    /// The name the choice is kept under.
    pub const PREFERENCE: &'static str = "motion";

    pub fn id(self) -> &'static str {
        match self {
            Motion::System => "system",
            Motion::Reduced => "reduced",
            Motion::Full => "full",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Motion::System => "System",
            Motion::Reduced => "Reduced",
            Motion::Full => "Full",
        }
    }

    pub fn from_id(id: &str) -> Option<Motion> {
        Motion::ALL.into_iter().find(|motion| motion.id() == id)
    }

    /// Whether the window keeps still, when the system asks for less motion or not.
    pub fn reduced(self, system: bool) -> bool {
        match self {
            Motion::System => system,
            Motion::Reduced => true,
            Motion::Full => false,
        }
    }
}

/// The order of the Access page's lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccessSort {
    /// The one allowed most recently first: what is new is what a person looks for. The default.
    #[default]
    Newest,
    /// By name, as a person reads it.
    Name,
    /// The one that ends soonest first; those until revoked last.
    TimeLeft,
}

impl AccessSort {
    pub const ALL: [AccessSort; 3] = [AccessSort::Newest, AccessSort::Name, AccessSort::TimeLeft];

    pub fn name(self) -> &'static str {
        match self {
            AccessSort::Name => "Name",
            AccessSort::TimeLeft => "Time left",
            AccessSort::Newest => "Newest",
        }
    }

    /// Put `rows` in this order. `name`, `left` and `since` read one row; ties keep the order they came in.
    pub fn apply<T>(
        self,
        rows: &mut [T],
        name: impl Fn(&T) -> String,
        left: impl Fn(&T) -> Option<u64>,
        since: impl Fn(&T) -> u64,
    ) {
        match self {
            AccessSort::Name => rows.sort_by_cached_key(|row| name(row).to_lowercase()),
            AccessSort::TimeLeft => rows.sort_by_key(|row| left(row).unwrap_or(u64::MAX)),
            AccessSort::Newest => rows.sort_by_key(|row| std::cmp::Reverse(since(row))),
        }
    }
}

/// How long an answer allows: an hour, or until revoked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allow {
    OneHour,
    Always,
}

/// What happened, as the activity page lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityRow {
    pub tone: Tone,
    /// "Connected", "Refused", "Cut off".
    pub what: String,
    /// Which device.
    pub who: String,
    /// What it was about: the command, the service called, the method that is not offered; empty when nothing more to say.
    pub detail: String,
    /// "2 min ago".
    pub when: String,
    /// How many identical events in a row this stands for, the newest one being `when`.
    pub count: u32,
}

/// How the privileged process is started from the phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartMethod {
    /// Over the phone's own wireless debugging, after pairing once.
    Wireless,
    /// With `su`, on a rooted phone.
    Root,
    /// Reload the installed server in its current shell or root process.
    Restart,
}

/// An app attached to the privileged process, and which of its APIs it speaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceClient {
    pub user: u32,
    pub package: String,
    /// "Shizuku", "Stellar" or "Athena".
    pub api: String,
}

/// The privileged process, as the window shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceInfo {
    /// Whose rights it has: "Shell" (ADB), "Root", or "uid N".
    pub runs_as: String,
    /// The APIs it speaks, each with its version, for example "Shizuku 13".
    pub apis: Vec<String>,
    /// Apps attached now.
    pub clients: Vec<ServiceClient>,
}

impl ServiceInfo {
    /// What the Android side reports: `state` is one fact per line ("uid 2000", "shizuku-api 13.6", "stellar-api 103"), and
    /// `clients` one app per line ("uid pid package api"). Lines that are not understood are left out rather than guessed at.
    pub fn parse(state: &str, clients: &str) -> Self {
        let mut runs_as = String::from("an unknown uid");
        let mut apis = Vec::new();
        for line in state.lines() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "uid" => {
                    runs_as = match value.trim() {
                        "0" => "root".to_owned(),
                        "2000" => "shell".to_owned(),
                        other => format!("uid {other}"),
                    }
                }
                "athena-api" => apis.push(format!("Athena {}", value.trim())),
                "shizuku-api" => apis.push(format!("Shizuku {}", value.trim())),
                // The Stellar API numbers its versions as major * 100 + minor * 10 + patch.
                "stellar-api" => {
                    if let Ok(code) = value.trim().parse::<u32>() {
                        apis.push(format!(
                            "Stellar {}.{}.{}",
                            code / 100,
                            code / 10 % 10,
                            code % 10
                        ));
                    }
                }
                _ => {}
            }
        }
        let clients = clients
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let (uid, _pid, package, api) =
                    (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
                let api = match api {
                    "shizuku" => "Shizuku",
                    "stellar" => "Stellar",
                    "athena" => "Athena",
                    _ => return None,
                };
                Some(ServiceClient {
                    user: uid.parse::<u32>().ok()? / 100_000,
                    package: package.to_owned(),
                    api: api.to_owned(),
                })
            })
            .collect();
        Self {
            runs_as,
            apis,
            clients,
        }
    }

    /// Same live attachments as Connect, scoped to the Android profile and deduplicated across processes.
    pub fn routes(&self, user: u32, package: &str) -> Vec<String> {
        let mut routes = Vec::new();
        for client in &self.clients {
            if client.user == user && client.package == package && !routes.contains(&client.api) {
                routes.push(client.api.clone());
            }
        }
        routes
    }
}

/// Everything the screen shows and asks for.
pub trait Backend: Send + Sync + 'static {
    fn fonts(&self) -> Option<&dyn FontPicker> {
        None
    }
    /// This device's identity, to be given to the device that should trust it.
    fn identity(&self) -> String;
    fn host_on(&self) -> bool;
    /// Switch the host on or off. The error is shown to the person as it is.
    fn set_host(&self, on: bool) -> Result<(), String>;
    /// What another device is given to reach this one, while the host runs.
    fn connect_code(&self) -> Option<String>;
    /// Where the running host can be dialled on this network, as `ip:port`.
    fn endpoints(&self) -> Vec<String>;
    /// The computers allowed to reach this phone's ADB.
    fn devices(&self) -> Vec<DeviceRow>;
    fn revoke_device(&self, device: &DeviceId) -> Result<(), String>;
    fn device_requests(&self) -> Vec<DeviceRequest>;
    /// The person tapped `sequence` for the pairing with `device` (none: they cancelled).
    fn answer_pairing(&self, device: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), String>;
    /// This device is a computer: a paired device runs commands here, rather than reaching an ADB.
    fn is_computer(&self) -> bool {
        false
    }
    /// The apps on this phone allowed to call its privileged service.
    fn apps(&self) -> Vec<AppRow>;
    fn revoke_app(&self, app: &AppId) -> Result<(), String>;
    fn app_requests(&self) -> Vec<AppRequest>;
    fn allow_app(&self, app: &AppId, how: Allow) -> Result<(), String>;
    fn dismiss_app(&self, app: &AppId);
    /// The newest events first.
    fn activity(&self) -> Vec<ActivityRow>;
    /// What went wrong for the apps (refused, not offered, failed), newest first: the Diagnostics page's problems.
    fn problems(&self) -> Vec<ActivityRow> {
        Vec::new()
    }
    /// Forget what the apps did.
    fn clear_activity(&self) {}
    /// Put text on the system clipboard.
    fn copy(&self, text: &str) -> Result<(), String>;
    /// Whether the person asked the system for less motion.
    fn reduced_motion(&self) -> bool;
    /// What the person chose to look at: the system's mode, or one palette.
    fn appearance(&self) -> Appearance;
    fn set_appearance(&self, appearance: Appearance) -> Result<(), String>;
    /// The accent colour the person chose.
    fn accent(&self) -> Accent;
    fn set_accent(&self, accent: Accent) -> Result<(), String>;
    /// The privileged process that serves the apps' Shizuku and Stellar APIs, when one is running and has reached this app.
    fn service(&self) -> Option<ServiceInfo>;
    /// Ask the privileged process to end.
    fn stop_service(&self) -> Result<(), String>;
    /// Start the privileged process from the phone itself; returns at once, and `start_progress` follows it.
    fn start_service(&self, method: StartMethod) -> Result<(), String>;
    /// The phone is bringing up the service or waiting for its replacement.
    fn service_starting(&self) -> bool {
        false
    }
    /// Where the last start is, in words, or `None` when none was tried.
    fn start_progress(&self) -> Option<String>;
    /// Whether this app has paired with the phone's own wireless debugging.
    fn adb_paired(&self) -> bool;
    /// Whether `su` is on this phone.
    fn root_available(&self) -> bool;
    /// Begin pairing with the phone's own wireless debugging (its notification and Settings page).
    fn begin_pairing(&self) -> Result<(), String>;
    /// The line to run from a computer, over ADB, to start the privileged process.
    fn service_command(&self) -> String;
    /// A yes-or-no choice about how this phone behaves.
    fn flag(&self, flag: Flag) -> bool;
    fn set_flag(&self, flag: Flag, on: bool) -> Result<(), String>;
    /// A choice about how the window looks that is kept between runs (which tab a switch shows, the side its slime rests on),
    /// by its name; `None` until it is chosen, or where nothing is kept.
    fn preference(&self, name: &str) -> Option<String> {
        let _ = name;
        None
    }
    fn set_preference(&self, name: &str, value: &str) -> Result<(), String> {
        let _ = (name, value);
        Ok(())
    }
    /// The launcher icon of the app `package` as encoded image bytes (PNG), or `None`: the row then shows its initials. Kept by
    /// the backend, so that asking at every frame costs nothing.
    fn app_icon(&self, package: &str) -> Option<bytes::Bytes> {
        let _ = package;
        None
    }
    /// Open an address in the browser, at the person's press (the About page's support button).
    fn open_url(&self, url: &str) -> Result<(), String> {
        let _ = url;
        Err("no browser here".to_owned())
    }
    /// Wakes when anything the screen shows may have changed from outside it (a device asked for access).
    fn changes(&self) -> tokio::sync::watch::Receiver<u64>;
    /// The name this device shows the other side (a computer when this phone answers, a phone when this computer asks);
    /// `None` where it keeps none.
    fn profile_name(&self) -> Option<String> {
        None
    }
    /// The picture it shows with the name.
    fn profile_face(&self) -> Option<Face> {
        None
    }
    fn set_profile_name(&self, name: &str) -> Result<(), String> {
        let _ = name;
        Err("Not on this device.".to_owned())
    }
    /// Ask the person for a picture; it becomes the profile's when they choose one, and [`Backend::changes`] says so.
    fn choose_profile_picture(&self) -> Result<(), String> {
        Err("Not on this device.".to_owned())
    }
    fn clear_profile_picture(&self) -> Result<(), String> {
        Err("Not on this device.".to_owned())
    }
    /// Make this device a new one: a new key, which every other side must allow again.
    fn reset_identity(&self) -> Result<(), String> {
        Err("Not on this device.".to_owned())
    }
    /// Whether the system is in its dark mode, when this backend can ask it directly; `None` leaves it to the window.
    fn system_dark(&self) -> Option<bool> {
        None
    }
    /// Only local Android builds offer restoration through an already running privileged service.
    fn wireless_restore(&self) -> Option<bool> {
        None
    }
    fn configure_wireless_restore(&self) -> Result<(), String> {
        Err("Wireless restore is unavailable in this build.".to_owned())
    }
    /// Whether an app's request may be drawn over the screen the moment it is made; `None` where there is no such thing (a
    /// computer, where the window itself asks).
    fn overlay_allowed(&self) -> Option<bool> {
        None
    }
    /// Open the system's page where the person lets Athena draw requests over other apps.
    fn open_overlay_settings(&self) -> Result<(), String> {
        Err("Not on this device.".to_owned())
    }
    /// How the system treats Athena when its window is not there; `None` where the system has no such choice (a computer).
    fn battery_use(&self) -> Option<BatteryUse> {
        None
    }
    /// Open the system's page where the person chooses how Athena may use the battery.
    fn open_battery_settings(&self) -> Result<(), String> {
        Err("Not on this device.".to_owned())
    }
    /// The longest the system held Athena still while its host ran, since Athena started, when it did (see
    /// `athena_app::still`): the host was not reachable then, whatever this window showed.
    fn held_still(&self) -> Option<std::time::Duration> {
        None
    }
    /// Open the system's battery page, where a phone's own battery manager is.
    fn open_battery_manager(&self) -> Result<(), String> {
        Err("Not on this device.".to_owned())
    }
    /// Other apps' privileged services (Shizuku, Stellar or any other) running beside Athena's, as its process sees them;
    /// empty without it.
    fn rivals(&self) -> Vec<Rival> {
        Vec::new()
    }
    /// The Shizuku or Stellar managers installed on this device, by name.
    fn installed_managers(&self) -> Vec<String> {
        Vec::new()
    }
    /// End the other services, as the person asked; how many were told to end.
    fn stop_rivals(&self) -> Result<u32, String> {
        Err("Not on this device.".to_owned())
    }
    /// Open the app `package`, the owner of a service running beside Athena's.
    fn open_manager(&self, _package: &str) -> Result<(), String> {
        Err("Not on this device.".to_owned())
    }
    /// The other phones this device reaches, when it reaches any (a phone controlling another): the Connect page's Other
    /// phones card and the Activity page's Terminal speak to it.
    fn desk(&self) -> Option<Arc<dyn desktop::DesktopBackend>> {
        None
    }
    /// The person's choices about the network; `None` on a backend that has none.
    fn network(&self) -> Option<NetworkChoices> {
        None
    }
    /// Keep the network as chosen and make the host match it. Whether a running host was started again for that (its
    /// open sessions ended); being found or not never needs it.
    fn set_network(&self, _choices: &NetworkChoices) -> Result<bool, String> {
        Err("Not on this device.".to_owned())
    }
}

/// A backend the components share; two links are equal when they are the same backend.
#[derive(Clone)]
pub struct Link(pub Arc<dyn Backend>);

impl PartialEq for Link {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The window's configuration, for the frontend to launch (adding its own plugins and event loop).
pub fn config(link: Link) -> LaunchConfig {
    terminal_font::launch()
        .with_window(WindowConfig::new(move || Root { link: link.clone() }).with_title("Athena"))
}

/// What a press answered with, floating over the page for a while (see `notices.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    Done(String),
    Problem(String),
}

/// What every page of the window shares.
#[derive(Clone, PartialEq)]
pub(crate) struct Ctx {
    pub link: Link,
    pub palette: Palette,
    /// What was said, floating over the page.
    pub notices: State<Vec<notices::Shown>>,
    pub notice_next: State<u64>,
    /// A page asked for from outside the rail (a phone card's Terminal), taken by the shell and cleared.
    pub go_to: State<Option<usize>>,
    /// Bumped after every action and every outside change, so the screen is read again from the backend only.
    pub refresh: State<u32>,
    /// The answer's duration chosen on the access page.
    pub allow_for: State<String>,
    /// Which kind of party the Access page lists, and in which order.
    pub access_tab: State<AccessTab>,
    pub access_sort: State<AccessSort>,
    /// "activity" or "diagnostics": which half of the Activity page is shown.
    pub activity_tab: State<String>,
    /// The side the Access switch's slime rests on.
    pub slime_side: State<Side>,
    pub terminal_font: State<terminal_font::TerminalFont>,
    pub custom_font: State<Option<terminal_font::TerminalFont>>,
    /// What the Access page's search field holds.
    pub access_search: State<String>,
    /// Where the cards of the Connect and Device pages stand, as the person arranged them.
    pub layout: State<layout::Layout>,
    /// The person is arranging the cards: each has a bar, and hidden ones are listed.
    pub arranging: State<bool>,
    /// The card being moved, while a finger holds it.
    pub drag: State<Option<arrange::Drag>>,
    /// A finger resting on a card, before it lifts.
    pub hold: State<Option<arrange::Press>>,
    /// How tall each card was last laid out, for a moved card to know when it passes another.
    pub card_heights: State<arrange::Heights>,
    /// Whether the window moves, as the person chose; `reduced_motion` is what it comes to now.
    pub motion: State<Motion>,
    pub system_reduced: bool,
    pub reduced_motion: bool,
    /// The palette in use is a dark one.
    pub dark: bool,
    /// Room at the top of every page: a phone's status bar, or a desktop window's own title bar above the pages.
    pub top_inset: f32,
    /// The profile's name as it is typed on the Identity card.
    pub profile_name: State<String>,
    /// The Identity card asks whether to take the picture away.
    pub confirm_picture: State<bool>,
    /// The profile's name is being edited on the Identity card.
    pub editing_name: State<bool>,
    /// The Identity card asks whether to really make this device a new one.
    pub confirm_reset: State<bool>,
    /// The relay's address as it is typed on the Network card, and whether the person chose a relay of their own that is
    /// not named yet: nothing changes until it is.
    pub relay_url: State<String>,
    pub naming_relay: State<bool>,
    /// The other phones this device reaches (see [`Backend::desk`]), and what their card and terminal keep between draws: the
    /// connect code being typed, the terminal's line, the phone being renamed and the name typed, and the phone asked about
    /// (taking its picture away here, or forgetting it).
    pub desk: Option<desktop::DeskLink>,
    pub phone_code: State<String>,
    pub terminal_line: State<String>,
    pub editing_phone: State<Option<String>>,
    pub edit_phone_name: State<String>,
    pub asking_phone: State<Option<String>>,
    pub forgetting_phone: State<Option<String>>,
}

impl Ctx {
    /// Tell the screen to read the backend again. The new value is computed before the write: the read guard of `peek`
    /// must not be alive while the state is written.
    pub fn bump(&self) {
        let mut refresh = self.refresh;
        let next = refresh.peek().wrapping_add(1);
        refresh.set(next);
    }

    pub fn say(&self, result: Result<String, String>) {
        let (mut stack, mut next) = (self.notices, self.notice_next);
        let mut shown = stack.peek().clone();
        let mut id = *next.peek();
        notices::push(
            &mut shown,
            &mut id,
            match result {
                Ok(words) => Notice::Done(words),
                Err(words) => Notice::Problem(words),
            },
        );
        next.set(id);
        stack.set(shown);
        self.bump();
    }

    /// Show the page `index` of the rail, as a press on it would.
    pub fn go_to(&self, index: usize) {
        let mut go_to = self.go_to;
        go_to.set(Some(index));
    }
}

/// What every window's root sets up the same way: the outside-change wake, the motion choice, the palette and the toolkit's
/// theme, and the shared states of [`Ctx`]. A hook: called once per render of a root, always in the same order.
fn use_ctx(link: &Link, top_inset: f32) -> Ctx {
    let backend = link.0.clone();
    let mut refresh = use_state(|| 0_u32);
    let mut wake = backend.changes();
    use_hook(move || {
        spawn(async move {
            while wake.changed().await.is_ok() {
                let next = refresh.peek().wrapping_add(1);
                refresh.set(next);
            }
        })
    });
    // The other phones change on their own too (a phone answered, a command printed): the window is drawn again then.
    let desk = backend.desk();
    use_hook({
        let desk = desk.clone();
        move || {
            if let Some(desk) = desk {
                let mut wake = desk.changes();
                spawn(async move {
                    while wake.changed().await.is_ok() {
                        let next = refresh.peek().wrapping_add(1);
                        refresh.set(next);
                    }
                });
            }
        }
    });
    let _ = *refresh.read();
    // Asked once: the answer comes from a process the system starts, which must not run at every frame of a drag.
    let system_reduced = use_hook({
        let backend = backend.clone();
        move || backend.reduced_motion()
    });
    let motion = use_state({
        let backend = backend.clone();
        move || {
            backend
                .preference(Motion::PREFERENCE)
                .and_then(|id| Motion::from_id(&id))
                .unwrap_or_default()
        }
    });
    let reduced_motion = motion.read().reduced(system_reduced);
    // For every cut line (sliding_line), which glides only where motion is not reduced.
    let mut reduced_shared = use_state(|| reduced_motion);
    reduced_shared.set_if_modified(reduced_motion);
    use_hook(move || provide_context(sliding_line::ReducedMotion(reduced_shared)));

    // The system's own mode. The window's value is the one the platform reports, and is what a desktop has; where the
    // backend can ask the system itself it does (the Android native activity keeps the mode it was started with), and the
    // window's value is then read only so that a change of it draws the window again.
    let window_dark =
        *Platform::get().current_window().preferred_theme.read() == PreferredTheme::Dark;
    let system_dark = backend.system_dark().unwrap_or(window_dark);
    let (palette, dark) = backend.appearance().resolve(system_dark, backend.accent());
    let mut toolkit = use_init_theme(move || theme::theme(palette, dark));
    toolkit.set_if_modified(theme::theme(palette, dark));

    let custom_font = use_state(|| {
        let bytes = backend.fonts()?.saved()?;
        let font = terminal_font::TerminalFont::custom(&bytes).ok()?;
        Platform::get().load_font(font.family.clone(), bytes);
        Some(font)
    });
    Ctx {
        link: link.clone(),
        palette,
        notices: use_state(Vec::new),
        notice_next: use_state(|| 0),
        go_to: use_state(|| None),
        refresh,
        allow_for: use_state(|| "hour".to_owned()),
        access_tab: use_state({
            let backend = backend.clone();
            move || {
                backend
                    .preference(AccessTab::PREFERENCE)
                    .and_then(|id| AccessTab::from_id(&id))
                    .unwrap_or_default()
            }
        }),
        access_sort: use_state(AccessSort::default),
        activity_tab: use_state(|| "activity".to_owned()),
        custom_font,
        terminal_font: use_state({
            let backend = backend.clone();
            move || {
                use terminal_font::TerminalFont;
                let mut font = backend
                    .preference(TerminalFont::PREFERENCE)
                    .and_then(|id| TerminalFont::from_id(&id, custom_font.peek().as_ref()))
                    .unwrap_or_else(|| TerminalFont::ALL[0].clone());
                font.ligatures =
                    backend.preference(TerminalFont::LIGATURES).as_deref() != Some("off");
                font
            }
        }),
        slime_side: use_state({
            let backend = backend.clone();
            move || {
                backend
                    .preference(Side::PREFERENCE)
                    .and_then(|id| Side::from_id(&id))
                    .unwrap_or_default()
            }
        }),
        access_search: use_state(String::new),
        layout: use_state({
            let backend = backend.clone();
            move || {
                backend
                    .preference(layout::Layout::PREFERENCE)
                    .map(|line| layout::Layout::from_line(&line))
                    .unwrap_or_default()
            }
        }),
        arranging: use_state(|| false),
        drag: use_state(|| None),
        hold: use_state(|| None),
        card_heights: use_state(Default::default),
        motion,
        system_reduced,
        reduced_motion,
        dark,
        top_inset,
        profile_name: use_state({
            let backend = backend.clone();
            move || backend.profile_name().unwrap_or_default()
        }),
        confirm_picture: use_state(|| false),
        editing_name: use_state(|| false),
        confirm_reset: use_state(|| false),
        relay_url: use_state({
            let backend = backend.clone();
            move || backend.network().map(|n| n.relay).unwrap_or_default()
        }),
        naming_relay: use_state(|| false),
        desk: desk.map(desktop::DeskLink),
        phone_code: use_state(String::new),
        terminal_line: use_state(String::new),
        editing_phone: use_state(|| None),
        edit_phone_name: use_state(String::new),
        asking_phone: use_state(|| None),
        forgetting_phone: use_state(|| None),
    }
}

#[derive(PartialEq)]
struct Root {
    link: Link,
}

impl Component for Root {
    fn render(&self) -> impl IntoElement {
        // The phone draws under its status bar: the page starts below it.
        let ctx = use_ctx(&self.link, 52.);
        let backend = self.link.0.clone();
        let palette = ctx.palette;

        let nav = Nav {
            drum: [
                NavItem {
                    name: "Connect",
                    icon: lucide::cable,
                },
                NavItem {
                    name: "Access",
                    icon: lucide::shield_check,
                },
                NavItem {
                    name: "Activity",
                    icon: lucide::activity,
                },
            ],
            fixed: NavItem {
                name: "Device",
                icon: lucide::smartphone,
            },
        };
        let body: Rc<dyn Fn(usize) -> Element> = {
            let ctx = ctx.clone();
            Rc::new(move |index| match index {
                0 => screens::connect(&ctx),
                1 => screens::access(&ctx),
                2 => screens::activity(&ctx),
                _ => screens::device(&ctx),
            })
        };
        let footer: Rc<dyn Fn(usize) -> Option<Element>> = {
            let ctx = ctx.clone();
            Rc::new(move |index| match index {
                1 => Some(screens::access_switch(&ctx).into()),
                2 => Some(screens::activity_footer(&ctx)),
                _ => arrange::footer(&ctx),
            })
        };
        // Moving on reads the backend again.
        let on_navigate = {
            let ctx = ctx.clone();
            EventHandler::new(move |_: usize| ctx.bump())
        };
        let attention = (!backend.device_requests().is_empty()
            || !backend.app_requests().is_empty())
        .then_some(1);
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .background(palette.background)
            .color(palette.text)
            // A moved card is followed from here, above the pages and their scroll (see arrange.rs).
            .on_capture_global_pointer_move({
                let ctx = ctx.clone();
                move |e: Event<PointerEventData>| arrange::follow(&ctx, &e)
            })
            .on_capture_global_pointer_up({
                let ctx = ctx.clone();
                move |e: Event<PointerEventData>| arrange::let_go(&ctx, &e)
            })
            .child(Shell {
                palette,
                nav,
                body,
                footer,
                // The Activity page while it shows the terminal, which is read from its end.
                follows_end: {
                    let ctx = ctx.clone();
                    Rc::new(move |index| index == 2 && screens::shows_terminal(&ctx))
                },
                attention,
                reduced_motion: ctx.reduced_motion,
                on_navigate,
                go_to: ctx.go_to,
            })
            .child(notices::Notices {
                palette,
                stack: ctx.notices,
                // Below the status bar.
                place: notices::Place::Top(ctx.top_inset - 12.),
                reduced_motion: ctx.reduced_motion,
            })
    }
}

/// The local patches of the toolkit's text field (see `vendor/freya-components/PATCHES.md`) are tested where the toolkit is
/// built as Athena builds it. Not formatted from here, so the file stays as the toolkit formats it.
#[cfg(all(test, not(target_os = "android")))]
#[path = "../../../vendor/freya-components/tests/input_editor.rs"]
#[rustfmt::skip]
mod toolkit_input_editor;

#[cfg(test)]
mod tests {
    use super::*;

    /// The host is promised with the window closed under one of the system's three choices only, and under the other two
    /// the person is told which one to make.
    #[test]
    fn only_unrestricted_battery_use_holds_the_host_and_the_others_name_the_choice_to_make() {
        let holding: Vec<_> = BatteryUse::ALL.into_iter().filter(|b| b.holds()).collect();
        assert_eq!(holding, [BatteryUse::Unrestricted]);
        for battery in [BatteryUse::Optimised, BatteryUse::Restricted] {
            assert!(
                battery.words().contains("Choose Unrestricted"),
                "{battery:?} does not say what to choose"
            );
        }
        assert_ne!(
            BatteryUse::Optimised.words(),
            BatteryUse::Restricted.words()
        );
    }

    /// A stop is said with its length, in the unit a person reads at a glance, and with where the choice that prevents it
    /// is: not Android's, which did not.
    #[test]
    fn a_stop_is_said_with_its_length_and_names_the_makers_battery_manager() {
        let short = held_words(std::time::Duration::from_secs(50));
        assert!(short.contains("at least 50 s"), "{short}");
        let long = held_words(std::time::Duration::from_secs(250));
        assert!(long.contains("at least 4 min"), "{long}");
        assert!(long.contains("battery manager"), "{long}");
        assert!(!long.contains("Choose Unrestricted"), "{long}");
    }

    #[test]
    fn rivals_are_read_by_owner_with_names_that_have_spaces() {
        let rivals = Rival::parse(
            "812 roro.stellar.manager Stellar\n915 com.example.tool Some Tool\nnot a pid line\n77\n",
        );
        assert_eq!(
            rivals,
            vec![
                Rival {
                    name: "Stellar".to_owned(),
                    package: "roro.stellar.manager".to_owned(),
                    pid: 812,
                },
                Rival {
                    name: "Some Tool".to_owned(),
                    package: "com.example.tool".to_owned(),
                    pid: 915,
                },
            ]
        );
    }

    /// The search finds a row by any of its words, every word of the query has to be found, and the two words about how
    /// long access lasts match that and not the text.
    #[test]
    fn the_access_search_reads_names_keys_apis_and_how_long() {
        let words = ["DarQ Reborn", "com.mohitarora.darqreborn", "Shizuku"];
        assert!(matches_search("", &words, false, Some(30)));
        assert!(matches_search("darq", &words, false, None));
        assert!(matches_search("via shizuku", &words, false, None));
        assert!(!matches_search("via stellar", &words, false, None));
        assert!(matches_search("darq always", &words, true, None));
        assert!(!matches_search("always", &words, false, Some(30)));
        assert!(matches_search("expiring", &words, false, Some(1800)));
        assert!(!matches_search("expiring", &words, false, Some(7200)));
        // A key is found by its first characters, whether typed with the spaces it is shown with or without.
        assert!(matches_search("7c1e22", &["7c1e 22a9 0b31"], false, None));
    }

    /// Motion follows the system until the person chooses, and then their choice whatever the system says.
    #[test]
    fn motion_follows_the_system_until_chosen() {
        assert!(Motion::System.reduced(true) && !Motion::System.reduced(false));
        assert!(Motion::Reduced.reduced(false) && !Motion::Full.reduced(true));
        for motion in Motion::ALL {
            assert_eq!(Motion::from_id(motion.id()), Some(motion));
        }
        assert_eq!(Motion::default(), Motion::System);
    }

    #[test]
    fn the_access_lists_sort_by_name_without_case_soonest_end_first_and_newest_first() {
        // (name, seconds left, allowed at)
        let rows = [
            ("beta", None, 30),
            ("Alpha", Some(600), 10),
            ("gamma", Some(60), 20),
        ];
        let names = |sort: AccessSort| {
            let mut sorted = rows;
            sort.apply(&mut sorted, |r| r.0.to_owned(), |r| r.1, |r| r.2);
            sorted.map(|r| r.0)
        };
        assert_eq!(names(AccessSort::Name), ["Alpha", "beta", "gamma"]);
        // Until revoked never ends, so it comes after every grant that does.
        assert_eq!(names(AccessSort::TimeLeft), ["gamma", "Alpha", "beta"]);
        assert_eq!(names(AccessSort::Newest), ["beta", "gamma", "Alpha"]);
    }

    #[test]
    fn access_matches_connect_across_processes_and_profiles() {
        let info = ServiceInfo::parse(
            "",
            "10001 1 a shizuku\n10001 2 a shizuku\n10001 3 a stellar\n1010001 4 a athena",
        );
        assert_eq!(info.routes(0, "a"), ["Shizuku", "Stellar"]);
        assert_eq!(info.routes(10, "a"), ["Athena"]);
        assert!(info.routes(0, "b").is_empty());
    }

    #[test]
    fn the_report_of_the_process_is_read_as_what_it_is_and_what_is_not_understood_is_left_out() {
        let info = ServiceInfo::parse(
            "uid 2000\nselinux u:r:shell:s0\nathena-api 1\nshizuku-api 13.6\nstellar-api 103\nsdk 36\nsomething else\n",
            "10534 20817 dev.example.a shizuku\n10535 20999 dev.example.b stellar\n10536 1 dev.example.c other\n10537 2 dev.example.d athena\nbroken line\n",
        );
        assert_eq!(info.runs_as, "shell");
        assert_eq!(info.apis, ["Athena 1", "Shizuku 13.6", "Stellar 1.0.3"]);
        assert_eq!(ServiceInfo::parse("athena-api 1\n", "").apis, ["Athena 1"]);
        assert_eq!(
            info.clients,
            [
                ServiceClient {
                    user: 0,
                    package: "dev.example.a".into(),
                    api: "Shizuku".into()
                },
                ServiceClient {
                    user: 0,
                    package: "dev.example.b".into(),
                    api: "Stellar".into()
                },
                ServiceClient {
                    user: 0,
                    package: "dev.example.d".into(),
                    api: "Athena".into()
                },
            ]
        );
        assert_eq!(ServiceInfo::parse("uid 0\n", "").runs_as, "root");
        assert_eq!(ServiceInfo::parse("uid 1234\n", "").runs_as, "uid 1234");
    }
}
