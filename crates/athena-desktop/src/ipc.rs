//! What the window and the background service say to each other over the service's socket: one [`Call`] in a frame, one
//! [`Answer`] back, in the order they were sent. A frame is a big-endian `u32` length and that much JSON.
//!
//! The socket's own calls are answered by the service's loop, not by [`answer`]: [`Call::Hello`] (which
//! build of the service is running), [`Call::Quit`] (end the service, for a window of a newer build), [`Call::Front`]
//! (whether the window on this connection has the keyboard) and [`Call::Watch`]
//! (from then on, the connection only carries a [`Beat`] at every change). [`Call::Shell`] gives the CLI
//! a new stream on an existing computer connection, without changing the window's selected device. [`Call::Program`] takes as
//! long as the program does.
//!
//! The socket is in this person's state folder, readable by them alone, and the service answers only a program of the same
//! user (see `daemon.rs`).
use crate::{Window, diagnostics};
use athena_api::{Sentence, sentence};
use athena_app::languages::Shown;
use athena_net::store;
use athena_ui::{
    Accent, Appearance, DeviceId, LanguageChoices, LanguageStep, NetworkChoices, UpdateStep,
    Updates, desktop::DesktopBackend,
};
use athena_ui::{
    DeviceRequest, DeviceRow, Face,
    desktop::{Called, ConsoleItem, Feed, Lending, NearbyItem, PhoneItem, RunItem},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io,
    path::{Path, PathBuf},
};

mod wire;
pub use wire::{MAX_FRAME, frame, read_frame, write_frame};

pub use athena_app::shell_link::socket;

/// Prepare the same per-user state folder on both sides of the desktop connection.
pub fn prepare_home(home: &Path) -> Result<(), Sentence> {
    #[cfg(windows)]
    {
        // AF_UNIX uses the pathname's access controls on Windows. Do not bind a
        // desktop control socket in an arbitrary shared working directory.
        let profile = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or(sentence!("No user profile."))?;
        if !profile.is_absolute() || home != profile.join("athena") {
            return Err(sentence!(
                "The Windows desktop requires its private application data folder."
            ));
        }
    }
    let made = || {
        store::folder(home)?;
        // One made by an older Athena could be looked into by everybody on this computer.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut rights = std::fs::metadata(home)?.permissions();
            if rights.mode() & 0o077 != 0 {
                rights.set_mode(0o700);
                std::fs::set_permissions(home, rights)?;
            }
        }
        Ok(())
    };
    made().map_err(|e: io::Error| {
        sentence!("Cannot open the application folder: {reason}", reason = e)
    })
}

pub fn lease_file(home: &Path) -> io::Result<std::fs::File> {
    store::held(&home.join("windows.lock"))
}

pub fn window_lease(home: &Path) -> Result<std::fs::File, Sentence> {
    prepare_home(home)?;
    let file = lease_file(home).map_err(Sentence::quoted)?;
    file.lock_shared().map_err(Sentence::quoted)?;
    Ok(file)
}

/// The file the one running service holds locked, in the state folder.
pub fn lock(home: &Path) -> PathBuf {
    home.join("daemon.lock")
}

/// Where a service the window started writes what it says, in `home`.
pub fn log(home: &Path) -> PathBuf {
    home.join("daemon.log")
}

/// When the program at `path` was last written, in nanoseconds: what tells one build of the service from another.
pub fn stamp(path: &Path) -> Option<u128> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(
        modified
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos(),
    )
}

/// One thing the window asks of the service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Call {
    Hello,
    Quit,
    /// Read again what is kept: another program of this person changed it (`athena_app::look`).
    Look,
    Watch,
    Front(bool),
    Snapshot(Feed),
    Diagnostics,
    Identity,
    Appearance,
    SetAppearance(Appearance),
    Accent,
    SetAccent(Accent),
    Preference(String),
    SetPreference(String, String),
    ProfileName,
    ProfileFace,
    SetProfileName(String),
    SetProfilePicture(PathBuf),
    ClearProfilePicture,
    ResetIdentity,
    Phones,
    /// The same for another program (`athena_app::devices`).
    Devices,
    AddPhone(String),
    Connect(String),
    Disconnect(String),
    Pair(String),
    AnswerPairing(String, Option<Vec<u8>>),
    Forget(String),
    Rename(String, String),
    SetPhonePicture(String, PathBuf),
    ClearPhonePicture(String),
    SetTarget(String),
    Run(String, String),
    StopRun(u64),
    Runs,
    ClearRuns,
    Console,
    ClearConsole,
    Logcat,
    SetLogcat(Option<String>),
    Log,
    ClearLog,
    Nearby,
    AddNearby(String),
    HostOn,
    SetHost(bool),
    Endpoints,
    Guests,
    UnpairGuest(DeviceId),
    RevokeService(DeviceId, String),
    GuestRequests,
    AnswerGuest(DeviceId, Option<Vec<u8>>),
    Network,
    SetNetwork(NetworkChoices),
    SetLending(bool),
    ShowLending,
    SetCapture(bool),
    Language(LanguageStep),
    AddLanguage(PathBuf),
    Update(UpdateStep),
    /// Run a program on the device with this key, for an extension. Asked on a connection of its own, and ended with it. The
    /// answer is a [`Ran`].
    Program(String, Vec<String>),
    #[serde(untagged)]
    Shell(athena_app::shell_link::Request),
    /// A named service of another device, for a program that runs here; the connection is that stream from then on.
    #[serde(untagged)]
    Service(athena_app::service_link::Request),
}

/// What a window is told over the connection of its [`Call::Watch`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Beat {
    /// The number of the latest change.
    pub change: u64,
    pub called: Option<Called>,
}

/// What [`Call::Program`] is answered with: an [`athena_app::program::Ran`], its output in base64.
#[derive(Serialize, Deserialize)]
pub struct Ran {
    code: Option<i32>,
    output: String,
    error: String,
    cut: bool,
}

impl From<athena_app::program::Ran> for Ran {
    fn from(ran: athena_app::program::Ran) -> Self {
        Self {
            code: ran.code,
            output: BASE64_STANDARD.encode(ran.output),
            error: ran.error,
            cut: ran.cut,
        }
    }
}

impl TryFrom<Ran> for athena_app::program::Ran {
    type Error = Sentence;

    fn try_from(ran: Ran) -> Result<Self, Sentence> {
        Ok(Self {
            code: ran.code,
            output: BASE64_STANDARD
                .decode(ran.output)
                .map_err(Sentence::quoted)?,
            error: ran.error,
            cut: ran.cut,
        })
    }
}

/// Decoded presentation data. Render calls never cross the process boundary.
/// Only the active feed needs its potentially large history copied from IPC.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    pub identity: String,
    pub appearance: Appearance,
    pub accent: Accent,
    pub profile_name: String,
    pub profile_face: Option<Face>,
    pub phones: Vec<PhoneItem>,
    pub runs: Vec<RunItem>,
    pub console: Vec<ConsoleItem>,
    pub logcat: Option<String>,
    pub log: Vec<ConsoleItem>,
    pub nearby: Vec<NearbyItem>,
    pub host_on: bool,
    pub endpoints: Vec<String>,
    pub connect_code: Option<String>,
    pub guests: Vec<DeviceRow>,
    pub guest_requests: Vec<DeviceRequest>,
    pub network: Option<NetworkChoices>,
    pub lending: Option<Lending>,
    pub languages: Option<LanguageChoices>,
    /// The file everything is written from: the window reads it itself.
    pub shown: Shown,
    /// Whether Athena's programs are watched for crashes, and how that stands for the service.
    pub capture: Option<(bool, incidents::Status)>,
    pub updates: Option<Updates>,
}
impl Snapshot {
    fn capture(window: &Window, feed: Feed) -> Self {
        let mut data = Snapshot {
            appearance: window.appearance(),
            accent: window.accent(),
            profile_name: window.profile_name(),
            profile_face: window.profile_face(),
            host_on: window.host_on(),
            guest_requests: window.guest_requests(),
            shown: window.languages.shown(),
            capture: Some((window.captures(), diagnostics::captured())),
            updates: window.updates(),
            ..Default::default()
        };
        if matches!(feed, Feed::Devices | Feed::Terminal | Feed::All) {
            data.phones = window.phones();
        }
        if matches!(feed, Feed::Devices | Feed::All) {
            data.nearby = window.nearby();
        }
        if matches!(feed, Feed::Devices | Feed::Computer | Feed::All) {
            data.guests = window.guests();
        }
        if matches!(feed, Feed::Computer | Feed::All) {
            data.network = window.network();
            data.lending = window.lending();
            data.languages = window.languages();
            data.identity = window.identity();
            data.endpoints = window.endpoints();
            data.connect_code = window.connect_code();
        }
        if matches!(feed, Feed::Terminal | Feed::All) {
            let target = data
                .phones
                .iter()
                .find(|phone| phone.target)
                .map(|phone| phone.key.as_str());
            data.runs = window.runs_for(target);
        }
        if matches!(feed, Feed::Console | Feed::All) {
            data.phones = window.phones();
            data.console = window.console();
            data.logcat = window.logcat();
            data.log = window.log();
        }
        data
    }
}

/// What a call is answered with: its value, or the words of what went wrong, as the window shows them.
pub type Answer = Result<Value, Sentence>;

fn value(value: impl Serialize) -> Answer {
    serde_json::to_value(value).map_err(Sentence::quoted)
}

fn done(result: Result<(), Sentence>) -> Answer {
    result.map(|()| Value::Null)
}

/// A call that answers nothing, done.
fn did(call: impl FnOnce()) -> Answer {
    call();
    Ok(Value::Null)
}

/// Answer `call` from `window`, in the service. The socket's own calls are not answered here.
pub fn answer(window: &Window, call: Call) -> Answer {
    match call {
        Call::Hello
        | Call::Quit
        | Call::Watch
        | Call::Front(_)
        | Call::Program(..)
        | Call::Shell(_)
        | Call::Service(_) => Err(sentence!("that is the socket's own call")),
        Call::Look => done(window.look()),
        Call::Snapshot(feed) => value(Snapshot::capture(window, feed)),
        Call::Diagnostics => value(diagnostics::report()),
        Call::Identity => value(window.identity()),
        Call::Appearance => value(window.appearance()),
        Call::SetAppearance(appearance) => done(window.set_appearance(appearance)),
        Call::Accent => value(window.accent()),
        Call::SetAccent(accent) => done(window.set_accent(accent)),
        Call::Preference(name) => value(window.preference(&name)),
        Call::SetPreference(name, text) => done(window.set_preference(&name, &text)),
        Call::ProfileName => value(window.profile_name()),
        Call::ProfileFace => value(window.profile_face()),
        Call::SetProfileName(name) => done(window.set_profile_name(&name)),
        Call::SetProfilePicture(path) => done(window.set_profile_picture(&path)),
        Call::ClearProfilePicture => done(window.clear_profile_picture()),
        Call::ResetIdentity => done(window.reset_identity()),
        Call::Phones => value(window.phones()),
        Call::Devices => value(athena_app::devices::Devices::of(window.desk())),
        Call::AddPhone(code) => done(window.add_phone(&code)),
        Call::Connect(key) => did(|| window.connect(&key)),
        Call::Disconnect(key) => did(|| window.disconnect(&key)),
        Call::Pair(key) => did(|| window.pair(&key)),
        Call::AnswerPairing(key, sequence) => did(|| window.answer_pairing(&key, sequence)),
        Call::Forget(key) => done(window.forget(&key)),
        Call::Rename(key, name) => done(window.rename(&key, &name)),
        Call::SetPhonePicture(key, path) => done(window.set_phone_picture(&key, &path)),
        Call::ClearPhonePicture(key) => done(window.clear_phone_picture(&key)),
        Call::SetTarget(key) => did(|| window.set_target(&key)),
        Call::Run(key, line) => done(window.run(&key, &line)),
        Call::StopRun(id) => did(|| window.stop_run(id)),
        Call::Runs => value(window.runs()),
        Call::ClearRuns => did(|| window.clear_runs()),
        Call::Console => value(window.console()),
        Call::ClearConsole => did(|| window.clear_console()),
        Call::Logcat => value(window.logcat()),
        Call::SetLogcat(key) => done(window.set_logcat(key)),
        Call::Log => value(window.log()),
        Call::ClearLog => did(|| window.clear_log()),
        Call::Nearby => value(window.nearby()),
        Call::AddNearby(key) => done(window.add_nearby(&key)),
        Call::HostOn => value(window.host_on()),
        Call::SetHost(on) => done(window.set_host(on)),
        Call::Endpoints => value(window.endpoints()),
        Call::Guests => value(window.guests()),
        Call::UnpairGuest(device) => done(window.unpair_guest(&device)),
        Call::RevokeService(device, service) => done(window.revoke_service(&device, &service)),
        Call::GuestRequests => value(window.guest_requests()),
        Call::AnswerGuest(device, sequence) => done(window.answer_guest(&device, sequence)),
        Call::Network => value(window.network()),
        Call::SetNetwork(choices) => window.set_network(&choices).and_then(value),
        Call::SetLending(on) => done(window.set_lending(on)),
        Call::ShowLending => done(window.show_lending()),
        Call::SetCapture(on) => done(window.set_capture(on)),
        Call::Language(step) => done(window.language(step)),
        Call::AddLanguage(path) => done(window.add_language(&path)),
        Call::Update(step) => done(window.update(step)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cli_stream_request_uses_the_same_socket_without_target_selection() {
        let request = athena_app::shell_link::Request {
            shell_stream: "ab".repeat(32),
        };
        let bytes = athena_api::frame::encode(&request).unwrap();
        assert_eq!(
            read_frame::<Call>(&mut bytes.as_slice()).unwrap(),
            Call::Shell(request)
        );
    }

    #[test]
    fn a_call_and_its_answer_cross_a_frame_whole() {
        let mut wire = Vec::new();
        let call = Call::AnswerGuest(DeviceId("ab".repeat(32)), Some(vec![3, 1, 4, 1, 5]));
        write_frame(&mut wire, &call).unwrap();
        let answer: Answer = Err(sentence!("That pairing has ended"));
        write_frame(&mut wire, &answer).unwrap();
        let mut reading = wire.as_slice();
        assert_eq!(read_frame::<Call>(&mut reading).unwrap(), call);
        assert_eq!(read_frame::<Answer>(&mut reading).unwrap(), answer);
        assert!(reading.is_empty());
    }

    #[test]
    fn the_window_and_the_service_name_a_reach_by_the_same_words() {
        let kept: Vec<&str> = athena_app::network::Mode::ALL
            .iter()
            .map(|mode| mode.id())
            .collect();
        assert_eq!(kept, athena_ui::NetworkChoices::REACHES);
    }

    #[test]
    fn a_frame_that_announces_more_than_allowed_is_refused_before_it_is_read() {
        let mut wire = ((MAX_FRAME + 1) as u32).to_be_bytes().to_vec();
        wire.extend_from_slice(b"{}");
        assert!(read_frame::<Call>(&mut wire.as_slice()).is_err());
    }

    #[test]
    fn a_picture_of_the_wrong_size_is_refused_when_it_is_read() {
        let face = athena_ui::Face::new(2, vec![7; 16]).unwrap();
        let text = serde_json::to_string(&face).unwrap();
        assert_eq!(
            serde_json::from_str::<athena_ui::Face>(&text).unwrap(),
            face
        );
        assert!(serde_json::from_str::<athena_ui::Face>("[2,[1,2,3]]").is_err());
    }
}
