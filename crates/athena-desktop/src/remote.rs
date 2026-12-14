//! The window's side of the background service: a [`Remote`] answers the interface by asking the service ([`crate::ipc`]),
//! and keeps to itself only what is the window's: the desktop's dark or light preference, the browser, and the file
//! dialog that chooses a picture (whose path it then sends).
//!
//! When the service is not running the window starts it ([`attach`]): `athena-daemon`, next to this program, in a process
//! group of its own, so that it stays when the window goes. A service of another build than the one next to the window is
//! asked to end first and started again, so that the two always speak the same calls. Should the service end while the
//! window is open, the window shows nothing until it is back, and starts it again.
use crate::ipc::{self, Answer, Call};
use athena_ui::{
    Accent, Appearance, DeviceId, DeviceRequest, DeviceRow, Face, NetworkChoices,
    desktop::{ConsoleItem, DesktopBackend, NearbyItem, PhoneItem, RunItem},
};
use serde::de::DeserializeOwned;
use std::{path::PathBuf, sync::Arc};
use tokio::{runtime::Handle, sync::watch};

/// How calls reach the service.
pub trait Transport: Send + Sync + 'static {
    fn call(&self, call: Call) -> Answer;
}

pub struct Remote {
    transport: Arc<dyn Transport>,
    changes: watch::Sender<u64>,
    theme: watch::Receiver<Option<bool>>,
    runtime: Handle,
}

impl Remote {
    /// A window over `transport`, following the desktop's `theme`; `runtime` runs the file dialog and the following.
    pub fn new(
        transport: Arc<dyn Transport>,
        theme: watch::Receiver<Option<bool>>,
        runtime: Handle,
    ) -> Remote {
        let (changes, _) = watch::channel(0u64);
        let mut follow = theme.clone();
        let wake = changes.clone();
        runtime.spawn(async move {
            while follow.changed().await.is_ok() {
                wake.send_modify(|n| *n = n.wrapping_add(1));
            }
        });
        Remote {
            transport,
            changes,
            theme,
            runtime,
        }
    }

    /// Wake the window: something it shows changed in the service.
    pub fn changed(&self) -> watch::Sender<u64> {
        self.changes.clone()
    }

    fn get<T: DeserializeOwned + Default>(&self, call: Call) -> T {
        match self.transport.call(call) {
            Ok(value) => serde_json::from_value(value).unwrap_or_default(),
            Err(_) => T::default(),
        }
    }

    fn act(&self, call: Call) -> Result<(), String> {
        self.transport.call(call).map(|_| ())
    }

    fn send(&self, call: Call) {
        let _ = self.transport.call(call);
    }

    /// Ask the person for a picture, then send its path with `call`.
    fn pick_picture(&self, call: impl FnOnce(PathBuf) -> Call + Send + 'static) {
        let transport = self.transport.clone();
        self.runtime.spawn(async move {
            let chosen = rfd::AsyncFileDialog::new()
                .set_title("Choose a picture")
                .add_filter("Pictures", &["png", "jpg", "jpeg"])
                .pick_file()
                .await;
            if let Some(file) = chosen {
                // What went wrong is said in the console by the service.
                let _ = transport.call(call(file.path().to_owned()));
            }
        });
    }
}

impl athena_ui::FontPicker for Remote {
    fn pick(&self, reply: athena_ui::FontReply) -> Result<(), String> {
        self.runtime.spawn(async move {
            let file = rfd::AsyncFileDialog::new()
                .set_title("Choose a terminal font")
                .add_filter("TrueType or OpenType", &["ttf", "otf"])
                .pick_file()
                .await;
            let result = match file {
                None => Ok(None),
                Some(file) => tokio::task::spawn_blocking(move || {
                    athena_app::terminal_font::read(file.path())
                })
                .await
                .map_err(|_| "Cannot read the font file.".to_owned())
                .and_then(|r| r.map(Some)),
            };
            let _ = reply.send(result);
        });
        Ok(())
    }

    fn saved(&self) -> Option<Vec<u8>> {
        athena_app::terminal_font::saved(&athena_app::state_dir(None))
    }

    fn save(&self, bytes: &[u8]) -> Result<(), String> {
        athena_app::terminal_font::save(&athena_app::state_dir(None), bytes)
    }
}

impl DesktopBackend for Remote {
    fn startup(&self) -> Result<bool, String> {
        crate::startup::startup(None)
    }
    fn set_startup(&self, enabled: bool) -> Result<(), String> {
        if crate::startup::startup(Some(enabled))? != enabled {
            return Err("The system did not keep the login setting.".into());
        }
        Ok(())
    }
    fn fonts(&self) -> Option<&dyn athena_ui::FontPicker> {
        Some(self)
    }
    fn identity(&self) -> String {
        self.get(Call::Identity)
    }
    fn appearance(&self) -> Appearance {
        self.get(Call::Appearance)
    }
    fn set_appearance(&self, appearance: Appearance) -> Result<(), String> {
        self.act(Call::SetAppearance(appearance))
    }
    fn accent(&self) -> Accent {
        self.get(Call::Accent)
    }
    fn set_accent(&self, accent: Accent) -> Result<(), String> {
        self.act(Call::SetAccent(accent))
    }
    fn preference(&self, name: &str) -> Option<String> {
        self.get(Call::Preference(name.to_owned()))
    }
    fn set_preference(&self, name: &str, value: &str) -> Result<(), String> {
        self.act(Call::SetPreference(name.to_owned(), value.to_owned()))
    }
    fn open_url(&self, url: &str) -> Result<(), String> {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        std::process::Command::new(opener)
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("the browser could not be opened: {e}"))
    }
    fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }
    fn system_dark(&self) -> Option<bool> {
        *self.theme.borrow()
    }
    fn profile_name(&self) -> String {
        self.get(Call::ProfileName)
    }
    fn profile_face(&self) -> Option<Face> {
        self.get(Call::ProfileFace)
    }
    fn set_profile_name(&self, name: &str) -> Result<(), String> {
        self.act(Call::SetProfileName(name.to_owned()))
    }
    fn choose_profile_picture(&self) {
        self.pick_picture(Call::SetProfilePicture);
    }
    fn clear_profile_picture(&self) -> Result<(), String> {
        self.act(Call::ClearProfilePicture)
    }
    fn reset_identity(&self) -> Result<(), String> {
        self.act(Call::ResetIdentity)
    }
    fn phones(&self) -> Vec<PhoneItem> {
        self.get(Call::Phones)
    }
    fn add_phone(&self, code: &str) -> Result<(), String> {
        self.act(Call::AddPhone(code.to_owned()))
    }
    fn connect(&self, key: &str) {
        self.send(Call::Connect(key.to_owned()));
    }
    fn disconnect(&self, key: &str) {
        self.send(Call::Disconnect(key.to_owned()));
    }
    fn pair(&self, key: &str) {
        self.send(Call::Pair(key.to_owned()));
    }
    fn answer_pairing(&self, key: &str, sequence: Option<Vec<u8>>) {
        self.send(Call::AnswerPairing(key.to_owned(), sequence));
    }
    fn forget(&self, key: &str) -> Result<(), String> {
        self.act(Call::Forget(key.to_owned()))
    }
    fn rename(&self, key: &str, name: &str) -> Result<(), String> {
        self.act(Call::Rename(key.to_owned(), name.to_owned()))
    }
    fn choose_phone_picture(&self, key: &str) {
        let key = key.to_owned();
        self.pick_picture(move |path| Call::SetPhonePicture(key, path));
    }
    fn clear_phone_picture(&self, key: &str) -> Result<(), String> {
        self.act(Call::ClearPhonePicture(key.to_owned()))
    }
    fn set_target(&self, key: &str) {
        self.send(Call::SetTarget(key.to_owned()));
    }
    fn run(&self, line: &str) -> Result<(), String> {
        self.act(Call::Run(line.to_owned()))
    }
    fn stop_run(&self, id: u64) {
        self.send(Call::StopRun(id));
    }
    fn runs(&self) -> Vec<RunItem> {
        self.get(Call::Runs)
    }
    fn clear_runs(&self) {
        self.send(Call::ClearRuns);
    }
    fn console(&self) -> Vec<ConsoleItem> {
        self.get(Call::Console)
    }
    fn clear_console(&self) {
        self.send(Call::ClearConsole);
    }
    fn logcat(&self) -> bool {
        self.get(Call::Logcat)
    }
    fn set_logcat(&self, on: bool) -> Result<(), String> {
        self.act(Call::SetLogcat(on))
    }
    fn nearby(&self) -> Vec<NearbyItem> {
        self.get(Call::Nearby)
    }
    fn add_nearby(&self, key: &str) -> Result<(), String> {
        self.act(Call::AddNearby(key.to_owned()))
    }
    fn host_on(&self) -> bool {
        self.get(Call::HostOn)
    }
    fn set_host(&self, on: bool) -> Result<(), String> {
        self.act(Call::SetHost(on))
    }
    fn endpoints(&self) -> Vec<String> {
        self.get(Call::Endpoints)
    }
    fn guests(&self) -> Vec<DeviceRow> {
        self.get(Call::Guests)
    }
    fn unpair_guest(&self, device: &DeviceId) -> Result<(), String> {
        self.act(Call::UnpairGuest(device.clone()))
    }
    fn guest_requests(&self) -> Vec<DeviceRequest> {
        self.get(Call::GuestRequests)
    }
    fn answer_guest(&self, device: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), String> {
        self.act(Call::AnswerGuest(device.clone(), sequence))
    }
    fn network(&self) -> Option<NetworkChoices> {
        self.get(Call::Network)
    }
    fn set_network(&self, choices: &NetworkChoices) -> Result<bool, String> {
        self.transport
            .call(Call::SetNetwork(choices.clone()))
            .map(|restarted| restarted.as_bool().unwrap_or(false))
    }
}

pub use socket::{Socket, attach};

mod socket {
    use super::*;
    use crate::startup::program;
    #[cfg(unix)]
    use std::os::unix::{net::UnixStream, process::CommandExt};
    use std::{
        io,
        path::Path,
        process::{Command, Stdio},
        sync::Mutex,
        time::{Duration, Instant},
    };
    #[cfg(windows)]
    use uds_windows::UnixStream;

    /// How long a call may take before the service is taken as gone: switching the host on binds the network.
    const CALL_TIME: Duration = Duration::from_secs(30);
    /// How long a service that was started has to open its socket.
    const START_TIME: Duration = Duration::from_secs(10);
    /// A log larger than this is begun again when the window starts a service.
    const LOG_LIMIT: u64 = 1024 * 1024;

    /// The service over its socket, one call at a time.
    pub struct Socket {
        path: PathBuf,
        stream: Mutex<Option<UnixStream>>,
    }

    impl Socket {
        pub fn new(path: PathBuf) -> Socket {
            Socket {
                path,
                stream: Mutex::new(None),
            }
        }
    }

    fn open(path: &Path) -> io::Result<UnixStream> {
        let stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(CALL_TIME))?;
        stream.set_write_timeout(Some(CALL_TIME))?;
        Ok(stream)
    }

    impl Transport for Socket {
        fn call(&self, call: Call) -> Answer {
            let mut slot = self.stream.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_none() {
                *slot = open(&self.path).ok();
            }
            let Some(stream) = slot.as_mut() else {
                return Err(
                    "Athena's background service is not running; it is being started again."
                        .to_owned(),
                );
            };
            let answered =
                ipc::write_frame(stream, &call).and_then(|()| ipc::read_frame::<Answer>(stream));
            match answered {
                Ok(answer) => answer,
                Err(error) => {
                    // A half-read answer would put every later one out of step: the connection is made again.
                    *slot = None;
                    Err(format!(
                        "Athena's background service did not answer: {error}"
                    ))
                }
            }
        }
    }

    /// Start the service in `home`, in a process group of its own so that it stays when the window goes, writing to its log.
    fn start(home: &Path) -> Result<(), String> {
        let program = program()?;
        let log_path = ipc::log(home);
        let long = std::fs::metadata(&log_path).is_ok_and(|meta| meta.len() > LOG_LIMIT);
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(!long)
            .write(true)
            .truncate(long)
            .open(&log_path)
            .map_err(|e| format!("the background service's log cannot be opened: {e}"))?;
        let error = log
            .try_clone()
            .map_err(|e| format!("the background service's log cannot be opened: {e}"))?;
        let mut command = Command::new(&program);
        command
            .arg("--window")
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(error);
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command
            .spawn()
            .map_err(|e| format!("{} could not be started: {e}", program.display()))?;
        // Reaped when it ends, so that a service that ends while the window is open leaves nothing behind.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }

    /// Wait until the service in `home` answers, at most [`START_TIME`].
    fn wait_until_up(home: &Path) -> Result<(), String> {
        let socket = ipc::socket(home);
        let until = Instant::now() + START_TIME;
        while Instant::now() < until {
            if UnixStream::connect(&socket).is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let said = std::fs::read_to_string(ipc::log(home)).unwrap_or_default();
        let last = said
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("");
        Err(format!(
            "Athena's background service did not start in time{}",
            if last.is_empty() {
                String::new()
            } else {
                format!(": {last}")
            }
        ))
    }

    /// Wait until the service in `home` no longer answers, at most [`START_TIME`].
    fn wait_until_down(home: &Path) {
        let socket = ipc::socket(home);
        let until = Instant::now() + START_TIME;
        while Instant::now() < until && UnixStream::connect(&socket).is_ok() {
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The build of the running service, when it answers.
    fn running_stamp(home: &Path) -> Option<Option<u128>> {
        let mut stream = open(&ipc::socket(home)).ok()?;
        ipc::write_frame(&mut stream, &Call::Hello).ok()?;
        let answer: Answer = ipc::read_frame(&mut stream).ok()?;
        Some(
            answer
                .ok()
                .and_then(|value| serde_json::from_value(value).ok()),
        )
    }

    /// Have the service of the build next to this window run in `home`: started when it is not running, and started again
    /// when another build is.
    pub fn ensure(home: &Path) -> Result<(), String> {
        ipc::prepare_home(home)?;
        let wanted = program().ok().and_then(|program| ipc::stamp(&program));
        match running_stamp(home) {
            Some(running) if wanted.is_none() || running == wanted => return Ok(()),
            Some(_) => {
                // Another build: it is asked to end (its host says goodbye), and this one takes its place.
                if let Ok(mut stream) = open(&ipc::socket(home)) {
                    let _ = ipc::write_frame(&mut stream, &Call::Quit);
                    let _ = ipc::read_frame::<Answer>(&mut stream);
                }
                wait_until_down(home);
            }
            None => {}
        }
        start(home)?;
        wait_until_up(home)
    }

    /// The window's way to the service in `home`, started when it is not running; `runtime` runs the window's own work.
    /// The window is told every change the service makes, and the service is started again should it end.
    pub fn attach(
        home: &Path,
        theme: watch::Receiver<Option<bool>>,
        runtime: Handle,
    ) -> Result<Remote, String> {
        ensure(home)?;
        let remote = Remote::new(Arc::new(Socket::new(ipc::socket(home))), theme, runtime);
        let wake = remote.changed();
        let home = home.to_owned();
        std::thread::Builder::new()
            .name("athena-watch".to_owned())
            .spawn(move || watch_service(&home, &wake))
            .map_err(|e| format!("the window cannot follow the service: {e}"))?;
        Ok(remote)
    }

    /// Follow the service's changes for as long as the window lives, starting the service again whenever it is gone.
    fn watch_service(home: &Path, wake: &watch::Sender<u64>) {
        let bump = || wake.send_modify(|n| *n = n.wrapping_add(1));
        loop {
            if let Ok(mut stream) = UnixStream::connect(ipc::socket(home))
                && stream.set_read_timeout(Some(ipc::WATCH_BEAT * 3)).is_ok()
                && ipc::write_frame(&mut stream, &Call::Watch).is_ok()
            {
                while ipc::read_frame::<u64>(&mut stream).is_ok() {
                    bump();
                }
            }
            if wake.is_closed() {
                return;
            }
            // Gone: what the window shows now says so, and the service is started again.
            bump();
            std::thread::sleep(Duration::from_secs(1));
            if let Err(error) = ensure(home) {
                eprintln!("athena-desktop: {error}");
            }
        }
    }
}
