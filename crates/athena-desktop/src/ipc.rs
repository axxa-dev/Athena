//! What the window and the background service say to each other over the service's socket: one [`Call`] in a frame, one
//! [`Answer`] back, in the order they were sent. A frame is a big-endian `u32` length and that much JSON.
//!
//! The socket's own calls are answered by the service's loop, not by [`answer`]: [`Call::Hello`] (which
//! build of the service is running), [`Call::Quit`] (end the service, for a window of a newer build) and [`Call::Watch`]
//! (from then on, the connection only carries the number of the latest change, at every change and at least every
//! [`WATCH_BEAT`], so that a connection whose window went away is noticed). [`Call::Shell`] gives the CLI
//! a new stream on an existing computer connection, without changing the window's selected device.
//!
//! The socket is in this person's state folder, readable by them alone, and the service answers only a program of the same
//! user (see `daemon.rs`).
use crate::Window;
use athena_ui::{Accent, Appearance, DeviceId, NetworkChoices, desktop::DesktopBackend};
use athena_ui::{
    DeviceRequest, DeviceRow, Face,
    desktop::{ConsoleItem, Feed, NearbyItem, PhoneItem, RunItem},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io,
    path::{Path, PathBuf},
};

mod wire;
pub use wire::{MAX_FRAME, WATCH_BEAT, frame, read_frame, write_frame};

pub use athena_app::shell_link::socket;

/// Prepare the same per-user state folder on both sides of the desktop connection.
pub fn prepare_home(home: &Path) -> Result<(), String> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    #[cfg(windows)]
    {
        // AF_UNIX uses the pathname's access controls on Windows. Do not bind a
        // desktop control socket in an arbitrary shared working directory.
        let profile = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or("No user profile.")?;
        if !profile.is_absolute() || home != profile.join("athena") {
            return Err("The Windows desktop requires its private application data folder.".into());
        }
    }
    builder
        .recursive(true)
        .create(home)
        .map_err(|e| format!("Cannot open the application folder: {e}"))
}

pub fn lease_file(home: &Path) -> io::Result<std::fs::File> {
    std::fs::File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(home.join("windows.lock"))
}

pub fn window_lease(home: &Path) -> Result<std::fs::File, String> {
    prepare_home(home)?;
    let file = lease_file(home).map_err(|e| e.to_string())?;
    file.lock_shared().map_err(|e| e.to_string())?;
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
    Watch,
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
    GuestRequests,
    AnswerGuest(DeviceId, Option<Vec<u8>>),
    Network,
    SetNetwork(NetworkChoices),
    #[serde(untagged)]
    Shell(athena_app::shell_link::Request),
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
    pub guests: Vec<DeviceRow>,
    pub guest_requests: Vec<DeviceRequest>,
    pub network: Option<NetworkChoices>,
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
            ..Default::default()
        };
        if matches!(feed, Feed::Devices | Feed::Terminal | Feed::All) {
            data.phones = window.phones();
        }
        if matches!(feed, Feed::Devices | Feed::All) {
            data.nearby = window.nearby();
        }
        if matches!(feed, Feed::Computer | Feed::All) {
            data.guests = window.guests();
            data.network = window.network();
            data.identity = window.identity();
            data.endpoints = window.endpoints();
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
pub type Answer = Result<Value, String>;

fn value(value: impl Serialize) -> Answer {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

fn done(result: Result<(), String>) -> Answer {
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
        Call::Hello | Call::Quit | Call::Watch | Call::Shell(_) => {
            Err("that is the socket's own call".to_owned())
        }
        Call::Snapshot(feed) => value(Snapshot::capture(window, feed)),
        Call::Diagnostics => value(crate::diagnostics::report()),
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
        Call::GuestRequests => value(window.guest_requests()),
        Call::AnswerGuest(device, sequence) => done(window.answer_guest(&device, sequence)),
        Call::Network => value(window.network()),
        Call::SetNetwork(choices) => window.set_network(&choices).and_then(value),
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
        let answer: Answer = Err("That pairing has ended".to_owned());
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
