//! The helper: it traces the program that started it and writes a minidump when a signal would end that program.
//!
//! It is asked over its input, a line at a time: `traced` once its parent allows it, then `note <words>` for the next report
//! and `dump` for one of the program as it is. It says `ready`, or `denied` and why, and nothing else. It ends when the
//! program does, or when the program ends it.
//!
//! **What is left out of a minidump.** The stacks and the registers hold what the program worked with: every word there that is
//! neither an address of its memory nor a small number is written over, and the wide registers, through which every copy and
//! every cipher goes, are blank. So are the values of its arguments and of its environment, where people keep keys, and the
//! names of the files it had open or loaded, but for those of the system. What is left is what tells where the program was:
//! addresses, small numbers and the names of its threads.
use crate::{Folder, Kind, clean};
use nix::{
    errno::Errno,
    sys::{
        ptrace::{self, Options},
        signal::{Signal, kill},
        wait::{WaitPidFlag, WaitStatus, waitpid},
    },
    unistd::{Pid, getppid},
};
use std::{
    collections::{HashSet, VecDeque},
    env::consts::ARCH,
    fmt::Write as _,
    fs,
    io::{self, BufRead, Write},
    process::ExitCode,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::AcqRel},
    },
    time::{Duration, Instant},
};

/// How long the threads of the program have to stop. Then the minidump is written with those that did.
const STOP: Duration = Duration::from_secs(3);
/// The largest minidump. Past it the writer leaves stacks out.
const DUMP: u64 = 64 * 1024 * 1024;
/// The lines kept for the next report, and the most one holds.
const NOTES: usize = 64;
const NOTE: usize = 256;

type Notes = Arc<Mutex<VecDeque<String>>>;

/// All of the helper of `application`: `main` of its binary returns this. `version` is what the application says of itself.
pub fn main(application: &'static str, version: &'static str) -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (program, folder) = match arguments.as_slice() {
        [command, program, folder] if command == "watch" && crate::folder::plain(program) => {
            (program.clone(), Folder::at(folder.into()))
        }
        _ => {
            eprintln!("{application} starts this itself, to keep a report when it crashes. By itself it does nothing.");
            return ExitCode::from(64);
        }
    };
    if folder.make().is_err() {
        answer("denied folder");
        return ExitCode::FAILURE;
    }
    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line).is_err() || line.trim() != "traced" {
        return ExitCode::FAILURE;
    }
    let process = getppid();
    let notes = Notes::default();
    let wanted = Arc::new(AtomicBool::new(false));
    let asked = (Arc::clone(&notes), Arc::clone(&wanted));
    // On a thread of its own, so that who traces never waits for who asks.
    let listen = move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if line == "dump" {
                // Whoever traces waits for the program: a signal that programs do not mind wakes it, and is not passed on.
                if !asked.1.swap(true, AcqRel) {
                    let _ = kill(process, Signal::SIGURG);
                }
            } else if let Some(note) = line.strip_prefix("note ") {
                let mut notes = asked.0.lock().unwrap_or_else(PoisonError::into_inner);
                if notes.len() == NOTES {
                    notes.pop_front();
                }
                notes.push_back(note.chars().filter(|c| !c.is_control()).take(NOTE).collect());
            }
        }
    };
    let _ = std::thread::Builder::new().name("requests".into()).spawn(listen);
    let mut watch = Watch { application, version, program, process, folder, threads: HashSet::new(), notes, wanted };
    if let Err(error) = watch.attach() {
        answer(&format!("denied {error}"));
        return ExitCode::FAILURE;
    }
    answer("ready");
    watch.run();
    ExitCode::SUCCESS
}

fn answer(line: &str) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

struct Watch {
    application: &'static str,
    version: &'static str,
    program: String,
    process: Pid,
    folder: Folder,
    threads: HashSet<Pid>,
    notes: Notes,
    wanted: Arc<AtomicBool>,
}

/// The threads `process` has now.
fn threads_of(process: Pid) -> Vec<Pid> {
    let Ok(entries) = fs::read_dir(format!("/proc/{process}/task")) else { return Vec::new() };
    entries.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok()).map(Pid::from_raw).collect()
}

/// Whether the program deals with `signal` itself.
fn caught(process: Pid, signal: Signal) -> bool {
    let status = fs::read_to_string(format!("/proc/{process}/status")).unwrap_or_default();
    let mask = status.lines().find_map(|line| line.strip_prefix("SigCgt:"));
    let mask = mask.and_then(|mask| u64::from_str_radix(mask.trim(), 16).ok()).unwrap_or(0);
    mask & (1 << (signal as i32 - 1)) != 0
}

/// Whether `signal`, left to itself, ends a program with a core.
fn ends(signal: Signal) -> bool {
    use Signal::*;
    matches!(signal, SIGSEGV | SIGBUS | SIGILL | SIGFPE | SIGABRT | SIGSYS)
}

fn name_of(thread: Pid) -> String {
    let name = fs::read_to_string(format!("/proc/{thread}/comm")).unwrap_or_default();
    name.trim().chars().filter(|c| !c.is_control()).collect()
}

impl Watch {
    /// Takes every thread of the program without stopping one. Those it makes later come by themselves.
    fn attach(&mut self) -> Result<(), Errno> {
        let options = Options::PTRACE_O_TRACECLONE | Options::PTRACE_O_TRACEEXEC;
        ptrace::seize(self.process, options)?;
        self.threads = HashSet::from([self.process]);
        loop {
            let mut found = false;
            for thread in threads_of(self.process) {
                if self.threads.contains(&thread) {
                    continue;
                }
                match ptrace::seize(thread, options) {
                    Ok(()) => found |= self.threads.insert(thread),
                    // It ended since it was listed.
                    Err(Errno::ESRCH) => {}
                    Err(error) => return Err(error),
                }
            }
            if !found {
                return Ok(());
            }
        }
    }

    fn run(&mut self) {
        loop {
            match waitpid(None, Some(WaitPidFlag::__WALL)) {
                Err(Errno::EINTR) => {}
                // Nothing is left to watch.
                Err(_) => return,
                Ok(WaitStatus::PtraceEvent(thread, _, event)) if event == libc::PTRACE_EVENT_EXEC => {
                    // The program became another one, which starts a helper of its own if it wants one.
                    self.release(thread);
                    return;
                }
                Ok(WaitStatus::Stopped(thread, Signal::SIGURG)) if self.wanted.swap(false, AcqRel) => {
                    if !self.dump_and_go_on(thread) {
                        return;
                    }
                }
                Ok(WaitStatus::Stopped(thread, signal)) if ends(signal) && !caught(self.process, signal) => {
                    self.dump_and_let_end(thread, signal);
                    return;
                }
                Ok(status) => {
                    self.pass(status);
                    if self.threads.is_empty() {
                        return;
                    }
                }
            }
        }
    }

    /// What is nothing to report goes on as if nobody watched. (One thing does not: a program that is told to stop goes on at
    /// once, as ptrace has no way to leave it stopped that needs no `unsafe`.)
    fn pass(&mut self, status: WaitStatus) {
        match status {
            WaitStatus::PtraceEvent(thread, _, event) => {
                if event == libc::PTRACE_EVENT_CLONE
                    && let Some(new) = ptrace::getevent(thread).ok().and_then(|new| i32::try_from(new).ok())
                {
                    self.threads.insert(Pid::from_raw(new));
                }
                let _ = ptrace::cont(thread, None);
            }
            WaitStatus::Stopped(thread, signal) => {
                let _ = ptrace::cont(thread, signal);
            }
            WaitStatus::Exited(thread, _) | WaitStatus::Signaled(thread, _, _) => {
                self.threads.remove(&thread);
            }
            _ => {}
        }
    }

    fn release(&mut self, stopped: Pid) {
        for thread in self.threads.drain().filter(|thread| *thread != stopped) {
            let _ = ptrace::detach(thread, None);
        }
        let _ = ptrace::detach(stopped, None);
    }

    /// Stops every thread beside `held`, which a signal has stopped already, and lets go of them all as they are: the writer
    /// traces them itself.
    fn stop(&mut self, held: Pid) {
        let _ = kill(self.process, Signal::SIGSTOP);
        let mut stopped = HashSet::new();
        let until = Instant::now() + STOP;
        while stopped.len() + 1 < self.threads.len() && Instant::now() < until {
            match waitpid(None, Some(WaitPidFlag::__WALL)) {
                Ok(WaitStatus::PtraceEvent(thread, _, event)) if event == libc::PTRACE_EVENT_STOP => {
                    if thread != held {
                        stopped.insert(thread);
                    }
                }
                Err(Errno::EINTR) => {}
                Err(_) => break,
                // With it the thread that took the signal to stop, which it passes on to the others.
                Ok(status) => self.pass(status),
            }
        }
        self.release(held);
    }

    /// `thread` is held at the signal that will end the program.
    fn dump_and_let_end(&mut self, thread: Pid, signal: Signal) {
        let code = ptrace::getsiginfo(thread).map_or(0, |info| info.si_code);
        let name = name_of(thread);
        self.stop(thread);
        self.report(Kind::Crash, thread, &name, Some((signal, code)));
        // The signal was held back. Nothing in the program catches it, so sent again it ends the program as it would have: one
        // that came from outside would not come back by itself.
        let _ = kill(self.process, signal);
        let _ = kill(self.process, Signal::SIGCONT);
    }

    /// Something in the program does not answer. `woken` is held at the signal that asked. Says whether it is still watched.
    fn dump_and_go_on(&mut self, woken: Pid) -> bool {
        let first = self.process;
        let name = name_of(first);
        self.stop(woken);
        self.report(Kind::Hang, first, &name, None);
        let _ = kill(self.process, Signal::SIGCONT);
        self.attach().is_ok()
    }

    fn report(&self, kind: Kind, thread: Pid, thread_name: &str, signal: Option<(Signal, i32)>) {
        let Ok((name, mut file)) = self.folder.create(kind, &self.program, "dmp") else { return };
        // Nothing of it is on the disk before it is clean.
        let mut dump = io::Cursor::new(Vec::new());
        let mut writer =
            minidump_writer::minidump_writer::MinidumpWriterConfig::new(self.process.as_raw(), thread.as_raw());
        writer.set_minidump_size_limit(DUMP).stop_timeout(STOP).sanitize_stack();
        let written = writer.write(&mut dump).map(drop).map_err(|error| error.to_string());
        let mut dump = dump.into_inner();
        let cleaned = clean::finish(&mut dump, ARCH, signal.map(|(signal, code)| (signal as u32, code)))
            .ok_or_else(|| io::Error::other("it could not be cleaned of what may be yours"))
            .and_then(|()| file.write_all(&dump));
        if cleaned.is_err() {
            // What could not be cleaned is not kept.
            let _ = fs::remove_file(self.folder.path().join(format!("{name}.dmp")));
        }
        let what = if signal.is_some() { "A crash" } else { "No answer" };
        let mut text = format!("{what}\nprogram: {} of {} {}\n", self.program, self.application, self.version);
        if let Some((signal, code)) = signal {
            let _ = writeln!(text, "signal: {} (code {code})", signal.as_str());
        }
        let _ = writeln!(text, "thread: {thread_name}\n");
        for note in self.notes.lock().unwrap_or_else(PoisonError::into_inner).iter() {
            let _ = writeln!(text, "{note}");
        }
        let _ = match (cleaned, written) {
            (Ok(()), Ok(())) => writeln!(text, "\nThe minidump is beside this file. `minidump-stackwalk` reads it."),
            (Ok(()), Err(error)) => writeln!(text, "\nThe minidump beside this file is not whole: {error}"),
            (Err(error), _) => writeln!(text, "\nThere is no minidump: {error}"),
        };
        let _ = self.folder.beside(&name, &text);
        self.folder.keep_newest();
    }
}
