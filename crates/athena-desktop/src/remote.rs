//! The window's side of the background service: a [`Remote`] answers the interface by asking the service ([`crate::ipc`]),
//! and keeps to itself only what is the window's: the desktop's dark or light preference, the browser, and the file
//! dialog that chooses a picture (whose path it then sends).
//!
//! When the service is not running the window starts it ([`attach`]): `athena-daemon`, next to this program, in a process
//! group of its own, so that it stays when the window goes. A service of another build than the one next to the window is
//! asked to end first and started again, so that the two always speak the same calls. Should the service end while the
//! window is open, the window shows nothing until it is back, and starts it again.
use crate::ipc::{self, Answer, Call};
use athena_api::{Sentence, Words, sentence};
use athena_app::languages::Shown;
#[cfg(unix)]
use athena_net::outside::{OnTerminal, closed_in};
use athena_ui::{
    Accent, Appearance, DeviceId, DeviceRequest, DeviceRow, Face, FailureStep, Failures,
    LanguageChoices, LanguageStep, NetworkChoices, UpdateStep, Updates,
    desktop::{Called, ConsoleItem, DesktopBackend, Lending, NearbyItem, PhoneItem, RunItem},
};
use serde::de::DeserializeOwned;
use std::{path::PathBuf, sync::Arc};
use tokio::{runtime::Handle, sync::watch};

/// How calls reach the service.
pub trait Transport: Send + Sync + 'static {
    fn call(&self, call: Call) -> Answer;
}

use crate::{
    diagnostics::{self, Event},
    extensions,
    ipc::Snapshot,
    system_theme::Wishes,
};
type Shelf = athena_view::extensions::Shelf<extensions::Computer>;
use athena_ui::desktop::Feed;

#[derive(Clone)]
pub struct Remote {
    transport: Arc<dyn Transport>,
    changes: watch::Sender<u64>,
    snapshot: Arc<std::sync::RwLock<Snapshot>>,
    /// What everything is written in, and the file that is from.
    words: Arc<std::sync::RwLock<(Shown, Words)>>,
    feed: Arc<std::sync::Mutex<Feed>>,
    /// Whether the window has the keyboard.
    front: watch::Sender<bool>,
    /// What the window is called for.
    called: Arc<std::sync::Mutex<Option<Called>>>,
    theme: watch::Receiver<Wishes>,
    runtime: Handle,
    /// The state folder of the service.
    home: Option<PathBuf>,
    /// The extensions in it. None for a window that has no such folder.
    extensions: Option<Arc<Shelf>>,
    /// For a window that does not follow the service: whether it is being asked what there is.
    #[cfg(target_os = "linux")]
    asking: Option<Arc<std::sync::atomic::AtomicBool>>,
}

impl Remote {
    /// A window over `transport`, following the desktop's `theme`; `runtime` runs the file dialog and the following.
    pub fn new(
        transport: Arc<dyn Transport>,
        theme: watch::Receiver<Wishes>,
        runtime: Handle,
    ) -> Remote {
        Self::with_feed(transport, theme, runtime, Feed::All, None)
    }
    fn with_feed(
        transport: Arc<dyn Transport>,
        theme: watch::Receiver<Wishes>,
        runtime: Handle,
        feed: Feed,
        home: Option<PathBuf>,
    ) -> Self {
        let (changes, _) = watch::channel(0u64);
        let mut follow = theme.clone();
        let wake = changes.clone();
        runtime.spawn(async move {
            while follow.changed().await.is_ok() {
                wake.send_modify(|n| *n = n.wrapping_add(1));
            }
        });
        let words: Arc<std::sync::RwLock<(Shown, Words)>> = Default::default();
        let snapshot: Arc<std::sync::RwLock<Snapshot>> = Default::default();
        let extensions = home.as_deref().map(|home| {
            let place = extensions::Computer {
                home: home.to_owned(),
                runtime: runtime.clone(),
                words: words.clone(),
                snapshot: snapshot.clone(),
                changes: changes.clone(),
            };
            Arc::new(Shelf::new(
                athena_app::extensions::Extensions::open(home),
                Arc::new(place),
            ))
        });
        let remote = Remote {
            home,
            extensions,
            #[cfg(target_os = "linux")]
            asking: None,
            transport,
            changes,
            snapshot,
            words,
            feed: Arc::new(std::sync::Mutex::new(feed)),
            front: Default::default(),
            called: Default::default(),
            theme,
            runtime,
        };
        if remote.home.is_some() {
            let wake = remote.changes.clone();
            diagnostics::follow(move || wake.send_modify(|n| *n = n.wrapping_add(1)));
        }
        remote.refresh(None);
        remote
    }

    /// A window of a program the service itself started: it neither starts one nor follows what one does. It asks for how
    /// things look when it is told to ([`Self::reload`]), and for what else there is when somebody wants to see it, beside
    /// its own work: several applications are served by it, and none of them waits for that.
    #[cfg(target_os = "linux")]
    pub(crate) fn of_service(
        home: &std::path::Path,
        theme: watch::Receiver<Wishes>,
        runtime: Handle,
    ) -> Remote {
        let socket = Arc::new(Socket::new(ipc::socket(home)));
        Remote {
            asking: Some(Default::default()),
            ..Self::with_feed(socket, theme, runtime, Feed::Profile, Some(home.to_owned()))
        }
    }

    /// Asks for this anew on a thread of its own, unless somebody just did. Returns whether that is how this window asks.
    #[cfg(target_os = "linux")]
    fn asks_beside(&self, feed: Feed) -> bool {
        use std::sync::atomic::Ordering;
        let Some(asking) = self.asking.clone() else {
            return false;
        };
        if !asking.swap(true, Ordering::AcqRel) {
            let remote = self.clone();
            self.runtime.spawn_blocking(move || {
                *remote.feed.lock().unwrap_or_else(|e| e.into_inner()) = feed;
                // Whoever asks from here on may want to know of something newer.
                asking.store(false, Ordering::Release);
                remote.refresh(None);
            });
        }
        true
    }

    /// Ask the service again for what the window shows.
    #[cfg(target_os = "linux")]
    pub(crate) fn reload(&self) {
        self.refresh(None);
    }

    /// Wake the window: something it shows changed in the service.
    pub fn changed(&self) -> watch::Sender<u64> {
        self.changes.clone()
    }

    fn snapshot(&self) -> std::sync::RwLockReadGuard<'_, Snapshot> {
        self.snapshot.read().unwrap_or_else(|e| e.into_inner())
    }

    // Serialize publishers, never readers. A slow service cannot hold the draw
    // lock while the next data set is being received and decoded.
    fn refresh(&self, feed: Option<Feed>) {
        let mut current = self.feed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(next) = feed {
            if *current == next {
                return;
            }
            *current = next;
        }
        let started = std::time::Instant::now();
        let data: Snapshot = self.get(Call::Snapshot(*current));
        diagnostics::refreshed(started);
        if self.home.is_some()
            && let Some((on, _)) = data.capture
        {
            diagnostics::capture(on);
        }
        let is_other = |words: &(Shown, Words)| words.0 != data.shown;
        if let Some(home) = &self.home
            && is_other(&self.words.read().unwrap_or_else(|e| e.into_inner()))
        {
            let next = (data.shown.clone(), data.shown.words(home));
            *self.words.write().unwrap_or_else(|e| e.into_inner()) = next;
        }
        *self.snapshot.write().unwrap_or_else(|e| e.into_inner()) = data;
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Tells the service whether the window has the keyboard, in the order that was so and beside the window's own work.
    async fn tell_front(self) {
        let mut front = self.front.subscribe();
        while front.changed().await.is_ok() {
            let call = Call::Front(*front.borrow_and_update());
            let transport = self.transport.clone();
            let _ = tokio::task::spawn_blocking(move || transport.call(call)).await;
        }
    }

    fn mutate(&self, call: Call) -> Answer {
        let settings_only = matches!(call, Call::SetPreference(..));
        diagnostics::request();
        let result = self.transport.call(call);
        if result.is_err() {
            diagnostics::record(Event::RequestFailed);
        }
        if !settings_only {
            self.refresh(None);
        }
        result
    }

    fn get<T: DeserializeOwned + Default>(&self, call: Call) -> T {
        diagnostics::request();
        if let Ok(value) = self.transport.call(call)
            && let Ok(value) = serde_json::from_value(value)
        {
            return value;
        }
        diagnostics::record(Event::RequestFailed);
        T::default()
    }

    fn act(&self, call: Call) -> Result<(), Sentence> {
        self.mutate(call).map(|_| ())
    }

    fn send(&self, call: Call) {
        let _ = self.mutate(call);
    }

    /// Ask the person for a picture, then send its path with `call`.
    fn pick_picture(&self, call: impl FnOnce(PathBuf) -> Call + Send + 'static) {
        let kind = (sentence!("Pictures"), ["png", "jpg", "jpeg"].as_slice());
        self.pick(sentence!("Choose a picture"), kind, call);
    }

    /// Ask the person for a file of this kind, by the endings of its name, then send its path with `call`.
    fn pick(
        &self,
        title: Sentence,
        (kind, endings): (Sentence, &'static [&'static str]),
        call: impl FnOnce(PathBuf) -> Call + Send + 'static,
    ) {
        let remote = self.clone();
        let words = self.words();
        self.runtime.spawn(async move {
            let chosen = rfd::AsyncFileDialog::new()
                .set_title(title.said_in(words))
                .add_filter(kind.said_in(words), endings)
                .pick_file()
                .await;
            if let Some(file) = chosen {
                // What went wrong is said by the service: of a picture in the console, of a language where it is chosen.
                let _ = remote.mutate(call(file.path().to_owned()));
            }
        });
    }
}

impl athena_ui::FontPicker for Remote {
    fn pick(&self, reply: athena_ui::FontReply) -> Result<(), Sentence> {
        let words = self.words();
        self.runtime.spawn(async move {
            let file = rfd::AsyncFileDialog::new()
                .set_title(sentence!("Choose a terminal font").said_in(words))
                .add_filter(
                    sentence!("TrueType or OpenType").said_in(words),
                    &["ttf", "otf"],
                )
                .pick_file()
                .await;
            let result = match file {
                None => Ok(None),
                Some(file) => tokio::task::spawn_blocking(move || {
                    athena_app::terminal_font::read(file.path())
                })
                .await
                .map_err(|_| sentence!("Cannot read the font file."))
                .and_then(|r| r.map(Some)),
            };
            let _ = reply.send(result);
        });
        Ok(())
    }

    fn saved(&self) -> Option<Vec<u8>> {
        athena_app::terminal_font::saved(&athena_app::state_dir(None))
    }

    fn save(&self, bytes: &[u8]) -> Result<(), Sentence> {
        athena_app::terminal_font::save(&athena_app::state_dir(None), bytes)
    }
}

impl DesktopBackend for Remote {
    fn extensions(&self) -> Option<&dyn athena_ui::extensions::Extensions> {
        Some(self.extensions.as_deref()?)
    }
    fn startup(&self) -> Result<bool, Sentence> {
        crate::startup::startup(None)
    }
    fn set_startup(&self, enabled: bool) -> Result<(), Sentence> {
        if crate::startup::startup(Some(enabled))? != enabled {
            return Err(sentence!("The system did not keep the login setting."));
        }
        Ok(())
    }
    fn fonts(&self) -> Option<&dyn athena_ui::FontPicker> {
        Some(self)
    }
    fn record_event(&self, event: Event) {
        diagnostics::record(event);
    }
    fn diagnostic_reports(
        &self,
    ) -> (
        athena_api::diagnostics::Report,
        Option<athena_api::diagnostics::Report>,
    ) {
        let service = self.get(Call::Diagnostics);
        (diagnostics::report(), service)
    }
    fn announces(&self) -> bool {
        cfg!(target_os = "linux")
    }
    fn in_front(&self, front: bool) {
        self.front.send_replace(front);
    }
    fn called(&self) -> Option<Called> {
        self.called.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
    fn observe(&self, feed: Feed) {
        #[cfg(target_os = "linux")]
        if self.asks_beside(feed) {
            return;
        }
        self.refresh(Some(feed));
    }
    fn identity(&self) -> String {
        self.snapshot().identity.clone()
    }
    fn appearance(&self) -> Appearance {
        self.snapshot().appearance
    }
    fn set_appearance(&self, appearance: Appearance) -> Result<(), Sentence> {
        self.act(Call::SetAppearance(appearance))
    }
    fn accent(&self) -> Accent {
        self.snapshot().accent
    }
    fn set_accent(&self, accent: Accent) -> Result<(), Sentence> {
        self.act(Call::SetAccent(accent))
    }
    fn words(&self) -> Words {
        self.words.read().unwrap_or_else(|e| e.into_inner()).1
    }
    fn languages(&self) -> Option<LanguageChoices> {
        self.snapshot().languages.clone()
    }
    fn language(&self, step: LanguageStep) -> Result<(), Sentence> {
        if step == LanguageStep::Pick {
            let title = sentence!("Choose a language file");
            let kind = (sentence!("Language files"), ["po"].as_slice());
            self.pick(title, kind, Call::AddLanguage);
            return Ok(());
        }
        self.act(Call::Language(step))
    }
    fn updates(&self) -> Option<Updates> {
        self.snapshot().updates.clone()
    }
    fn update(&self, step: UpdateStep) -> Result<(), Sentence> {
        if step != UpdateStep::Restart {
            return self.act(Call::Update(step));
        }
        // The new window finds the service of another build, and has its own take its place.
        let window = format!("athena-desktop{}", std::env::consts::EXE_SUFFIX);
        let started = std::env::current_exe().and_then(|own| {
            let mut command = std::process::Command::new(own.with_file_name(window));
            command.args(std::env::args_os().skip(1)).spawn()
        });
        started
            .map(|_| ())
            .map_err(|why| sentence!("Athena could not be started again: {reason}", reason = why))
    }
    fn failures(&self) -> Option<Failures> {
        let home = self.home.as_deref()?;
        Some(diagnostics::failures(home, self.snapshot().capture))
    }
    fn failure(&self, step: FailureStep) -> Result<(), Sentence> {
        match (step, &self.home) {
            (FailureStep::Capture(on), _) => self.act(Call::SetCapture(on)),
            (FailureStep::Forget, Some(home)) => diagnostics::forget(home),
            (FailureStep::Forget, None) => Err(sentence!("Nothing is kept here.")),
        }
    }
    fn failure_text(&self, name: &str) -> Result<String, Sentence> {
        let home = self.home.as_deref();
        diagnostics::text(home.ok_or(sentence!("Nothing is kept here."))?, name)
    }
    fn watchdog(&self) -> Option<Arc<incidents::Watchdog>> {
        diagnostics::watchdog(self.home.as_deref()?)
    }
    fn preference(&self, name: &str) -> Option<String> {
        self.get(Call::Preference(name.to_owned()))
    }
    fn set_preference(&self, name: &str, value: &str) -> Result<(), Sentence> {
        self.act(Call::SetPreference(name.to_owned(), value.to_owned()))
    }
    fn open_url(&self, url: &str) -> Result<(), Sentence> {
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
            .map_err(|e| sentence!("the browser could not be opened: {reason}", reason = e))
    }
    fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }
    fn reduced_motion(&self) -> bool {
        self.theme.borrow().still
    }
    fn profile_name(&self) -> String {
        self.snapshot().profile_name.clone()
    }
    fn profile_face(&self) -> Option<Face> {
        self.snapshot().profile_face.clone()
    }
    fn set_profile_name(&self, name: &str) -> Result<(), Sentence> {
        self.act(Call::SetProfileName(name.to_owned()))
    }
    fn choose_profile_picture(&self) {
        self.pick_picture(Call::SetProfilePicture);
    }
    fn clear_profile_picture(&self) -> Result<(), Sentence> {
        self.act(Call::ClearProfilePicture)
    }
    fn reset_identity(&self) -> Result<(), Sentence> {
        self.act(Call::ResetIdentity)
    }
    fn phones(&self) -> Vec<PhoneItem> {
        self.snapshot().phones.clone()
    }
    fn add_phone(&self, code: &str) -> Result<(), Sentence> {
        self.act(Call::AddPhone(code.to_owned()))
    }
    fn connect(&self, key: &str) {
        let call = Call::Connect(key.to_owned());
        #[cfg(target_os = "linux")]
        if self.asking.is_some() {
            let remote = self.clone();
            self.runtime.spawn_blocking(move || remote.send(call));
            return;
        }
        self.send(call);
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
    fn forget(&self, key: &str) -> Result<(), Sentence> {
        self.act(Call::Forget(key.to_owned()))
    }
    fn rename(&self, key: &str, name: &str) -> Result<(), Sentence> {
        self.act(Call::Rename(key.to_owned(), name.to_owned()))
    }
    fn choose_phone_picture(&self, key: &str) {
        let key = key.to_owned();
        self.pick_picture(move |path| Call::SetPhonePicture(key, path));
    }
    fn clear_phone_picture(&self, key: &str) -> Result<(), Sentence> {
        self.act(Call::ClearPhonePicture(key.to_owned()))
    }
    fn set_target(&self, key: &str) {
        self.send(Call::SetTarget(key.to_owned()));
    }
    #[cfg(unix)]
    fn has_own_terminal(&self) -> bool {
        true
    }
    /// The person's own shell, as when they sign in: a process of the window, as any terminal's is.
    #[cfg(unix)]
    fn own_terminal(&self, io: athena_ui::desktop::TerminalIo) -> bool {
        self.runtime.spawn(async move {
            let mut shell = OnTerminal::shell("", "xterm-256color");
            if let Some(folder) = io.folder {
                // Said here: a shell that cannot start in a folder does not say which.
                let there = tokio::fs::metadata(&folder).await;
                // From a Flatpak the person's folders are not seen.
                if !closed_in() && !there.is_ok_and(|found| found.is_dir()) {
                    let folder = folder.display().to_string();
                    let why = sentence!("There is no folder {folder} here.", folder = folder);
                    return (io.finish)(Err(why));
                }
                shell.folder = Some(folder);
            }
            let begun = |_process| {
                #[cfg(target_os = "linux")]
                (io.begun)(std::sync::Arc::new(crate::shell::Process(_process)));
            };
            let result = on_terminal(shell, io.size, io.keys, io.output, begun).await;
            (io.finish)(result.map_err(Sentence::quoted));
        });
        true
    }
    #[cfg(unix)]
    fn terminal(&self, key: &str, serial: &str, io: athena_ui::desktop::TerminalIo) -> bool {
        // Desktop ADB links always have a forwarded serial. An open computer
        // instead has an authenticated shell stream owned by the daemon.
        if !serial.is_empty() {
            let serial = serial.to_owned();
            self.runtime.spawn(async move {
                let adb = OnTerminal {
                    program: athena_app::adb::program(),
                    words: ["-s", &serial, "shell", "-tt"].map(Into::into).into(),
                    term: "xterm-256color".to_owned(),
                    folder: None,
                };
                let result = on_terminal(adb, io.size, io.keys, io.output, |_| {}).await;
                (io.finish)(result.map_err(Sentence::quoted));
            });
            return true;
        }
        let Some(home) = self.home.clone() else {
            return false;
        };
        let key = key.to_owned();
        self.runtime.spawn(async move {
            let result = async {
                let socket = athena_app::shell_link::attach(&home, &key)
                    .await?
                    .ok_or(sentence!("Session unavailable. Reconnect this computer."))?;
                if io.keys.is_closed() {
                    return Ok(None);
                }
                let (rx, tx) = socket.into_split();
                athena_net::shell::terminal(
                    tx,
                    rx,
                    "",
                    "xterm-256color",
                    io.size,
                    io.keys,
                    io.output,
                )
                .await
            }
            .await;
            (io.finish)(result);
        });
        true
    }
    fn run(&self, key: &str, line: &str) -> Result<(), Sentence> {
        self.act(Call::Run(key.to_owned(), line.to_owned()))
    }
    fn stop_run(&self, id: u64) {
        self.send(Call::StopRun(id));
    }
    fn runs(&self) -> Vec<RunItem> {
        self.snapshot().runs.clone()
    }
    fn clear_runs(&self) {
        self.send(Call::ClearRuns);
    }
    fn console(&self) -> Vec<ConsoleItem> {
        self.snapshot().console.clone()
    }
    fn clear_console(&self) {
        self.send(Call::ClearConsole);
    }
    fn logcat(&self) -> Option<String> {
        self.snapshot().logcat.clone()
    }
    fn set_logcat(&self, key: Option<String>) -> Result<(), Sentence> {
        self.act(Call::SetLogcat(key))
    }
    fn log(&self) -> Vec<ConsoleItem> {
        self.snapshot().log.clone()
    }
    fn clear_log(&self) {
        self.send(Call::ClearLog);
    }
    fn nearby(&self) -> Vec<NearbyItem> {
        self.snapshot().nearby.clone()
    }
    fn add_nearby(&self, key: &str) -> Result<(), Sentence> {
        self.act(Call::AddNearby(key.to_owned()))
    }
    fn host_on(&self) -> bool {
        self.snapshot().host_on
    }
    fn set_host(&self, on: bool) -> Result<(), Sentence> {
        self.act(Call::SetHost(on))
    }
    fn endpoints(&self) -> Vec<String> {
        self.snapshot().endpoints.clone()
    }
    fn connect_code(&self) -> Option<String> {
        self.snapshot().connect_code.clone()
    }
    fn guests(&self) -> Vec<DeviceRow> {
        self.snapshot().guests.clone()
    }
    fn unpair_guest(&self, device: &DeviceId) -> Result<(), Sentence> {
        self.act(Call::UnpairGuest(device.clone()))
    }
    fn revoke_service(&self, device: &DeviceId, service: &str) -> Result<(), Sentence> {
        self.act(Call::RevokeService(device.clone(), service.to_owned()))
    }
    fn guest_requests(&self) -> Vec<DeviceRequest> {
        self.snapshot().guest_requests.clone()
    }
    fn answer_guest(&self, device: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), Sentence> {
        self.act(Call::AnswerGuest(device.clone(), sequence))
    }
    fn lending(&self) -> Option<Lending> {
        self.snapshot().lending.clone()
    }
    fn set_lending(&self, on: bool) -> Result<(), Sentence> {
        self.act(Call::SetLending(on))
    }
    fn show_lending(&self) -> Result<(), Sentence> {
        self.act(Call::ShowLending)
    }
    fn network(&self) -> Option<NetworkChoices> {
        self.snapshot().network.clone()
    }
    fn set_network(&self, choices: &NetworkChoices) -> Result<bool, Sentence> {
        self.mutate(Call::SetNetwork(choices.clone()))
            .map(|restarted| restarted.as_bool().unwrap_or(false))
    }
}

/// `command` on a pseudo-terminal here, until it ends or the window lets go of it, which hangs it up. `begun` is told the
/// number of its process.
#[cfg(unix)]
pub(crate) async fn on_terminal(
    command: OnTerminal,
    size: (u16, u16),
    mut keys: tokio::sync::mpsc::Receiver<athena_api::shell::Keys>,
    output: athena_ui::desktop::TerminalOutput,
    begun: impl FnOnce(u32),
) -> Result<Option<i32>, pty_process::Error> {
    use athena_api::shell::Keys;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (pty, mut child) = command.start(size.0, size.1)?;
    if let Some(process) = child.id() {
        begun(process);
    }
    let (mut screen, mut keyboard) = pty.into_split();
    let read = async {
        let mut buf = [0; 8192];
        loop {
            match screen.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => output(&buf[..n]),
            }
        }
    };
    let write = async {
        while let Some(key) = keys.recv().await {
            match key {
                Keys::Typed(data) => keyboard.write_all(&data).await?,
                Keys::Resized { rows, columns } => {
                    keyboard.resize(pty_process::Size::new(rows, columns))?
                }
            }
        }
        Ok::<_, pty_process::Error>(())
    };
    tokio::select! {_ = read=>Ok(child.wait().await?.code()),result=write=>{result?;let _=child.kill().await;Ok(None)}}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real shell on a real pseudo-terminal: it runs what is typed, has the size asked for, and its exit code is told.
    #[cfg(unix)]
    #[tokio::test]
    async fn this_computers_own_terminal_runs_what_is_typed() {
        use athena_api::shell::Keys;
        let (typed, keys) = tokio::sync::mpsc::channel(4);
        let shown = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let screen = shown.clone();
        let sh = || OnTerminal {
            program: "/bin/sh".into(),
            words: Vec::new(),
            term: "xterm-256color".to_owned(),
            folder: None,
        };
        for line in ["stty size; echo $((6*7))-$TERM\n", "exit 3\n"] {
            typed.send(Keys::Typed(line.into())).await.unwrap();
        }
        let output = Box::new(move |bytes: &[u8]| screen.lock().unwrap().extend_from_slice(bytes));
        let ended = on_terminal(sh(), (33, 77), keys, output, |_| {}).await;
        let ended = ended.unwrap();
        assert_eq!(ended, Some(3));
        let shown = String::from_utf8(shown.lock().unwrap().clone()).unwrap();
        assert!(
            shown.contains("33 77") && shown.contains("42-xterm-256color"),
            "{shown}"
        );
        // The window lets go of it: the shell ends with it.
        let (typed, keys) = tokio::sync::mpsc::channel(4);
        drop(typed);
        assert_eq!(
            on_terminal(sh(), (24, 80), keys, Box::new(|_| {}), |_| {})
                .await
                .unwrap(),
            None
        );
    }
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
    #[derive(Default)]
    struct Service {
        calls: AtomicUsize,
        host: AtomicBool,
        history: AtomicUsize,
        slow: std::sync::Mutex<()>,
    }
    impl Transport for Service {
        fn call(&self, call: Call) -> Answer {
            drop(self.slow.lock());
            self.calls.fetch_add(1, Relaxed);
            match call {
                Call::Snapshot(feed) => {
                    if matches!(feed, Feed::Terminal | Feed::Console | Feed::All) {
                        self.history.fetch_add(1, Relaxed);
                    }
                    let host_on = self.host.load(Relaxed);
                    return serde_json::to_value(Snapshot {
                        host_on,
                        connect_code: host_on.then(|| "code".into()),
                        profile_name: "fixture".into(),
                        ..Default::default()
                    })
                    .map_err(Sentence::quoted);
                }
                Call::SetHost(value) => self.host.store(value, Relaxed),
                Call::Runs | Call::Console => {
                    self.history.fetch_add(1, Relaxed);
                }
                _ => {}
            }
            Ok(serde_json::Value::Null)
        }
    }
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_window_that_follows_nothing_asks_each_time_and_waits_for_none() {
        let service = Arc::new(Service::default());
        let theme = watch::channel(Wishes::default()).1;
        let transport: Arc<dyn Transport> = service.clone();
        let remote = Remote {
            asking: Some(Default::default()),
            ..Remote::with_feed(transport, theme, Handle::current(), Feed::Profile, None)
        };
        let mut changes = remote.changes();
        for _ in 0..3 {
            let before = service.calls.load(Relaxed);
            let slow = service.slow.lock().unwrap();
            remote.observe(Feed::Devices);
            remote.connect("phone");
            assert_eq!(service.calls.load(Relaxed), before);
            drop(slow);
            // The list, the way to the phone, and the list after that.
            while service.calls.load(Relaxed) < before + 3 {
                changes.changed().await.unwrap();
            }
        }
    }
    /// The reports are files the window reads itself: they are there when the service is what failed.
    #[tokio::test]
    async fn what_failed_is_listed_read_and_let_go_without_the_service() {
        use incidents::{Folder, Kind, Program, Status, Unavailable};
        struct Gone;
        impl Transport for Gone {
            fn call(&self, _: Call) -> Answer {
                Err(sentence!("gone"))
            }
        }
        let home = tempfile::tempdir().unwrap();
        let service = Program {
            name: "athena-daemon",
            version: "1",
        };
        let kept = Folder::of(home.path())
            .write(Kind::Panic, &service, "at a place")
            .unwrap();
        let theme = watch::channel(Wishes::default()).1;
        let place = Some(home.path().to_owned());
        let remote = Remote::with_feed(
            Arc::new(Gone),
            theme,
            Handle::current(),
            Feed::Devices,
            place,
        );
        let failures = remote.failures().unwrap();
        assert_eq!(failures.capture, None, "nobody says how it stands");
        let [row] = failures.rows.as_slice() else {
            panic!("{failures:?}")
        };
        assert_eq!(
            row.what.to_string(),
            "The background service had an error of its own"
        );
        assert!(row.text && row.name == kept);
        assert!(remote.failure_text(&kept).unwrap().ends_with("at a place"));
        assert!(remote.failure_text("../settings").is_err());
        remote.failure(FailureStep::Forget).unwrap();
        assert_eq!(remote.failures().unwrap().rows, []);
        // Once the service answers, it is said how it stands for each program.
        remote.snapshot.write().unwrap().capture =
            Some((true, Status::Unavailable(Unavailable::Missing)));
        let capture = remote.failures().unwrap().capture;
        assert_eq!(capture.is_some(), cfg!(target_os = "linux"));
        if let Some(capture) = capture {
            assert!(capture.on);
            let state = capture.programs[0].1.to_string();
            assert_eq!(state, "athena-diag is not installed");
        }
    }
    #[tokio::test]
    async fn rendering_reads_only_the_published_snapshot() {
        let service = Arc::new(Service::default());
        let remote = Remote::with_feed(
            service.clone(),
            watch::channel(Wishes::default()).1,
            Handle::current(),
            Feed::Devices,
            None,
        );
        assert_eq!(remote.profile_name(), "fixture");
        remote.observe(Feed::Computer);
        assert_eq!(remote.profile_name(), "fixture");
        let before = service.calls.load(Relaxed);
        assert_eq!(before, 2, "one response per feed");
        for _ in 0..120 {
            assert!(!remote.host_on());
            remote.network();
            remote.appearance();
            remote.accent();
            remote.profile_face();
            remote.profile_name();
            remote.guests();
            remote.guest_requests();
            remote.identity();
            remote.phones();
            remote.runs();
            remote.console();
        }
        assert_eq!(service.calls.load(Relaxed), before);
        assert_eq!(service.history.load(Relaxed), 0);
        remote.set_host(true).unwrap();
        assert!(remote.host_on());
        assert_eq!(remote.connect_code().as_deref(), Some("code"));
        service.host.store(false, Relaxed);
        remote.refresh(None);
        assert!(!remote.host_on() && remote.connect_code().is_none());
        remote.observe(Feed::Console);
        assert_eq!(service.history.load(Relaxed), 1);
    }
}

#[cfg(target_os = "linux")]
pub(crate) use socket::ensure;
pub use socket::{Socket, attach};

mod socket {
    use super::*;
    use crate::startup::program;
    use athena_app::paths::UnixStream;
    #[cfg(unix)]
    use std::os::unix::{fs::OpenOptionsExt, process::CommandExt};
    use std::{
        io,
        path::Path,
        process::{Command, Stdio},
        sync::Mutex,
        time::{Duration, Instant},
    };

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
            let ask =
                |mut stream: UnixStream| ipc::write_frame(&mut stream, &call).map(|()| stream);
            // The service on the last connection may have ended, and another one be there: a call that could not be written
            // was not heard.
            let asked = match slot.take().and_then(|stream| ask(stream).ok()) {
                Some(stream) => Ok(stream),
                None => match open(&self.path) {
                    Ok(stream) => ask(stream),
                    Err(_) => {
                        return Err(sentence!(
                            "Athena's background service is not running; it is being started again."
                        ));
                    }
                },
            };
            let answered = asked.and_then(|mut stream| Ok((ipc::read_frame(&mut stream)?, stream)));
            match answered {
                Ok((answer, stream)) => {
                    *slot = Some(stream);
                    answer
                }
                // A half-read answer would put every later one out of step: the connection is made again.
                Err(error) => Err(sentence!(
                    "Athena's background service did not answer: {reason}",
                    reason = error
                )),
            }
        }
    }

    /// Start the service in `home`, in a process group of its own so that it stays when the window goes, writing to its log.
    fn start(home: &Path) -> Result<(), Sentence> {
        let no_log = |e| {
            sentence!(
                "the background service's log cannot be opened: {reason}",
                reason = e
            )
        };
        let program = program()?;
        let log_path = ipc::log(home);
        let long = std::fs::metadata(&log_path).is_ok_and(|meta| meta.len() > LOG_LIMIT);
        let mut options = std::fs::OpenOptions::new();
        options
            .create(true)
            .append(!long)
            .write(true)
            .truncate(long);
        #[cfg(unix)]
        options.mode(0o600);
        let log = options.open(&log_path).map_err(no_log)?;
        let error = log.try_clone().map_err(no_log)?;
        let mut command = Command::new(&program);
        command
            .arg("--window")
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(error);
        #[cfg(unix)]
        command.process_group(0);
        let mut child = incidents::as_before(|| command.spawn()).map_err(|e| {
            sentence!(
                "{program} could not be started: {reason}",
                program = program.display().to_string(),
                reason = e
            )
        })?;
        // Reaped when it ends, so that a service that ends while the window is open leaves nothing behind.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }

    /// Wait until the service in `home` answers, at most [`START_TIME`].
    fn wait_until_up(home: &Path) -> Result<(), Sentence> {
        let socket = ipc::socket(home);
        let until = Instant::now() + START_TIME;
        while Instant::now() < until {
            if UnixStream::connect(&socket).is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let said = std::fs::read_to_string(ipc::log(home)).unwrap_or_default();
        let last = said.lines().rev().find(|line| !line.trim().is_empty());
        Err(match last {
            Some(last) => sentence!(
                "Athena's background service did not start in time: {reason}",
                reason = last
            ),
            None => sentence!("Athena's background service did not start in time"),
        })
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
    pub fn ensure(home: &Path) -> Result<(), Sentence> {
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
        theme: watch::Receiver<Wishes>,
        runtime: Handle,
    ) -> Result<Remote, Sentence> {
        ensure(home)?;
        let remote = Remote::with_feed(
            Arc::new(Socket::new(ipc::socket(home))),
            theme,
            runtime,
            Feed::Devices,
            Some(home.to_owned()),
        );
        remote.runtime.spawn(remote.clone().tell_front());
        let subscriber = remote.clone();
        let home = home.to_owned();
        std::thread::Builder::new()
            .name("athena-watch".to_owned())
            .spawn(move || watch_service(&home, &subscriber))
            .map_err(|e| sentence!("the window cannot follow the service: {reason}", reason = e))?;
        Ok(remote)
    }

    /// Follow the service's changes for as long as the window lives, starting the service again whenever it is gone.
    fn watch_service(home: &Path, remote: &Remote) {
        let wake = &remote.changes;
        loop {
            if let Ok(mut stream) = UnixStream::connect(ipc::socket(home))
                && ipc::write_frame(&mut stream, &Call::Watch).is_ok()
            {
                diagnostics::record(Event::ServiceConnected);
                // One that was started again knows nothing of this window yet.
                remote.front.send_modify(|_| {});
                let mut generation = None;
                while let Ok(ipc::Beat { change, called }) = ipc::read_frame(&mut stream) {
                    if let Some(called) = called {
                        *remote.called.lock().unwrap_or_else(|e| e.into_inner()) = Some(called);
                        wake.send_modify(|n| *n = n.wrapping_add(1));
                    }
                    if generation.replace(change) != Some(change) {
                        remote.refresh(None);
                    }
                }
            }
            if wake.is_closed() {
                return;
            }
            // Gone: what the window shows now says so, and the service is started again.
            diagnostics::record(Event::ServiceDisconnected);
            *remote.snapshot.write().unwrap_or_else(|e| e.into_inner()) = Snapshot::default();
            wake.send_modify(|n| *n = n.wrapping_add(1));
            std::thread::sleep(Duration::from_secs(1));
            if let Err(error) = ensure(home) {
                eprintln!("athena-desktop: {error}");
            }
        }
    }
}
