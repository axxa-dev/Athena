//! The interface. It knows a [`Backend`] and nothing else: no network, no key, no permission rule. A frontend
//! (Android entry, desktop window) gives it a backend and launches the configuration it returns.
//!
//! Nothing here runs on a timer. The screen is drawn when a person touches it, and when the backend says something
//! changed from outside (a device asked for access): a task sleeps on that signal, so an open window nobody touches
//! costs nothing and still shows a request the moment it arrives.
mod about;
mod completion;
pub mod desktop;
mod flags;
mod layout;
mod theme;

pub use flags::Flag;
use std::sync::Arc;
mod fonts;
pub use fonts::{FontPicker, FontReply};
pub mod native;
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
    fn terminal_picker(&self, _voice: bool) -> Option<String> {
        None
    }
    fn terminal_result(&self) -> Option<String> {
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
