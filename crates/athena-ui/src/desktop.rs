//! The window on a computer: the phones it reaches, a terminal that runs on the chosen one, a console of what happened (and
//! the phone's own log when the person asks for it), and the computer's own page with the name and picture a phone is
//! shown. The same shell, rail, palettes and cards as on the phone; the pages are a computer's.
//!
//! It knows a [`DesktopBackend`] and nothing else. What the phone's pages also need (appearance, motion, identity, the
//! About card) goes through a [`Bridge`] that answers them from the desktop backend and has nothing for the rest.
use crate::{
    Accent, Appearance, DeviceId, DeviceRequest, DeviceRow, Face, FailureStep, Failures,
    LanguageChoices, LanguageStep, NetworkChoices, UpdateStep, Updates, text::t,
};
use athena_api::{Said, Sentence, Words};
// What the bridge to the phone pages names; the phone itself has no bridge.
#[cfg(not(target_os = "android"))]
use crate::{
    ActivityRow, Allow, AppId, AppRequest, AppRow, Backend, Flag, ServiceInfo, StartMethod,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// One interactive transport. Output goes directly to a bounded screen; no
/// unbounded message queue or per-frame IPC copy of the terminal history.
pub type TerminalOutput = Box<dyn Fn(&[u8]) + Send + Sync>;
pub type TerminalFinish = Box<dyn FnOnce(Result<Option<i32>, Sentence>) + Send>;
pub type TerminalBegun = Box<dyn FnOnce(Arc<dyn Shell>) + Send>;
pub struct TerminalIo {
    /// Application protocol bootstrap for a mobile session, never user text.
    pub session: Option<String>,
    /// The folder [`DesktopBackend::own_terminal`] starts in; the person's own without one.
    pub folder: Option<PathBuf>,
    pub size: (u16, u16),
    pub keys: tokio::sync::mpsc::Receiver<athena_api::shell::Keys>,
    pub output: TerminalOutput,
    /// Called once the shell runs, by a backend whose system tells more of it than what it writes.
    pub begun: TerminalBegun,
    pub finish: TerminalFinish,
}
/// A shell of this computer while it runs, as the system tells of it.
pub trait Shell: Send + Sync {
    /// The folder it is in: by its name in `known`, if it is one of those.
    fn folder(&self, known: &[&Path]) -> Option<PathBuf>;
    /// Whether it reads a line now: nothing it started has the terminal, and it runs nothing itself.
    fn reads(&self) -> bool;
    /// The line that has it go to `folder`. None if there is no such folder it may go to, or if nobody knows here how that
    /// is written for it.
    fn way_to(&self, folder: &Path) -> Option<String>;
    /// `files` as they are named in a line for it. None if one of them cannot be.
    fn names(&self, files: &[PathBuf]) -> Option<String>;
}
/// Whether a phone is open for `adb`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PhoneLink {
    Off,
    /// Asking it, opening the port, connecting adb: the sentence says which.
    Opening(Sentence),
    Open {
        serial: String,
    },
    Failed(Sentence),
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
    pub seen: Sentence,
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
    /// What it wrote, or why it did not run.
    pub output: Said,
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
    pub when: Sentence,
    pub tone: LineTone,
    pub text: Said,
}

/// The terminal as other applications of this person may show it (`native/lend.rs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Lending {
    /// The person has it on.
    pub on: bool,
    /// Why nobody can ask for it although it is on.
    pub failed: Option<Sentence>,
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

/// What the system tells the person of outside of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Matter {
    /// A device asks to pair with this one.
    Pairing,
    /// There is a newer Athena.
    Update,
}

/// The person pressed what they were told, and the window is to come to the front with it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Called {
    pub matter: Matter,
    /// What lets it come to the front, from a desktop that gives that ([`xen::Handover`]).
    pub leave: Option<String>,
}

/// Everything the computer's window shows and asks for. Calls return at once; what takes time (connecting, a command, a
/// file dialog) is told through [`DesktopBackend::changes`] when it is done.
pub trait DesktopBackend: Send + Sync + 'static {
    /// See [`crate::Backend::extensions`].
    fn extensions(&self) -> Option<&dyn crate::extensions::Extensions> {
        None
    }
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
    fn startup(&self) -> Result<bool, Sentence> {
        Err(t!("Startup cannot be changed in this preview."))
    }
    fn set_startup(&self, _enabled: bool) -> Result<(), Sentence> {
        Err(t!("Startup cannot be changed in this preview."))
    }
    fn fonts(&self) -> Option<&dyn crate::FontPicker> {
        None
    }
    /// This computer's key.
    fn identity(&self) -> String;
    fn appearance(&self) -> Appearance;
    fn set_appearance(&self, appearance: Appearance) -> Result<(), Sentence>;
    fn accent(&self) -> Accent;
    fn set_accent(&self, accent: Accent) -> Result<(), Sentence>;
    fn preference(&self, name: &str) -> Option<String>;
    fn set_preference(&self, name: &str, value: &str) -> Result<(), Sentence>;
    /// What everything is written in now.
    fn words(&self) -> Words {
        Words::ENGLISH
    }
    /// The languages there are; `None` where there are none.
    fn languages(&self) -> Option<LanguageChoices> {
        None
    }
    fn language(&self, _step: LanguageStep) -> Result<(), Sentence> {
        Err(t!("Languages cannot be chosen here."))
    }
    /// See [`Backend::failures`].
    fn failures(&self) -> Option<Failures> {
        None
    }
    fn failure(&self, _step: FailureStep) -> Result<(), Sentence> {
        Err(t!("Nothing is kept here."))
    }
    /// See [`Backend::updates`].
    fn updates(&self) -> Option<Updates> {
        None
    }
    fn update(&self, _step: UpdateStep) -> Result<(), Sentence> {
        Err(t!("Not on this device."))
    }
    /// See [`Backend::failure_text`].
    fn failure_text(&self, _name: &str) -> Result<String, Sentence> {
        Err(t!("Nothing is kept here."))
    }
    /// See [`Backend::watchdog`].
    fn watchdog(&self) -> Option<Arc<incidents::Watchdog>> {
        None
    }
    /// Whether the person is told on the desktop of what waits for them while no window is in front.
    fn announces(&self) -> bool {
        false
    }
    /// The window has the keyboard now, or not any more.
    fn in_front(&self, _front: bool) {}
    /// Whether the window is called to the front. Said once.
    fn called(&self) -> Option<Called> {
        None
    }
    fn reduced_motion(&self) -> bool {
        false
    }
    fn open_url(&self, url: &str) -> Result<(), Sentence>;
    fn changes(&self) -> tokio::sync::watch::Receiver<u64>;
    /// What this window is when it is not the real thing, shown in its title bar ("Demo · read-only").
    fn note(&self) -> Option<Sentence> {
        None
    }

    /// The name and picture a phone is shown.
    fn profile_name(&self) -> String;
    fn profile_face(&self) -> Option<Face>;
    fn set_profile_name(&self, name: &str) -> Result<(), Sentence>;
    /// Ask the person for a picture file and make it the profile's.
    fn choose_profile_picture(&self);
    fn clear_profile_picture(&self) -> Result<(), Sentence>;
    /// Make this computer a new one: a new key, every phone closed.
    fn reset_identity(&self) -> Result<(), Sentence>;

    fn phones(&self) -> Vec<PhoneItem>;
    /// Remember the phone a connect code names.
    fn add_phone(&self, code: &str) -> Result<(), Sentence>;
    fn connect(&self, key: &str);
    fn disconnect(&self, key: &str);
    /// Pair with the phone `key`, beside it: both screens show a code to compare.
    fn pair(&self, key: &str);
    /// The person tapped `sequence` for the pairing with `key` (none: they cancelled).
    fn answer_pairing(&self, key: &str, sequence: Option<Vec<u8>>);
    /// Unpair the phone (it is told to forget this device when it can be reached) and forget it here.
    fn forget(&self, key: &str) -> Result<(), Sentence>;
    /// Ask the device to take this name: its own, kept on it. `Ok` once it was asked; what it answered is said in the
    /// console, and its name here changes when it has changed there.
    fn rename(&self, key: &str, name: &str) -> Result<(), Sentence>;
    /// Ask the person for a picture file and ask the device to wear it.
    fn choose_phone_picture(&self, key: &str);
    /// Ask the device to wear no picture.
    fn clear_phone_picture(&self, key: &str) -> Result<(), Sentence>;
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
    /// How it stands with the terminal in other applications; `None` where they cannot show it.
    fn lending(&self) -> Option<Lending> {
        None
    }
    /// Let other applications ask for the terminal, or end what they have of it.
    fn set_lending(&self, _on: bool) -> Result<(), Sentence> {
        Err(t!("Other applications cannot show the terminal here."))
    }
    /// Show the window that says which applications may ask, and pairs with another.
    fn show_lending(&self) -> Result<(), Sentence> {
        Err(t!("Other applications cannot show the terminal here."))
    }
    /// Run a line on the device `key`, or refuse when it is not open: a shell command, or `adb …` for a phone.
    fn run(&self, key: &str, line: &str) -> Result<(), Sentence>;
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
    fn set_logcat(&self, key: Option<String>) -> Result<(), Sentence>;
    /// The followed phone's log, newest first; each line's tone is its priority (error, warning, information, other).
    fn log(&self) -> Vec<ConsoleItem>;
    fn clear_log(&self);
    /// The devices found on this network that are not kept here yet. Listening starts the first time this is asked.
    fn nearby(&self) -> Vec<NearbyItem> {
        Vec::new()
    }
    /// Keep the device `key` found on this network, as adding its connect code would.
    fn add_nearby(&self, _key: &str) -> Result<(), Sentence> {
        Err(t!("Nothing is found on the network here."))
    }
    /// Whether this computer's host is on: devices beside it can pair, and paired ones run commands here.
    fn host_on(&self) -> bool {
        false
    }
    /// Switch the host on or off; the error is shown as it is.
    fn set_host(&self, _on: bool) -> Result<(), Sentence> {
        Err(t!("This computer cannot host."))
    }
    /// Where the running host can be dialled on this network, as `ip:port`.
    fn endpoints(&self) -> Vec<String> {
        Vec::new()
    }
    /// What another device adds this computer by, while its host is on.
    fn connect_code(&self) -> Option<String> {
        None
    }
    /// The devices paired with this computer: they run commands here.
    fn guests(&self) -> Vec<DeviceRow> {
        Vec::new()
    }
    fn unpair_guest(&self, _device: &DeviceId) -> Result<(), Sentence> {
        Err(t!("This computer cannot host."))
    }
    fn revoke_service(&self, _device: &DeviceId, _service: &str) -> Result<(), Sentence> {
        Err(t!("This computer cannot host."))
    }
    /// Devices beside this computer that ask to pair with it.
    fn guest_requests(&self) -> Vec<DeviceRequest> {
        Vec::new()
    }
    /// The person tapped `sequence` for the pairing `device` asked for (none: they cancelled).
    fn answer_guest(&self, _device: &DeviceId, _sequence: Option<Vec<u8>>) -> Result<(), Sentence> {
        Err(t!("This computer cannot host."))
    }
    /// The person's choices about the network (see [`Backend::network`]); `None` where there are none.
    fn network(&self) -> Option<NetworkChoices> {
        None
    }
    /// See [`Backend::set_network`].
    fn set_network(&self, _choices: &NetworkChoices) -> Result<bool, Sentence> {
        Err(t!("This computer cannot host."))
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
pub(super) struct Bridge(
    Arc<dyn DesktopBackend>,
    /// Whether the system is dark, as its windows are told.
    std::sync::Mutex<Option<bool>>,
);

#[cfg(not(target_os = "android"))]
impl Bridge {
    pub(super) fn new(backend: Arc<dyn DesktopBackend>) -> Self {
        Self(backend, Default::default())
    }
    fn dark(&self) -> std::sync::MutexGuard<'_, Option<bool>> {
        self.1.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(not(target_os = "android"))]
impl Backend for Bridge {
    fn extensions(&self) -> Option<&dyn crate::extensions::Extensions> {
        self.0.extensions()
    }
    fn fonts(&self) -> Option<&dyn crate::FontPicker> {
        self.0.fonts()
    }
    fn identity(&self) -> String {
        self.0.identity()
    }
    fn words(&self) -> Words {
        self.0.words()
    }
    fn languages(&self) -> Option<LanguageChoices> {
        self.0.languages()
    }
    fn language(&self, step: LanguageStep) -> Result<(), Sentence> {
        self.0.language(step)
    }
    fn failures(&self) -> Option<Failures> {
        self.0.failures()
    }
    fn updates(&self) -> Option<Updates> {
        self.0.updates()
    }
    fn update(&self, step: UpdateStep) -> Result<(), Sentence> {
        self.0.update(step)
    }
    fn failure(&self, step: FailureStep) -> Result<(), Sentence> {
        self.0.failure(step)
    }
    fn failure_text(&self, name: &str) -> Result<String, Sentence> {
        self.0.failure_text(name)
    }
    fn watchdog(&self) -> Option<Arc<incidents::Watchdog>> {
        self.0.watchdog()
    }
    fn host_on(&self) -> bool {
        self.0.host_on()
    }
    fn set_host(&self, on: bool) -> Result<(), Sentence> {
        self.0.set_host(on)
    }
    fn connect_code(&self) -> Option<String> {
        self.0.connect_code()
    }
    fn endpoints(&self) -> Vec<String> {
        self.0.endpoints()
    }
    fn devices(&self) -> Vec<DeviceRow> {
        self.0.guests()
    }
    fn revoke_device(&self, device: &DeviceId) -> Result<(), Sentence> {
        self.0.unpair_guest(device)
    }
    fn revoke_service(&self, device: &DeviceId, service: &str) -> Result<(), Sentence> {
        self.0.revoke_service(device, service)
    }
    fn device_requests(&self) -> Vec<DeviceRequest> {
        self.0.guest_requests()
    }
    fn answer_pairing(&self, device: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), Sentence> {
        self.0.answer_guest(device, sequence)
    }
    fn network(&self) -> Option<NetworkChoices> {
        self.0.network()
    }
    fn set_network(&self, choices: &NetworkChoices) -> Result<bool, Sentence> {
        self.0.set_network(choices)
    }
    fn is_computer(&self) -> bool {
        true
    }
    fn apps(&self) -> Vec<AppRow> {
        Vec::new()
    }
    fn revoke_app(&self, _app: &AppId) -> Result<(), Sentence> {
        Err(t!("Not on a computer."))
    }
    fn app_requests(&self) -> Vec<AppRequest> {
        Vec::new()
    }
    fn allow_app(&self, _app: &AppId, _how: Allow) -> Result<(), Sentence> {
        Err(t!("Not on a computer."))
    }
    fn dismiss_app(&self, _app: &AppId) {}
    fn activity(&self) -> Vec<ActivityRow> {
        Vec::new()
    }
    fn copy(&self, text: &str) -> Result<(), Sentence> {
        // The engine's clipboard: the one its text fields use, and memory in a headless test.
        xen::clipboard::write(text)
            .then_some(())
            .ok_or(t!("The clipboard did not take the text"))
    }
    fn reduced_motion(&self) -> bool {
        self.0.reduced_motion()
    }
    fn appearance(&self) -> Appearance {
        self.0.appearance()
    }
    fn set_appearance(&self, appearance: Appearance) -> Result<(), Sentence> {
        self.0.set_appearance(appearance)
    }
    fn accent(&self) -> Accent {
        self.0.accent()
    }
    fn set_accent(&self, accent: Accent) -> Result<(), Sentence> {
        self.0.set_accent(accent)
    }
    fn service(&self) -> Option<ServiceInfo> {
        None
    }
    fn stop_service(&self) -> Result<(), Sentence> {
        Err(t!("Not on a computer."))
    }
    fn start_service(&self, _method: StartMethod) -> Result<(), Sentence> {
        Err(t!("Not on a computer."))
    }
    fn start_progress(&self) -> Option<Sentence> {
        None
    }
    fn adb_paired(&self) -> bool {
        false
    }
    fn root_available(&self) -> bool {
        false
    }
    fn begin_pairing(&self) -> Result<(), Sentence> {
        Err(t!("Not on a computer."))
    }
    fn service_command(&self) -> String {
        String::new()
    }
    fn flag(&self, flag: Flag) -> bool {
        flag.default()
    }
    fn set_flag(&self, _flag: Flag, _on: bool) -> Result<(), Sentence> {
        Err(t!("Not on a computer."))
    }
    fn preference(&self, name: &str) -> Option<String> {
        self.0.preference(name)
    }
    fn set_preference(&self, name: &str, value: &str) -> Result<(), Sentence> {
        self.0.set_preference(name, value)
    }
    fn open_url(&self, url: &str) -> Result<(), Sentence> {
        self.0.open_url(url)
    }
    fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.0.changes()
    }
    fn system_dark(&self) -> Option<bool> {
        *self.dark()
    }
    fn system_is_dark(&self, dark: Option<bool>) -> bool {
        std::mem::replace(&mut *self.dark(), dark) != dark
    }
    fn profile_name(&self) -> Option<String> {
        Some(self.0.profile_name())
    }
    fn profile_face(&self) -> Option<Face> {
        self.0.profile_face()
    }
    fn set_profile_name(&self, name: &str) -> Result<(), Sentence> {
        self.0.set_profile_name(name)
    }
    fn choose_profile_picture(&self) -> Result<(), Sentence> {
        self.0.choose_profile_picture();
        Ok(())
    }
    fn clear_profile_picture(&self) -> Result<(), Sentence> {
        self.0.clear_profile_picture()
    }
    fn reset_identity(&self) -> Result<(), Sentence> {
        self.0.reset_identity()
    }
}
