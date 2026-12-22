//! The window on a computer: the phones it reaches, a terminal that runs on the chosen one, a console of what happened (and
//! the phone's own log when the person asks for it), and the computer's own page with the name and picture a phone is
//! shown. The same shell, rail, palettes and cards as on the phone; the pages are a computer's.
//!
//! It knows a [`DesktopBackend`] and nothing else. What the phone's pages also need (appearance, motion, identity, the
//! About card) goes through a [`Bridge`] that answers them from the desktop backend and has nothing for the rest.
use crate::{Accent, Appearance, DeviceId, DeviceRequest, DeviceRow, Face, NetworkChoices};
// What the bridge to the phone pages names; the phone itself has no bridge.
#[cfg(not(target_os = "android"))]
use crate::{
    ActivityRow, Allow, AppId, AppRequest, AppRow, Backend, Flag, ServiceInfo, StartMethod,
};
use std::sync::Arc;

/// One interactive transport. Output goes directly to a bounded screen; no
/// unbounded message queue or per-frame IPC copy of the terminal history.
pub type TerminalOutput = Box<dyn Fn(&[u8]) + Send + Sync>;
pub type TerminalFinish = Box<dyn FnOnce(Result<Option<i32>, String>) + Send>;
pub struct TerminalIo {
    /// Application protocol bootstrap for a mobile session, never user text.
    pub session: Option<String>,
    pub size: (u16, u16),
    pub keys: tokio::sync::mpsc::Receiver<athena_api::shell::Keys>,
    pub output: TerminalOutput,
    pub finish: TerminalFinish,
}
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
    /// A computer, not a phone: it has a terminal but no phone log.
    #[serde(default)]
    pub computer: bool,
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

/// Data subscriptions are independent of frame rate. All preserves standalone clients.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Feed {
    #[default]
    All,
    Devices,
    Terminal,
    Console,
    Computer,
    Profile,
}

/// Everything the computer's window shows and asks for. Calls return at once; what takes time (connecting, a command, a
/// file dialog) is told through [`DesktopBackend::changes`] when it is done.
pub trait DesktopBackend: Send + Sync + 'static {
    fn observe(&self, _feed: Feed) {}
    fn record_event(&self, _event: athena_api::diagnostics::Event) {}
    /// Only requested on explicit entry or refresh, never by a paint pass.
    fn diagnostic_reports(
        &self,
    ) -> (
        athena_api::diagnostics::Report,
        Option<athena_api::diagnostics::Report>,
    ) {
        (Default::default(), None)
    }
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

    /// Opens a live shell or an ADB PTY. False when no live transport is available.
    fn terminal(&self, _key: &str, _serial: &str, _io: TerminalIo) -> bool {
        false
    }
    /// Whether [`Self::own_terminal`] can be asked for here.
    fn has_own_terminal(&self) -> bool {
        false
    }
    /// Opens a live shell on the device this runs on.
    fn own_terminal(&self, _io: TerminalIo) -> bool {
        false
    }
    /// Run a line on the device `key`, or refuse when it is not open: a shell command, or `adb …` for a phone.
    fn run(&self, key: &str, line: &str) -> Result<(), String>;
    fn stop_run(&self, id: u64);
    /// Newest first.
    fn runs(&self) -> Vec<RunItem>;
    fn clear_runs(&self);
    /// Athena's own events, newest first; the followed phone's log is kept apart ([`Self::log`]).
    fn console(&self) -> Vec<ConsoleItem>;
    fn clear_console(&self);
    /// The phone whose log is followed, by key.
    fn logcat(&self) -> Option<String>;
    /// Follow the log of the phone `key`, or stop following it (`None`).
    fn set_logcat(&self, key: Option<String>) -> Result<(), String>;
    /// The followed phone's log, newest first; each line's tone is its priority (error, warning, information, other).
    fn log(&self) -> Vec<ConsoleItem>;
    fn clear_log(&self);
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
#[cfg(not(target_os = "android"))]
pub(super) struct Bridge(pub(super) Arc<dyn DesktopBackend>);

#[cfg(not(target_os = "android"))]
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
        // The engine's clipboard: the one its text fields use, and memory in a headless test.
        xen::clipboard::write(text)
            .then_some(())
            .ok_or_else(|| "The clipboard did not take the text".into())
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
