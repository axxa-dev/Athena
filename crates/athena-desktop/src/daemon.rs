//! `athena-daemon`: Athena's background service on a computer. It holds this computer's host (devices beside it pair,
//! paired ones run commands here) and the phones it reaches, and keeps them after the window is closed. The window
//! (`athena-desktop`) starts it when it is not running and asks it everything over its socket (`ipc.rs`).
//!
//! One runs per state folder: a second one finds the first holding the lock and leaves. The host is on unless its person
//! turned it off (the emergency switch, kept). SIGTERM or SIGINT, or a window of a newer build, ends it: the host says goodbye
//! and every phone is closed. It takes no argument.
#[cfg(unix)]
fn main() -> std::process::ExitCode {
    service::run()
}

#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "athena-daemon: the background service needs a Unix socket; the window hosts by itself here"
    );
    std::process::ExitCode::FAILURE
}

#[cfg(unix)]
mod service {
    use athena_app::{desk::Desk, owner::Owner, state_dir};
    use athena_desktop::{
        Window,
        ipc::{self, Answer, Call},
        start_host,
    };
    use std::{
        fs::{self, File, TryLockError},
        os::unix::{
            fs::{DirBuilderExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
        process::ExitCode,
        sync::Arc,
    };
    use tokio::{runtime::Handle, sync::Notify};

    pub fn run() -> ExitCode {
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_writer(std::io::stderr)
            .init();
        if let Some(first) = std::env::args().nth(1) {
            eprintln!("athena-daemon: unknown argument {first}: this program takes none");
            return ExitCode::FAILURE;
        }
        match serve() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("athena-daemon: {error}");
                ExitCode::FAILURE
            }
        }
    }

    fn serve() -> Result<(), String> {
        let home = state_dir(None);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&home)
            .map_err(|e| format!("the state folder cannot be made: {e}"))?;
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
        let stamp = std::env::current_exe()
            .ok()
            .and_then(|program| ipc::stamp(&program));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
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
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("the socket cannot be made private: {e}"))?;
        let quit = Arc::new(Notify::new());
        {
            let (window, quit, handle) = (window.clone(), quit.clone(), runtime.handle().clone());
            std::thread::Builder::new()
                .name("athena-accept".to_owned())
                .spawn(move || accept(listener, &window, &quit, &handle, stamp))
                .map_err(|e| e.to_string())?;
        }
        eprintln!("athena-daemon: running for {}", home.display());

        runtime.block_on(async {
            let mut terminate =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
            let terminated = async {
                match terminate.as_mut() {
                    Some(signal) => {
                        signal.recv().await;
                    }
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                () = terminated => {}
                () = quit.notified() => {}
            }
        });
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
    ) {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let same_person = rustix::net::sockopt::socket_peercred(&stream)
                .is_ok_and(|peer| peer.uid == rustix::process::geteuid());
            if !same_person {
                continue;
            }
            let (window, quit, handle) = (window.clone(), quit.clone(), handle.clone());
            let _ = std::thread::Builder::new()
                .name("athena-call".to_owned())
                .spawn(move || connection(stream, &window, &quit, &handle, stamp));
        }
    }

    /// Answer one connection's calls, in order, until it closes.
    fn connection(
        mut stream: UnixStream,
        window: &Window,
        quit: &Notify,
        handle: &Handle,
        stamp: Option<u128>,
    ) {
        loop {
            let Ok(call) = ipc::read_frame::<Call>(&mut stream) else {
                return;
            };
            let answer: Answer = match call {
                Call::Hello => serde_json::to_value(stamp).map_err(|e| e.to_string()),
                Call::Quit => {
                    let _ = ipc::write_frame(&mut stream, &Answer::Ok(serde_json::Value::Null));
                    quit.notify_one();
                    return;
                }
                Call::Shell(request) => {
                    let shell = window.desk().open_shell(&request.shell_stream);
                    let _inside = handle.enter();
                    if stream.set_nonblocking(true).is_ok()
                        && let Ok(stream) = tokio::net::UnixStream::from_std(stream)
                    {
                        handle.spawn(athena_app::shell_link::serve(stream, shell));
                    }
                    return;
                }
                Call::Watch => {
                    // Followed on the service's runtime, so that it simply ends with it.
                    let _inside = handle.enter();
                    if stream.set_nonblocking(true).is_ok()
                        && let Ok(stream) = tokio::net::UnixStream::from_std(stream)
                    {
                        handle.spawn(watch(stream, window.desk().changes()));
                    }
                    return;
                }
                // Calls that switch the host bind or close the network with a runtime of the owner's own: they are made
                // here, on this thread, never on the service's runtime.
                call => ipc::answer(window, call),
            };
            if ipc::write_frame(&mut stream, &answer).is_err() {
                return;
            }
        }
    }

    /// Tell the window the number of the latest change, at every change and at least every beat, until it goes away.
    async fn watch(
        mut stream: tokio::net::UnixStream,
        mut changes: tokio::sync::watch::Receiver<u64>,
    ) {
        use tokio::io::AsyncWriteExt;
        loop {
            let now = *changes.borrow_and_update();
            let Ok(frame) = ipc::frame(&now) else { return };
            if stream.write_all(&frame).await.is_err() {
                return;
            }
            if let Ok(Err(_)) = tokio::time::timeout(ipc::WATCH_BEAT, changes.changed()).await {
                return;
            }
        }
    }
}
