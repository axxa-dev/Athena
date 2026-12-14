//! `athena-desktop`: Athena's window on a computer. The phones it reaches, a terminal that runs on the chosen one, a
//! console, and the name and picture a phone is shown. What it shows is held by the background service
//! (`athena-daemon`), which it starts when it is not running and which stays when the window is closed.
//!
//! It takes no argument, except `--demo` in a build with the `demo` feature: the same window on a fixture, read-only.
//! Any other argument is refused, so a flag meant for something else is never silently taken along.
use athena_app::state_dir;
use std::{process::ExitCode, sync::Arc};

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The demo is chosen before anything of the person's is opened.
    #[cfg(feature = "demo")]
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
        freya::prelude::launch(athena_ui::desktop::config(demo));
        return ExitCode::SUCCESS;
    }
    if let Some(first) = args.first() {
        eprintln!(
            "athena-desktop: unknown argument {first}: this program takes none{}",
            if cfg!(feature = "demo") {
                " outside a --demo run"
            } else {
                " (--demo needs a build with --features demo)"
            }
        );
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
    // The host and the phones live in the background service, which stays when this window is closed.
    #[cfg(unix)]
    let remote = athena_desktop::remote::attach(&home, theme, runtime.handle().clone());
    #[cfg(not(unix))]
    let remote = in_process(&home, theme, &runtime);
    let remote = match remote {
        Ok(remote) => Arc::new(remote),
        Err(error) => {
            eprintln!("athena-desktop: {error}");
            return ExitCode::FAILURE;
        }
    };
    freya::prelude::launch(athena_ui::desktop::config(remote));
    ExitCode::SUCCESS
}

/// Where there is no socket for a background service, the window holds the host and the phones itself, for as long as it
/// is open.
#[cfg(not(unix))]
fn in_process(
    home: &std::path::Path,
    theme: tokio::sync::watch::Receiver<Option<bool>>,
    runtime: &tokio::runtime::Runtime,
) -> Result<athena_desktop::remote::Remote, String> {
    use athena_app::{desk::Desk, owner::Owner};
    use athena_desktop::{Window, remote::Local, start_host};
    let owner = Arc::new(Owner::open_computer(home)?);
    let desk = Desk::open_sharing(
        home,
        runtime.handle().clone(),
        owner.shared_settings(),
        None,
    )?;
    let host = Arc::downgrade(&owner);
    desk.share_endpoint(move || host.upgrade()?.endpoint());
    // A paired device may rename this computer: the console says who did.
    let console = desk.clone();
    owner.accept_card_changes(move |words| console.say(athena_app::desk::Tone::Info, words));
    if !owner.turned_off()
        && let Err(error) = start_host(&owner, &desk)
    {
        eprintln!("athena-desktop: the host could not start: {error}");
    }
    desk.keep_connected();
    let changes = desk.changes();
    let window = Window::hosting(desk, Some(owner), runtime);
    let remote = athena_desktop::remote::Remote::new(
        Arc::new(Local(window)),
        theme,
        runtime.handle().clone(),
    );
    let wake = remote.changed();
    let mut changes = changes;
    runtime.spawn(async move {
        while changes.changed().await.is_ok() {
            wake.send_modify(|n| *n = n.wrapping_add(1));
        }
    });
    Ok(remote)
}
