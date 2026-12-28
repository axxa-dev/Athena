//! The run that lends the terminal to other applications (`athena-desktop --lend`): how the service keeps it, and what it
//! does here. What it shows is `athena_ui::native::lend`.
//!
//! It is there while the person has that on, and no longer than the service. The service has the other end of its
//! standard input and says a word in a line there. Once that ends, because the switch was turned off or the service is
//! gone, so does the run, and with it every terminal another application shows. What it says of itself is one line on
//! its standard output: why it cannot lend.
//!
//! An application that was paired starts this program when it wants a terminal and nobody lends one ([`called`]).
use crate::{desktop_theme, ipc, remote, remote::Remote};
use athena_api::{Sentence, sentence};
use athena_app::settings::Settings;
use athena_ui::{
    desktop::Lending,
    native::{Lends, Told},
};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// The setting that has it on.
pub(crate) const SETTING: &str = "lend";
/// Show your window.
const SHOW: &str = "show";
/// The person chose other colours, sizes or letters.
const LOOK: &str = "look";
/// How long a run that was told to end has for it.
const END: Duration = Duration::from_secs(3);
/// How long an application that had this program started may take to ask, which is as long as it waits itself.
const ASKS: Duration = Duration::from_secs(10);

/// Keeps one run there while it is wanted.
pub struct Keeper {
    /// The program, and what it is started with.
    run: (PathBuf, Vec<String>),
    changed: Box<dyn Fn() + Send + Sync>,
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    wanted: bool,
    /// The run that is there, and what it hears; nothing once it was told to end.
    run: Option<Option<ChildStdin>>,
    failed: Option<Sentence>,
}

impl Keeper {
    /// `run` is started with these words, and `changed` is called when it ended.
    pub fn new(
        run: PathBuf,
        words: Vec<String>,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            run: (run, words),
            changed: Box::new(changed),
            kept: Default::default(),
        })
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Has a run there, or none.
    pub fn set(self: &Arc<Self>, wanted: bool) {
        let mut kept = self.kept();
        kept.wanted = wanted;
        kept.failed = None;
        match &mut kept.run {
            // One that was told to end still has the door: the next one begins once it is gone.
            Some(hears) if !wanted => *hears = None,
            None if wanted => self.start(&mut kept),
            _ => {}
        }
    }

    pub fn state(&self) -> Lending {
        let kept = self.kept();
        Lending {
            on: kept.wanted,
            failed: kept.failed.clone(),
        }
    }

    /// Shows its window, where the person pairs applications. A run that ended by itself is started for it.
    pub fn show(self: &Arc<Self>) -> Result<(), Sentence> {
        let mut kept = self.kept();
        if kept.wanted && kept.run.is_none() {
            kept.failed = None;
            self.start(&mut kept);
        }
        if tell(&mut kept, SHOW) {
            return Ok(());
        }
        let why = kept.failed.clone();
        Err(why.unwrap_or_else(|| sentence!("The terminal is not lent now.")))
    }

    /// Says that things look different now.
    pub fn look(&self) {
        tell(&mut self.kept(), LOOK);
    }

    /// Ends the run and waits until it is gone, so that the next service can start one of its own.
    pub fn end(self: &Arc<Self>) {
        self.set(false);
        let until = Instant::now() + END + Duration::from_secs(1);
        while self.kept().run.is_some() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn start(self: &Arc<Self>, kept: &mut Kept) {
        let (program, words) = &self.run;
        let mut command = Command::new(program);
        command
            .args(words)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let spawned = incidents::as_before(|| command.spawn());
        let mut run = match spawned {
            Ok(run) => run,
            Err(why) => {
                kept.failed = Some(sentence!(
                    "{program} could not be started: {reason}",
                    program = program.display().to_string(),
                    reason = why
                ));
                return;
            }
        };
        kept.run = Some(run.stdin.take());
        let keeper = Arc::downgrade(self);
        std::thread::spawn(move || {
            let mut said = String::new();
            if let Some(says) = run.stdout.take() {
                let _ = says.take(4096).read_to_string(&mut said);
            }
            let _ = run.wait();
            if let Some(keeper) = keeper.upgrade() {
                keeper.ended(said.trim());
            }
        });
    }

    fn ended(self: &Arc<Self>, said: &str) {
        let mut kept = self.kept();
        let told_to = matches!(kept.run.take(), Some(None));
        if kept.wanted && told_to {
            self.start(&mut kept);
        } else if kept.wanted {
            kept.failed = Some(match serde_json::from_str(said) {
                Ok(why) => why,
                Err(_) if said.is_empty() => {
                    sentence!("What lends the terminal ended by itself.")
                }
                Err(_) => Sentence::quoted(said),
            });
        }
        drop(kept);
        (self.changed)();
    }
}

/// Says why it cannot lend, as the run that does so says it: in a line, for the service to say it in the person's language.
pub fn cannot(why: &Sentence) {
    println!("{}", serde_json::to_string(why).unwrap_or_default());
}

/// Says a word to the run that is there. Returns whether there is one that can hear it.
fn tell(kept: &mut Kept, word: &str) -> bool {
    let hears = kept.run.as_mut().and_then(Option::as_mut);
    hears.is_some_and(|hears| writeln!(hears, "{word}").is_ok())
}

/// Another application wants a terminal and found nobody who lends one: has the service there, which does so while the
/// person has that on. What is wanted is asked of the run that lends, and nothing is shown before that.
pub fn called(home: &Path) -> Result<(), Sentence> {
    if !Settings::open(home)?.flag(SETTING, false) {
        return Err(sentence!("The terminal is not lent."));
    }
    // As an open window does, this keeps the service from ending before anybody could ask.
    let _lease = ipc::window_lease(home)?;
    remote::ensure(home)?;
    std::thread::sleep(ASKS);
    Ok(())
}

/// Lends the terminal, until the standard input ends. `home` is the state folder of a service that runs.
pub fn run(home: &Path, runtime: &tokio::runtime::Runtime) -> Result<(), Sentence> {
    // It is no window of Athena's: whoever looks for one by its name, as an installation does, is not to find this.
    let _ = std::fs::write("/proc/self/comm", "athena-lend");
    let remote = Remote::of_service(home, desktop_theme(runtime), runtime.handle().clone());
    let service = remote.clone();
    let listen = move |told: Told| {
        for word in std::io::stdin().lines().map_while(Result::ok) {
            match word.as_str() {
                SHOW => told.show(),
                LOOK => {
                    service.reload();
                    told.look();
                }
                _ => {}
            }
        }
        told.end();
        // One that does not end by then never will, and the next one waits for it.
        std::thread::sleep(END);
        std::process::exit(1);
    };
    let (mut lease, windows) = (None, home.to_owned());
    athena_ui::native::lend(Lends {
        backend: Arc::new(remote),
        keep: home.join("applications"),
        listen: Box::new(listen),
        // As an open window does, a terminal in another application keeps the service from ending with the last one.
        open: Box::new(move |open| {
            let next = open.then(|| ipc::window_lease(&windows).ok()).flatten();
            drop(std::mem::replace(&mut lease, next));
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Keeps a shell that runs `script` in `place`, and counts how often it is said that it ended.
    fn keeper(place: &Path, script: &str) -> (Arc<Keeper>, Arc<AtomicUsize>) {
        let ended = Arc::new(AtomicUsize::new(0));
        let counts = ended.clone();
        let words = vec!["-c".into(), format!("cd '{}'\n{script}", place.display())];
        let keeper = Keeper::new("/bin/sh".into(), words, move || {
            counts.fetch_add(1, Ordering::Relaxed);
        });
        (keeper, ended)
    }

    #[track_caller]
    fn until(mut it_is: impl FnMut() -> bool) {
        let late = Instant::now() + Duration::from_secs(20);
        while !it_is() {
            assert!(Instant::now() < late, "it never came");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_run_is_there_while_it_is_wanted_and_the_next_begins_once_it_is_gone() {
        let place = tempfile::tempdir().unwrap();
        let script = "echo begins >> log; while read word; do echo $word >> log; done; sleep 0.2; echo ends >> log";
        let (keeper, _) = keeper(place.path(), script);
        let log = || std::fs::read_to_string(place.path().join("log")).unwrap_or_default();
        assert!(keeper.show().is_err() && !keeper.state().on);
        keeper.set(true);
        keeper.show().unwrap();
        keeper.look();
        // Off and on again, faster than the first one ends.
        keeper.set(false);
        keeper.set(true);
        let first = "begins\nshow\nlook\nends\n";
        until(|| log() == format!("{first}begins\n"));
        assert_eq!(keeper.state().failed, None);
        keeper.end();
        assert_eq!(log(), format!("{first}begins\nends\n"));
    }

    #[test]
    fn why_nothing_is_lent_is_said_until_it_is_tried_again() {
        let place = tempfile::tempdir().unwrap();
        let script =
            r#"[ -e free ] && exec cat > heard; echo '{"text":"The door is taken."}'; exit 1"#;
        let (keeper, ended) = keeper(place.path(), script);
        keeper.set(true);
        until(|| ended.load(Ordering::Relaxed) == 1);
        let state = keeper.state();
        assert!(state.on);
        assert_eq!(state.failed, Some(sentence!("The door is taken.")));
        std::fs::write(place.path().join("free"), "").unwrap();
        keeper.show().unwrap();
        assert_eq!(keeper.state().failed, None);
        let heard = || std::fs::read_to_string(place.path().join("heard")).unwrap_or_default();
        until(|| heard() == "show\n");
        keeper.end();
    }
}
