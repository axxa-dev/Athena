//! What is kept of a panic, for a crash nobody can reproduce. Many phones do not let the system's log be read, so every panic is
//! also written to the private folder: `last-panic.txt` for the last one, and `panics.log` for the history (the newest at the
//! end, the file kept under [`HISTORY_BYTES`]).
//!
//! The application's library is stripped when it is packaged, so the toolchain's backtrace names no function. Each frame is
//! therefore also written as the library it is in and its offset there, which `llvm-addr2line -Cfe` turns back into a function
//! and a line with the unstripped library the build keeps (`target/distribution/android/debug/symbols`).
//!
//! Nothing of what the person did is written: the message of the panic, where it happened, and the frames.
#![allow(unsafe_code)]

use std::{fmt::Write as _, io::Write as _, path::Path};

/// The most of `panics.log` that is kept; older entries are dropped from its start.
const HISTORY_BYTES: usize = 64 * 1024;

/// Keep every panic of this process in `directory`.
pub(crate) fn install(directory: &Path) {
    let last = directory.join("last-panic.txt");
    let history = directory.join("panics.log");
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|time| time.as_secs())
            .unwrap_or(0);
        let thread = std::thread::current();
        let entry = format!(
            "=== {seconds} Athena {} thread {}\n{info}\n{}\n",
            env!("CARGO_PKG_VERSION"),
            thread.name().unwrap_or("unnamed"),
            frames()
        );
        let _ = std::fs::write(&last, &entry);
        append(&history, &entry);
    }));
}

/// Each frame of the current thread as `library+offset`.
fn frames() -> String {
    let mut text = String::new();
    backtrace::trace(|frame| {
        let ip = frame.ip();
        let mut place: libc::Dl_info = libc::Dl_info {
            dli_fname: std::ptr::null(),
            dli_fbase: std::ptr::null_mut(),
            dli_sname: std::ptr::null(),
            dli_saddr: std::ptr::null_mut(),
        };
        // SAFETY: `dladdr` only reads the loader's tables for the address it is given and writes into `place`, which lives
        // for the call; an address in no loaded object makes it return 0 and leaves `place` as it was.
        let found = unsafe { libc::dladdr(ip.cast_const(), &mut place) } != 0;
        if found && !place.dli_fbase.is_null() && !place.dli_fname.is_null() {
            // SAFETY: a non-null `dli_fname` from `dladdr` is the loader's own NUL-terminated path of the object, valid while
            // it stays loaded, which it does for the length of this call.
            let path = unsafe { std::ffi::CStr::from_ptr(place.dli_fname) }.to_string_lossy();
            let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            let offset = (ip as usize).wrapping_sub(place.dli_fbase as usize);
            let _ = writeln!(text, "  {name}+{offset:#x}");
        } else {
            let _ = writeln!(text, "  ?{:#x}", ip as usize);
        }
        true
    });
    text
}

/// Add `entry` at the end of the history, dropping its oldest bytes beyond [`HISTORY_BYTES`].
fn append(path: &Path, entry: &str) {
    let mut kept = std::fs::read(path).unwrap_or_default();
    kept.extend_from_slice(entry.as_bytes());
    if kept.len() > HISTORY_BYTES {
        let cut = kept.len() - HISTORY_BYTES;
        // Start at the next entry, so that no entry is kept in part.
        let start = kept[cut..]
            .windows(4)
            .position(|window| window == b"=== ")
            .map_or(cut, |at| cut + at);
        kept.drain(..start);
    }
    if let Ok(mut file) = std::fs::File::create(path) {
        let _ = file.write_all(&kept);
    }
}
