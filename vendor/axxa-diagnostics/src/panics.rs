//! A report of every panic.
use crate::{Folder, Kind};
use std::{fmt::Write, panic::PanicHookInfo};

/// The most frames of one panic that are written.
const FRAMES: usize = 96;

/// The program a report is of.
#[derive(Clone, Copy, Debug)]
pub struct Program {
    /// How it is called in the name of a file: small letters, digits and `-`.
    pub name: &'static str,
    /// Its version, with whatever tells one build from another.
    pub version: &'static str,
}

/// From now on every panic leaves a report in `folder`, and then what was done at a panic before is done.
///
/// `doing` adds what the application was doing, in words of its own: never something it was given or shows. It runs on the
/// thread that panicked, which may hold any lock: it must not wait for one.
pub fn watch_panics(program: Program, folder: Folder, doing: impl Fn(&mut String) + Send + Sync + 'static) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let mut text = String::new();
        let thread = std::thread::current();
        let _ = writeln!(text, "thread: {}\n{}\n", thread.name().unwrap_or("without a name"), said(panic));
        doing(&mut text);
        text.push('\n');
        frames(&mut text);
        let _ = folder.write(Kind::Panic, &program, &text);
        before(panic);
    }));
}

/// Where a panic was and what it said, as far as that was written in the code: `src/a.rs:7:5: the list is empty`.
///
/// Words put together while running can hold anything, a name or a key, so they are not repeated: the place tells which they
/// were.
pub fn said(panic: &PanicHookInfo<'_>) -> String {
    let place = panic.location().map_or_else(|| "at an unknown place".to_owned(), ToString::to_string);
    match panic.payload().downcast_ref::<&'static str>() {
        Some(words) => format!("{place}: {words}"),
        None => place,
    }
}

/// The frames of this thread, the newest first: each as the file it is in with its place there, which `addr2line` makes a
/// function and a line of when it has the same build with its symbols, and the function where the build has its name.
pub fn frames(text: &mut String) {
    let loaded = loaded();
    let mut count = 0;
    backtrace::trace(|frame| {
        let address = frame.ip() as u64;
        let _ = match loaded.iter().rfind(|(from, to, ..)| (*from..*to).contains(&address)) {
            Some((_, _, base, file)) => write!(text, "  {file}+{:#x}", address - base),
            None => write!(text, "  {address:#x}"),
        };
        let mut named = false;
        backtrace::resolve_frame(frame, |symbol| {
            if let Some(name) = symbol.name().filter(|_| !named) {
                named = true;
                let _ = write!(text, " {name:#}");
            }
        });
        text.push('\n');
        count += 1;
        count < FRAMES
    });
}

/// The code this process has loaded: from, to, where its file begins in memory, and the file's name without its folder.
fn loaded() -> Vec<(u64, u64, u64, String)> {
    // Only Linux and Android have it. Elsewhere a frame is an address.
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    placed(&maps)
}

fn placed(maps: &str) -> Vec<(u64, u64, u64, String)> {
    let mut found: Vec<(u64, u64, u64, String)> = Vec::new();
    // The path and the offset in its file of the mapping before.
    let mut before = ("", 0);
    for line in maps.lines() {
        // 7f00-7f10 r-xp 00001000 fd:00 1234    /usr/lib/libc.so.6
        let mut fields = line.splitn(6, char::is_whitespace);
        let (Some(range), _, Some(offset)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let path = fields.nth(2).unwrap_or_default().trim_start();
        let Some((from, to)) = range.split_once('-') else { continue };
        let hex = |digits: &str| u64::from_str_radix(digits, 16).ok();
        let (Some(from), Some(to), Some(offset)) = (hex(from), hex(to), hex(offset)) else { continue };
        if !path.starts_with('/') {
            continue;
        }
        // A file's parts follow one another. The same file further on, at a smaller offset, is loaded again.
        let base = match found.last() {
            Some((.., base, _)) if before.0 == path && offset > before.1 => *base,
            _ => from,
        };
        before = (path, offset);
        found.push((from, to, base, path.rsplit('/').next().unwrap_or(path).to_owned()));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_counted_from_where_its_file_begins() {
        let maps = "\
5000-6000 r--p 00000000 fd:00 11    /opt/some one/window
6000-9000 r-xp 00001000 fd:00 11    /opt/some one/window
9000-a000 rw-p 00000000 00:00 0
a000-b000 r--p 00200000 fd:00 12    /data/base.apk
b000-c000 r-xp 00201000 fd:00 12    /data/base.apk
d000-e000 r--p 00100000 fd:00 12    /data/base.apk
f000-f100 r-xp 00000000 00:00 0     [vdso]
";
        let found = placed(maps);
        let at = |address: u64| {
            let (_, _, base, file) = found.iter().rfind(|(from, to, ..)| (*from..*to).contains(&address)).unwrap();
            (file.as_str(), address - base)
        };
        assert_eq!(at(0x6010), ("window", 0x1010));
        assert_eq!(at(0xb004), ("base.apk", 0x1004), "a library inside a package is counted from its own beginning");
        assert_eq!(at(0xd008), ("base.apk", 0x8), "and the next one from its own");
        assert!(!found.iter().any(|(.., file)| file.contains("vdso")));
    }
}
