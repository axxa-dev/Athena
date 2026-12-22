//! `athena-daemon`: Athena's background service on a computer. It holds this computer's host (devices beside it pair,
//! paired ones run commands here) and the phones it reaches, and keeps them after the window is closed. The window
//! (`athena-desktop`) starts it when it is not running and asks it everything over its socket (`ipc.rs`).
//!
//! One runs per state folder: a second one finds the first holding the lock and leaves. The host is on unless its person
//! turned it off (the emergency switch, kept). SIGTERM or SIGINT, or a window of a newer build, ends it: the host says goodbye
//! and every phone is closed. Explicitly launched owners do not depend on window lifetime.
#![cfg_attr(windows, windows_subsystem = "windows")]
fn main() -> std::process::ExitCode {
    service::run()
}

mod service {
    use athena_app::{desk::Desk, owner::Owner, state_dir};
    use athena_desktop::{
        Window,
        diagnostics::{self, Event},
        ipc::{self, Answer, Call},
        start_host,
    };
    #[cfg(unix)]
    use std::os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    };
    use std::{
        fs::{self, File, TryLockError},
        process::ExitCode,
        sync::Arc,
    };
    use tokio::{runtime::Handle, sync::Notify};
    #[cfg(windows)]
    use uds_windows::{UnixListener, UnixStream};

    pub fn run() -> ExitCode {
        diagnostics::init_tracing();
        let args: Vec<_> = std::env::args().skip(1).collect();
        let mode = match args.as_slice() {
            [] => Mode::Independent,
            [flag] if flag == "--window" => Mode::Window,
            [flag] if flag == "--login" => Mode::Login,
            _ => {
                eprintln!("athena-daemon: expected no arguments, --window or --login");
                return ExitCode::FAILURE;
            }
        };
        match serve(mode) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("athena-daemon: {error}");
                ExitCode::FAILURE
            }
        }
    }

    #[derive(PartialEq)]
    enum Mode {
        Independent,
        Window,
        Login,
    }

    async fn last_window(mode: Mode, file: File, owner: &Owner) {
        if mode == Mode::Independent {
            return std::future::pending().await;
        }
        let mut attached = mode == Mode::Window;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            if attached && owner.settings().flag("ui.background", cfg!(unix)) {
                continue;
            }
            match file.try_lock() {
                Ok(()) => {
                    let _ = file.unlock();
                    if attached {
                        return;
                    }
                }
                Err(TryLockError::WouldBlock) => attached = true,
                Err(TryLockError::Error(error)) => {
                    eprintln!("athena-daemon: cannot check open windows: {error}");
                    return std::future::pending().await;
                }
            }
        }
    }

    fn serve(mode: Mode) -> Result<(), String> {
        let home = state_dir(None);
        ipc::prepare_home(&home)?;
        let leases = ipc::lease_file(&home).map_err(|e| e.to_string())?;
        // Held for the life of the service: another one in this folder that answers on its socket is left alone, and this one
        // leaves. One that holds the lock without a socket is ending (it closed its socket first, then its host and phones):
        // its lock is waited for, a little while.
        let lock = File::create(ipc::lock(&home))
            .map_err(|e| format!("the lock cannot be opened: {e}"))?;
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) => {
                    if UnixStream::connect(ipc::socket(&home)).is_ok()
                        || std::time::Instant::now() >= until
                    {
                        eprintln!("athena-daemon: already running for {}", home.display());
                        return Ok(());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                Err(TryLockError::Error(error)) => {
                    return Err(format!("the lock cannot be taken: {error}"));
                }
            }
        }
        let _log = diagnostics::install(&home, "daemon");
        let stamp = std::env::current_exe()
            .ok()
            .and_then(|program| ipc::stamp(&program));
        // One worker, as the host's network runtime: a second one only adds wakeups while the service is idle.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        // This computer's host and its desk share one key, one settings file and, while the host runs, one endpoint.
        let owner = Arc::new(Owner::open_computer(&home)?);
        let desk = Desk::open_sharing(
            &home,
            runtime.handle().clone(),
            owner.shared_settings(),
            None,
        )?;
        let host = Arc::downgrade(&owner);
        desk.share_endpoint(move || host.upgrade()?.endpoint());
        // A paired device may rename this computer: the console says who did.
        let console = desk.clone();
        owner.accept_card_changes(move |words| console.say(athena_app::desk::Tone::Info, words));
        // The host is on whenever Athena runs, unless its person turned it off (the emergency switch).
        if !owner.turned_off()
            && let Err(error) = start_host(&owner, &desk)
        {
            eprintln!("athena-daemon: the host could not start: {error}");
        }
        // What `athena grant` and `athena revoke` change while this runs counts here too.
        runtime.spawn(owner.permissions().clone().follow_stored());
        // The paired devices that follow this computer are told when it suspends or its lid is closed.
        #[cfg(target_os = "linux")]
        runtime.spawn(athena_desktop::sleep::follow(Arc::downgrade(&owner)));
        // A phone that was connected comes back by itself when it is reachable again, as Peersus devices do.
        desk.keep_connected();
        let window = Arc::new(Window::hosting(desk.clone(), Some(owner.clone()), &runtime));

        // The lock is held, so a socket left there is a stale one.
        let socket = ipc::socket(&home);
        let _ = fs::remove_file(&socket);
        let listener =
            UnixListener::bind(&socket).map_err(|e| format!("the socket cannot be opened: {e}"))?;
        #[cfg(unix)]
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("the socket cannot be made private: {e}"))?;
        let quit = Arc::new(Notify::new());
        // Set before the runtime ends: a window's watching thread then returns instead of waiting on a timer of a runtime
        // that is shutting down (which panics).
        let (closing, closed) = tokio::sync::watch::channel(false);
        {
            let (window, quit, handle) = (window.clone(), quit.clone(), runtime.handle().clone());
            std::thread::Builder::new()
                .name("athena-accept".to_owned())
                .spawn(move || accept(listener, &window, &quit, &handle, stamp, &closed))
                .map_err(|e| e.to_string())?;
        }
        diagnostics::record(Event::Ready);

        runtime.block_on(async {
            #[cfg(unix)]
            let mut terminate =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
            #[cfg(unix)]
            let terminated = async {
                match terminate.as_mut() {
                    Some(signal) => {
                        signal.recv().await;
                    }
                    None => std::future::pending().await,
                }
            };
            #[cfg(windows)]
            let terminated = std::future::pending::<()>();
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                () = terminated => {}
                () = quit.notified() => {}
                () = last_window(mode, leases, &owner) => {}
            }
        });
        closing.send_replace(true);
        eprintln!("athena-daemon: ending");
        let _ = fs::remove_file(&socket);
        desk.shutdown();
        owner.stop();
        Ok(())
    }

    /// Take every connection made to the socket, each served on a thread of its own, from this person's own programs only.
    fn accept(
        listener: UnixListener,
        window: &Arc<Window>,
        quit: &Arc<Notify>,
        handle: &Handle,
        stamp: Option<u128>,
        closed: &tokio::sync::watch::Receiver<bool>,
    ) {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            #[cfg(target_os = "linux")]
            let same_person = rustix::net::sockopt::socket_peercred(&stream)
                .is_ok_and(|peer| peer.uid == rustix::process::geteuid());
            #[cfg(all(unix, not(target_os = "linux")))]
            let same_person = {
                let _guard = handle.enter();
                stream
                    .try_clone()
                    .and_then(|copy| {
                        copy.set_nonblocking(true)?;
                        tokio::net::UnixStream::from_std(copy)?.peer_cred()
                    })
                    .is_ok_and(|peer| peer.uid() == rustix::process::geteuid().as_raw())
                    && stream.set_nonblocking(false).is_ok()
            };
            #[cfg(unix)]
            if !same_person {
                continue;
            }
            let (window, quit, handle, closed) =
                (window.clone(), quit.clone(), handle.clone(), closed.clone());
            let _ = std::thread::Builder::new()
                .name("athena-call".to_owned())
                .spawn(move || connection(stream, &window, &quit, &handle, stamp, closed));
        }
    }

    /// Answer one connection's calls, in order, until it closes.
    fn connection(
        mut stream: UnixStream,
        window: &Window,
        quit: &Notify,
        handle: &Handle,
        stamp: Option<u128>,
        closed: tokio::sync::watch::Receiver<bool>,
    ) {
        loop {
            let Ok(call) = ipc::read_frame::<Call>(&mut stream) else {
                return;
            };
            diagnostics::request();
            let event = match &call {
                Call::SetAppearance(_) | Call::SetAccent(_) | Call::SetPreference(..) => {
                    Some(Event::PreferencesSaved)
                }
                Call::SetHost(true) => Some(Event::HostStarted),
                Call::SetHost(false) => Some(Event::HostStopped),
                Call::Connect(_) => Some(Event::ConnectionRequested),
                Call::Run(..) => Some(Event::CommandStarted),
                _ => None,
            };
            let answer: Answer = match call {
                Call::Hello => serde_json::to_value(stamp).map_err(|e| e.to_string()),
                Call::Quit => {
                    let _ = ipc::write_frame(&mut stream, &Answer::Ok(serde_json::Value::Null));
                    quit.notify_one();
                    return;
                }
                #[cfg(unix)]
                Call::Shell(request) => {
                    let desk = window.desk().clone();
                    let _inside = handle.enter();
                    if stream.set_nonblocking(true).is_ok()
                        && let Ok(stream) = tokio::net::UnixStream::from_std(stream)
                    {
                        handle.spawn(async move {
                            let shell = desk.lend_shell(&request.shell_stream).await;
                            diagnostics::record(if matches!(shell, Ok(Some(_))) {
                                Event::ShellOpened
                            } else {
                                Event::ShellUnavailable
                            });
                            athena_app::shell_link::serve(stream, shell).await;
                        });
                    }
                    return;
                }
                Call::Watch => {
                    diagnostics::record(Event::WindowAttached);
                    // This connection already has a dedicated blocking thread. The
                    // notification stream is the same on Unix and Windows.
                    let _ = stream.set_write_timeout(Some(ipc::WATCH_BEAT));
                    handle.block_on(watch(stream, window.desk().changes(), closed));
                    return;
                }
                // Calls that switch the host bind or close the network with a runtime of the owner's own: they are made
                // here, on this thread, never on the service's runtime.
                call => ipc::answer(window, call),
            };
            if answer.is_err() {
                diagnostics::record(if event == Some(Event::CommandStarted) {
                    Event::CommandFailed
                } else {
                    Event::RequestFailed
                });
            } else if let Some(kind) = event {
                diagnostics::record(kind);
            }
            if ipc::write_frame(&mut stream, &answer).is_err() {
                return;
            }
        }
    }

    /// Tell the window the number of the latest change, at every change and at least every beat, until it goes away or the
    /// service ends (`closed`).
    async fn watch(
        mut stream: UnixStream,
        mut changes: tokio::sync::watch::Receiver<u64>,
        mut closed: tokio::sync::watch::Receiver<bool>,
    ) {
        use std::io::Write;
        loop {
            let now = *changes.borrow_and_update();
            let Ok(frame) = ipc::frame(&now) else { return };
            if stream.write_all(&frame).is_err() {
                return;
            }
            // Ending first: once the service ends, the timer below must not be polled again.
            tokio::select! {
                biased;
                _ = closed.wait_for(|closed| *closed) => return,
                changed = tokio::time::timeout(ipc::WATCH_BEAT, changes.changed()) => {
                    if let Ok(Err(_)) = changed {
                        return;
                    }
                }
            }
        }
    }
}
