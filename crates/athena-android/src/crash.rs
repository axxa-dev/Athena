//! What is kept when Athena fails on a phone (`incidents`). Many phones do not let the system's log be read, so the page of
//! diagnostics shows it.
//!
//! The application's library is stripped when it is packaged. A frame of a report is therefore a file and an offset in it,
//! which `llvm-addr2line -Cfe` turns back into a function and a line with the unstripped library that the build keeps
//! (`target/distribution/android/debug/symbols`).
use incidents::{Folder, Kind, Program, Watchdog};
use std::{path::Path, sync::Arc, time::Duration};

const PROGRAM: Program = Program {
    name: "athena-phone",
    version: env!("CARGO_PKG_VERSION"),
};
/// How long the window may take over one thing before that is a failure.
const PATIENCE: Duration = Duration::from_secs(10);

/// Keep every failure of this process in the private folder `directory`. Saying it again changes nothing.
pub(crate) fn install(directory: &Path) -> Folder {
    let folder = Folder::of(directory);
    std::panic::set_hook(Box::new(|panic| {
        log::error!("a panic at {}", incidents::said(panic));
    }));
    incidents::watch_panics(PROGRAM, folder.clone(), |_| ());
    folder
}

/// Watches the thread the window is on: when that takes too long over something, a report says over what.
pub(crate) fn watchdog(folder: Folder) -> Arc<Watchdog> {
    Arc::new(Watchdog::new(PATIENCE, move |what, age| {
        log::warn!("no answer: {what}, for {} s", age.as_secs());
        let text = format!("{what}, for {} s\n", age.as_secs());
        let _ = folder.write(Kind::Hang, &PROGRAM, &text);
    }))
}
