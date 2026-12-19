//! `athena-desktop`: Athena's window on a computer. The phones it reaches, a terminal that runs on the chosen one, a
//! console, and the name and picture a phone is shown. What it shows is held by the background service
//! (`athena-daemon`), which it starts when it is not running and which stays when the window is closed.
//!
//! Use --demo or --demot for an isolated preview of the same window.
//! Any other argument is refused, so a flag meant for something else is never silently taken along.
use athena_app::state_dir;
use std::{process::ExitCode, sync::Arc};

fn main() -> ExitCode {
    athena_desktop::diagnostics::init_tracing();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The demo is chosen before anything of the person's is opened.
    if args.iter().any(|a| a.starts_with("--demo")) {
        if let Err(error) = athena_desktop::demo::parse(&args) {
            eprintln!("athena-desktop: {error}");
            return ExitCode::FAILURE;
        }
        let demo = Arc::new(athena_desktop::demo::Demo::new());
        // A runtime only for the desktop's theme: the demo opens nothing else.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        let runtime = match runtime {
            Ok(runtime) => runtime,
            Err(error) => {
                eprintln!("athena-desktop: {error}");
                return ExitCode::FAILURE;
            }
        };
        let theme = athena_desktop::desktop_theme(&runtime);
        let handle = runtime.handle().clone();
        // A current-thread runtime runs only while something drives it: a thread of its own does.
        std::thread::spawn(move || runtime.block_on(std::future::pending::<()>()));
        demo.follow_theme(theme, &handle);
        return window(demo);
    }
    if let Some(first) = args.first() {
        eprintln!("athena-desktop: unknown argument {first}; expected --demo or --demot");
        return ExitCode::FAILURE;
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("athena-desktop: {error}");
            return ExitCode::FAILURE;
        }
    };
    let home = state_dir(None);
    let theme = athena_desktop::desktop_theme(&runtime);
    // Every open window holds a shared lock, released by the OS even on a crash.
    let _lease = match athena_desktop::ipc::window_lease(&home) {
        Ok(lease) => lease,
        Err(error) => {
            eprintln!("athena-desktop: {error}");
            return ExitCode::FAILURE;
        }
    };
    let _log = athena_desktop::diagnostics::install(&home, "window");
    let remote = athena_desktop::remote::attach(&home, theme, runtime.handle().clone());
    let remote = match remote {
        Ok(remote) => Arc::new(remote),
        Err(error) => {
            eprintln!("athena-desktop: {error}");
            return ExitCode::FAILURE;
        }
    };
    window(remote)
}

fn window(backend: Arc<dyn athena_ui::desktop::DesktopBackend>) -> ExitCode {
    match athena_ui::native::desktop(backend) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Window: {e}");
            ExitCode::FAILURE
        }
    }
}
