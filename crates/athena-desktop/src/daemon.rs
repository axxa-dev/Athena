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
    use athena_api::{Sentence, sentence};
    use athena_app::{
        desk::Desk,
        owner::Owner,
        paths::{UnixListener, UnixStream},
        state_dir,
    };
    use athena_desktop::{
        Window,
        diagnostics::{self, Event},
        ipc::{self, Answer, Beat, Call},
        start_host,
    };
    use athena_net::store;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::{
        fs::{self, File, TryLockError},
        io,
        process::ExitCode,
        sync::Arc,
    };
    use tokio::{runtime::Handle, sync::Notify};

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

    /// Ready once a window was open and none is any more, unless the person wants Athena to stay without one. A window keeps the
    /// file `leases` locked for as long as it is open.
    async fn last_window(mode: Mode, leases: File, window: &Window) -> io::Result<()> {
        if mode == Mode::Independent {
            return std::future::pending().await;
        }
        let leases = Arc::new(leases);
        let mut there = window.windows().there();
        // The one that started the service is open already. When the person signs in, none is.
        let mut open = mode == Mode::Window;
        loop {
            while !open {
                open = match leases.try_lock() {
                    Ok(()) => false,
                    Err(TryLockError::WouldBlock) => true,
                    Err(TryLockError::Error(error)) => return Err(error),
                };
                if !open {
                    leases.unlock()?;
                    // The service itself keeps what tells of them.
                    let _ = there.changed().await;
                }
            }
            closed(leases.clone()).await?;
            if !window.stays() {
                return Ok(());
            }
            open = false;
        }
    }

    /// Ready when nobody holds the file. A thread waits, which no runtime would wait for at its own end.
    async fn closed(leases: Arc<File>) -> io::Result<()> {
        let (tell, told) = tokio::sync::oneshot::channel();
        std::thread::Builder::new()
            .name("athena-windows".to_owned())
            .spawn(move || {
                let _ = tell.send(leases.lock().and_then(|()| leases.unlock()));
            })?;
        told.await.unwrap_or(Ok(()))
    }

    fn serve(mode: Mode) -> Result<(), Sentence> {
        let home = state_dir(None);
        ipc::prepare_home(&home)?;
        let leases = ipc::lease_file(&home).map_err(Sentence::quoted)?;
        // Held for the life of the service: another one in this folder that answers on its socket is left alone, and this one
        // leaves. One that holds the lock without a socket is ending (it closed its socket first, then its host and phones):
        // its lock is waited for, a little while.
        let lock = store::held(&ipc::lock(&home))
            .map_err(|e| sentence!("the lock cannot be opened: {reason}", reason = e))?;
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
                    return Err(sentence!(
                        "the lock cannot be taken: {reason}",
                        reason = error
                    ));
                }
            }
        }
        diagnostics::install(&home, "athena-daemon");
        let stamp = std::env::current_exe()
            .ok()
            .and_then(|program| ipc::stamp(&program));
        // One worker, as the host's network runtime: a second one only adds wakeups while the service is idle.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(Sentence::quoted)?;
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
        let window = Window::hosting(desk.clone(), Some(owner.clone()), &runtime);
        let wake = desk.clone();
        diagnostics::follow(move || wake.wake());
        diagnostics::capture(window.captures());

        // The lock is held, so a socket left there is a stale one.
        let socket = ipc::socket(&home);
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket)
            .map_err(|e| sentence!("the socket cannot be opened: {reason}", reason = e))?;
        #[cfg(unix)]
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
            .map_err(|e| sentence!("the socket cannot be made private: {reason}", reason = e))?;
        #[cfg(target_os = "linux")]
        let program = std::env::current_exe()
            .map_err(Sentence::quoted)?
            .with_file_name("athena-desktop");
        // Once the socket is there: what lends the terminal asks over it.
        #[cfg(target_os = "linux")]
        let window = window.lending_with(program.clone());
        // Without the web everything is written in what is here.
        match athena_net::web::Https::new() {
            Ok(web) => window.follow_web(web, &runtime),
            Err(error) => eprintln!("athena-daemon: no web: {error}"),
        }
        let window = Arc::new(window);
        let quit = Arc::new(Notify::new());
        // Set before the runtime ends, for what waits on it.
        let (closing, closed) = tokio::sync::watch::channel(false);
        {
            let (window, quit, handle) = (window.clone(), quit.clone(), runtime.handle().clone());
            std::thread::Builder::new()
                .name("athena-accept".to_owned())
                .spawn(move || accept(listener, &window, &quit, &handle, stamp, &closed))
                .map_err(Sentence::quoted)?;
        }
        #[cfg(target_os = "linux")]
        let announced = {
            let mut ends = closing.subscribe();
            let over = async move {
                let _ = ends.wait_for(|closed| *closed).await;
            };
            runtime.spawn(athena_desktop::announce::follow(
                window.clone(),
                program,
                over,
            ))
        };
        // What another program changed before it could ask over the socket.
        if let Err(error) = window.look() {
            eprintln!("athena-daemon: {error}");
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
                () = async {
                    if let Err(error) = last_window(mode, leases, &window).await {
                        eprintln!("athena-daemon: cannot tell whether a window is open: {error}");
                        std::future::pending().await
                    }
                } => {}
            }
        });
        closing.send_replace(true);
        eprintln!("athena-daemon: ending");
        let _ = fs::remove_file(&socket);
        #[cfg(target_os = "linux")]
        {
            window.end_lending();
            // What was said on the desktop is taken back: nobody would hear that it is pressed.
            let _inside = runtime.enter();
            let ended = tokio::time::timeout(std::time::Duration::from_secs(2), announced);
            let _ = runtime.block_on(ended);
        }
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
        // Kept while the window that asks here has the keyboard.
        let mut _front = None;
        loop {
            let Ok(call) = ipc::read_frame::<Call>(&mut stream) else {
                return;
            };
            diagnostics::request();
            // Something still listens for the end of the connection a program was asked on, so nothing else can be asked on it.
            let last = matches!(call, Call::Program(..));
            let event = match &call {
                Call::SetAppearance(_) | Call::SetAccent(_) | Call::SetPreference(..) => {
                    Some(Event::PreferencesSaved)
                }
                Call::SetHost(true) => Some(Event::HostStarted),
                Call::SetHost(false) => Some(Event::HostStopped),
                Call::Connect(_) => Some(Event::ConnectionRequested),
                Call::Run(..) | Call::Program(..) => Some(Event::CommandStarted),
                _ => None,
            };
            let answer: Answer = match call {
                Call::Hello => serde_json::to_value(stamp).map_err(Sentence::quoted),
                Call::Front(on) => {
                    _front = on.then(|| window.windows().in_front());
                    Ok(serde_json::Value::Null)
                }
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
                #[cfg(unix)]
                Call::Service(request) => {
                    let desk = window.desk().clone();
                    let _inside = handle.enter();
                    if stream.set_nonblocking(true).is_ok()
                        && let Ok(stream) = tokio::net::UnixStream::from_std(stream)
                    {
                        handle.spawn(async move {
                            let opened = desk.lend_service(&request.service_stream).await;
                            athena_app::service_link::serve(stream, opened).await;
                        });
                    }
                    return;
                }
                Call::Program(key, words) => {
                    let ended = match gone(&stream) {
                        Ok(gone) => handle.block_on(window.desk().program(&key, words, gone)),
                        Err(error) => Err(Sentence::quoted(error)),
                    };
                    ended.and_then(|ran| {
                        serde_json::to_value(ipc::Ran::from(ran)).map_err(Sentence::quoted)
                    })
                }
                Call::Watch => {
                    diagnostics::record(Event::WindowAttached);
                    // A window that reads nothing does not keep this thread for ever.
                    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(20)));
                    if let Ok(gone) = gone(&stream) {
                        handle.block_on(watch(&stream, gone, window, closed));
                    }
                    let _ = stream.shutdown(std::net::Shutdown::Both);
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
            if ipc::write_frame(&mut stream, &answer).is_err() || last {
                let _ = stream.shutdown(std::net::Shutdown::Both);
                return;
            }
        }
    }

    /// Ready when whoever is at the other end of a connection closes it. It says nothing more until then.
    fn gone(stream: &UnixStream) -> std::io::Result<impl Future<Output = ()> + use<>> {
        use std::io::Read;
        let mut stream = stream.try_clone()?;
        let (tell, told) = tokio::sync::oneshot::channel::<()>();
        std::thread::Builder::new()
            .name("athena-program".to_owned())
            .spawn(move || {
                let _ = stream.read(&mut [0]);
                drop(tell);
            })?;
        Ok(async {
            let _ = told.await;
        })
    }

    /// Tell the window the number of the latest change and what it is called for, whenever there is something of either, until
    /// it is `gone` or the service ends (`closed`).
    async fn watch(
        mut stream: &UnixStream,
        gone: impl Future<Output = ()>,
        window: &Window,
        mut closed: tokio::sync::watch::Receiver<bool>,
    ) {
        use std::io::Write;
        tokio::pin!(gone);
        let mut changes = window.desk().changes();
        let mut calls = window.windows().follow();
        loop {
            let change = *changes.borrow_and_update();
            let heard = calls.told(|called| {
                let called = called.cloned();
                ipc::frame(&Beat { change, called })
                    .is_ok_and(|frame| stream.write_all(&frame).is_ok())
            });
            if !heard {
                return;
            }
            tokio::select! {
                _ = closed.wait_for(|closed| *closed) => return,
                () = &mut gone => return,
                () = calls.called() => {}
                changed = changes.changed() => {
                    if changed.is_err() {
                        return;
                    }
                }
            }
        }
    }

    #[cfg(all(test, unix))]
    mod tests {
        use super::*;
        use std::time::Duration;

        #[test]
        fn a_program_is_unwanted_when_its_connection_closes_and_not_before() {
            let (ours, theirs) = UnixStream::pair().unwrap();
            let gone = gone(&ours).unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .unwrap();
            runtime.block_on(async {
                tokio::pin!(gone);
                let soon = tokio::time::timeout(Duration::from_millis(50), &mut gone);
                assert!(soon.await.is_err());
                drop(theirs);
                let then = tokio::time::timeout(Duration::from_secs(10), gone);
                assert!(then.await.is_ok());
            });
        }
    }
}
