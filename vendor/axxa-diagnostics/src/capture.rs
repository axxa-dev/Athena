//! Crash capture, from the side of the program that is watched.
//!
//! Nothing of it runs in the program: no signal handler, no code that makes a dump. A helper is started beside it and allowed
//! to trace it; when a signal would end the program, the helper writes what is left of it and lets it end as it would have.
use crate::Folder;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
};

/// Why a program that should be watched is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Unavailable {
    /// There is no such thing on this system: only Linux has it.
    System,
    /// The helper is not beside the program.
    Missing,
    /// The helper could not be started, or did not answer.
    NotStarted,
    /// The system does not let one program trace another, or something else traces this one already.
    Refused,
    /// The helper was there and has ended.
    Ended,
}

/// How the capture of one program stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Status {
    /// Nobody switched it on.
    #[default]
    Off,
    /// The helper is being started.
    Starting,
    /// The helper watches.
    Watching,
    /// It is switched on, and nothing watches.
    Unavailable(Unavailable),
}

/// The helper `name` where this program is.
pub fn beside(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe().map_or_else(|_| PathBuf::from(&file), |program| program.with_file_name(&file))
}

enum Wish {
    On,
    Off,
    /// The helper with this process number has ended.
    #[cfg(target_os = "linux")]
    Ended(u32),
    /// Nobody wishes anything any more.
    #[cfg(target_os = "linux")]
    End,
}

struct Shared {
    status: Mutex<Status>,
    #[cfg(target_os = "linux")]
    requests: Mutex<Option<std::process::ChildStdin>>,
    changed: Box<dyn Fn(Status) + Send + Sync>,
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn publish(&self, status: Status) {
        if std::mem::replace(&mut *locked(&self.status), status) != status {
            (self.changed)(status);
        }
    }
}

/// The capture of this process, as the person wants it. Off, it is nothing: no thread and no helper.
pub struct Capture {
    helper: PathBuf,
    program: &'static str,
    folder: Folder,
    shared: Arc<Shared>,
    worker: Mutex<Option<mpsc::Sender<Wish>>>,
}

impl Capture {
    /// The capture of `program`, as files name it, by the helper at `helper` (see [`beside`]). It is off until it is
    /// [set](Self::set). `changed` is told each time it stands otherwise, on a thread of the capture's own.
    pub fn new(
        helper: PathBuf,
        program: &'static str,
        folder: Folder,
        changed: impl Fn(Status) + Send + Sync + 'static,
    ) -> Self {
        let shared = Shared {
            status: Mutex::default(),
            #[cfg(target_os = "linux")]
            requests: Mutex::default(),
            changed: Box::new(changed),
        };
        Self { helper, program, folder, shared: Arc::new(shared), worker: Mutex::default() }
    }

    /// How it stands now.
    pub fn status(&self) -> Status {
        *locked(&self.shared.status)
    }

    /// Switches it on or off, and returns at once.
    pub fn set(&self, on: bool) {
        let mut worker = locked(&self.worker);
        if worker.is_none() && on {
            *worker = self.start_worker();
        }
        if let Some(worker) = &*worker {
            let _ = worker.send(if on { Wish::On } else { Wish::Off });
        }
    }

    /// Leaves a line for the next report: what the application does, in words of its own, never what it was given. The
    /// newest are kept. It never waits.
    pub fn note(&self, line: &str) {
        let line: String = line.chars().filter(|c| !c.is_control()).collect();
        self.ask(&format!("note {line}\n"));
    }

    /// Asks for a minidump of the program as it is, while it goes on: something in it does not answer. Says whether there
    /// was a helper to ask.
    pub fn dump(&self) -> bool {
        self.ask("dump\n")
    }
}

#[cfg(not(target_os = "linux"))]
impl Capture {
    fn ask(&self, _line: &str) -> bool {
        false
    }

    fn start_worker(&self) -> Option<mpsc::Sender<Wish>> {
        let _ = (&self.helper, self.program, &self.folder);
        let (wishes, wished) = mpsc::channel();
        let shared = Arc::clone(&self.shared);
        let work = move || {
            for wish in wished {
                shared.publish(match wish {
                    Wish::On => Status::Unavailable(Unavailable::System),
                    Wish::Off => Status::Off,
                });
            }
        };
        std::thread::Builder::new().name("crash-capture".into()).spawn(work).ok()?;
        Some(wishes)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use rustix::{
        fs::OFlags,
        io::Errno,
        process::{PTracer, Pid, set_ptracer},
    };
    use std::{
        io::{BufRead, BufReader, Read, Write},
        path::Path,
        process::{Child, Command, Stdio},
        time::Duration,
    };

    /// How long the helper may take to answer.
    const ANSWER: Duration = Duration::from_secs(5);

    /// The helper while it runs. It ends when this is dropped, and lets the program go at once.
    struct Watch(Child);

    impl Drop for Watch {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    impl Capture {
        /// One line to the helper. A helper that does not read is not waited for.
        pub(super) fn ask(&self, line: &str) -> bool {
            locked(&self.shared.requests).as_mut().is_some_and(|helper| helper.write_all(line.as_bytes()).is_ok())
        }

        pub(super) fn start_worker(&self) -> Option<mpsc::Sender<Wish>> {
            let (wishes, wished) = mpsc::channel();
            let (helper, program, folder) = (self.helper.clone(), self.program, self.folder.clone());
            let shared = Arc::clone(&self.shared);
            let ended = wishes.clone();
            let work = move || {
                let mut watch: Option<Watch> = None;
                for wish in wished {
                    match wish {
                        Wish::On if watch.is_none() => {
                            shared.publish(Status::Starting);
                            match start(&helper, program, &folder, &shared, &ended) {
                                Ok(started) => {
                                    watch = Some(started);
                                    shared.publish(Status::Watching);
                                }
                                Err(why) => shared.publish(Status::Unavailable(why)),
                            }
                        }
                        Wish::On => {}
                        Wish::Off => {
                            *locked(&shared.requests) = None;
                            watch = None;
                            shared.publish(Status::Off);
                        }
                        Wish::Ended(process) => {
                            if watch.as_ref().is_some_and(|watch| watch.0.id() == process) {
                                *locked(&shared.requests) = None;
                                watch = None;
                                shared.publish(Status::Unavailable(Unavailable::Ended));
                            }
                        }
                        Wish::End => break,
                    }
                }
            };
            std::thread::Builder::new().name("crash-capture".into()).spawn(work).ok()?;
            Some(wishes)
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            // The helper ends with the worker, and with the helper the thread that listens to it.
            if let Some(worker) = locked(&self.worker).take() {
                let _ = worker.send(Wish::End);
            }
        }
    }

    fn start(
        helper: &Path,
        program: &str,
        folder: &Folder,
        shared: &Shared,
        ended: &mpsc::Sender<Wish>,
    ) -> Result<Watch, Unavailable> {
        if !helper.is_file() {
            return Err(Unavailable::Missing);
        }
        let mut command = Command::new(helper);
        command.arg("watch").arg(program).arg(folder.path());
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut watch = Watch(command.spawn().map_err(|_| Unavailable::NotStarted)?);
        let process = watch.0.id();
        let (Some(mut requests), Some(answers), Some(tracer)) =
            (watch.0.stdin.take(), watch.0.stdout.take(), i32::try_from(process).ok().and_then(Pid::from_raw))
        else {
            return Err(Unavailable::NotStarted);
        };
        match set_ptracer(PTracer::ProcessID(tracer)) {
            // A kernel without that rule does not know the question, and lets a child trace its parent.
            Ok(()) | Err(Errno::INVAL) => {}
            Err(_) => return Err(Unavailable::Refused),
        }
        requests.write_all(b"traced\n").map_err(|_| Unavailable::NotStarted)?;
        // From here on a full pipe is an error, not a wait.
        rustix::fs::fcntl_setfl(&requests, OFlags::NONBLOCK).map_err(|_| Unavailable::NotStarted)?;
        let (said, answer) = mpsc::channel();
        let ended = ended.clone();
        let listen = move || {
            let mut answers = BufReader::new(answers);
            let mut line = String::new();
            let _ = answers.read_line(&mut line);
            let _ = said.send(line);
            // The helper says nothing more: this ends when the helper does.
            let _ = answers.read_to_end(&mut Vec::new());
            let _ = ended.send(Wish::Ended(process));
        };
        std::thread::Builder::new()
            .name("crash-capture-ear".into())
            .spawn(listen)
            .map_err(|_| Unavailable::NotStarted)?;
        match answer.recv_timeout(ANSWER) {
            Ok(line) if line.trim() == "ready" => {
                *locked(&shared.requests) = Some(requests);
                Ok(watch)
            }
            Ok(line) if line.starts_with("denied") => Err(Unavailable::Refused),
            _ => Err(Unavailable::NotStarted),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_helper_that_is_not_there_is_named_and_switched_off_is_off() {
        let data = tempfile::tempdir().unwrap();
        let (told, changes) = mpsc::channel();
        let capture = Capture::new(data.path().join("helper"), "window", Folder::of(data.path()), move |status| {
            let _ = told.send(status);
        });
        assert_eq!(capture.status(), Status::Off);
        capture.set(false);
        assert!(locked(&capture.worker).is_none(), "off, there is no thread");
        assert!(!capture.dump(), "nobody to ask");
        capture.set(true);
        let why = if cfg!(target_os = "linux") { Unavailable::Missing } else { Unavailable::System };
        let next = || changes.recv_timeout(Duration::from_secs(10)).unwrap();
        while next() != Status::Unavailable(why) {}
        assert_eq!(capture.status(), Status::Unavailable(why));
        capture.set(false);
        assert_eq!(next(), Status::Off);
        assert!(!data.path().join("diagnostics").exists(), "nothing was written");
    }
}
