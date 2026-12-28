//! What a program of Athena's on a computer keeps of its own run: a bounded trail of what happened, in closed words, and a
//! report when it fails (`incidents`). Until then there is no file and nothing runs.
pub use athena_api::diagnostics::Event;
use athena_api::{
    Sentence,
    diagnostics::{Entry, Report},
};
use athena_app::failures;
use athena_ui::{CrashCapture, Failures};
use incidents::{Capture, Folder, Kind, Program, Status, Watchdog};
use std::{
    collections::VecDeque,
    fmt::Write,
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

/// How long a window may take over one thing before that is a failure.
const PATIENCE: Duration = Duration::from_secs(10);
const LIMIT: usize = 64;

#[derive(Default)]
struct Trail(VecDeque<Entry>);
impl Trail {
    fn add(&mut self, kind: Event, elapsed_ms: u64) {
        if let Some(last) = self.0.back_mut()
            && last.kind == kind
        {
            last.count = last.count.saturating_add(1);
            last.elapsed_ms = elapsed_ms;
            return;
        }
        if self.0.len() == LIMIT {
            self.0.pop_front();
        }
        self.0.push_back(Entry {
            elapsed_ms,
            kind,
            count: 1,
        });
    }
}
struct Session {
    start: Instant,
    trail: Mutex<Trail>,
}
static SESSION: OnceLock<Session> = OnceLock::new();
static CAPTURE: OnceLock<Capture> = OnceLock::new();
static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// What this program calls itself in its reports.
static NAME: OnceLock<&str> = OnceLock::new();
static REQUESTS: AtomicU64 = AtomicU64::new(0);
static REFRESHES: AtomicU64 = AtomicU64::new(0);
fn session() -> &'static Session {
    SESSION.get_or_init(|| Session {
        start: Instant::now(),
        trail: Mutex::default(),
    })
}
pub fn init_tracing() {
    let level = if cfg!(debug_assertions) {
        match std::env::var("ATHENA_LOG").as_deref() {
            Ok("off") => "off",
            Ok("error") => "error",
            Ok("warn") => "warn",
            _ => "debug",
        }
    } else {
        "warn"
    };
    tracing_subscriber::fmt()
        .with_env_filter(format!("off,athena::dev={level}"))
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
}
pub fn record(kind: Event) {
    let s = session();
    let elapsed_ms = s.start.elapsed().as_millis() as u64;
    s.trail
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .add(kind, elapsed_ms);
    if let Some(capture) = CAPTURE.get() {
        capture.note(&line(elapsed_ms, kind, 1));
    }
    match kind {
        Event::RendererFallback
        | Event::RequestFailed
        | Event::CommandFailed
        | Event::NoAnswer
        | Event::ServiceDisconnected => {
            tracing::warn!(target:"athena::dev",elapsed_ms,stage=kind.label())
        }
        #[cfg(debug_assertions)]
        _ => tracing::debug!(target:"athena::dev",elapsed_ms,stage=kind.label()),
        #[cfg(not(debug_assertions))]
        _ => (),
    }
}
pub fn request() {
    REQUESTS.fetch_add(1, Relaxed);
}
pub fn refreshed(start: Instant) {
    REFRESHES.fetch_add(1, Relaxed);
    if start.elapsed().as_millis() > 250 {
        record(Event::SlowRefresh);
    }
}
fn cpu_ms() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        use rustix::time::{ClockId, clock_gettime};
        let t = clock_gettime(ClockId::ProcessCPUTime);
        Some(t.tv_sec as u64 * 1000 + t.tv_nsec as u64 / 1_000_000)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}
pub fn report() -> Report {
    let s = session();
    let trail = s.trail.lock().unwrap_or_else(|e| e.into_inner());
    Report {
        elapsed_ms: s.start.elapsed().as_millis() as u64,
        cpu_ms: cpu_ms(),
        requests: REQUESTS.load(Relaxed),
        refreshes: REFRESHES.load(Relaxed),
        timeline: trail.0.iter().cloned().collect(),
    }
}

fn line(elapsed_ms: u64, kind: Event, count: u32) -> String {
    let label = kind.label();
    if count > 1 {
        format!("+{elapsed_ms} ms  {label} ×{count}")
    } else {
        format!("+{elapsed_ms} ms  {label}")
    }
}

/// What this program did so far, a line for each. It waits for nobody: who failed may be who holds the trail.
fn done() -> Vec<String> {
    let trail = session().trail.try_lock();
    let line = |entry: &Entry| line(entry.elapsed_ms, entry.kind, entry.count);
    trail.map_or_else(|_| Vec::new(), |trail| trail.0.iter().map(line).collect())
}

/// The same for a report of its failure, which comes last.
fn trail(out: &mut String) {
    for line in done() {
        let _ = writeln!(out, "{line}");
    }
    let _ = writeln!(out, "+{} ms  this", session().start.elapsed().as_millis());
}

fn program() -> Program {
    Program {
        name: NAME.get().unwrap_or(&"athena"),
        version: env!("CARGO_PKG_VERSION"),
    }
}

/// From now on this program, `name` in its reports, keeps its failures in the state folder `home`.
pub fn install(home: &Path, name: &'static str) {
    let _ = NAME.set(name);
    record(Event::Started);
    if let Err(error) = incidents::leave_no_core() {
        tracing::warn!("the system may write this program's memory to the disk: {error}");
    }
    // What a panic says may hold anything, and the log is kept.
    std::panic::set_hook(Box::new(move |panic| {
        eprintln!("{name}: a panic at {}", incidents::said(panic));
    }));
    incidents::watch_panics(program(), Folder::of(home), trail);
    let changed = |status| {
        if status == Status::Watching
            && let Some(capture) = CAPTURE.get()
        {
            done().iter().for_each(|line| capture.note(line));
        }
        if let Some(changed) = CHANGED.get() {
            changed();
        }
    };
    let helper = incidents::beside(failures::HELPER);
    let _ = CAPTURE.set(Capture::new(helper, name, Folder::of(home), changed));
}

/// `changed` is told when the watching of this program for crashes stands otherwise.
pub fn follow(changed: impl Fn() + Send + Sync + 'static) {
    let _ = CHANGED.set(Box::new(changed));
}

/// Has this program watched for crashes, or not. Saying the same again changes nothing.
pub fn capture(on: bool) {
    static WANTED: AtomicBool = AtomicBool::new(false);
    let Some(capture) = CAPTURE.get() else { return };
    if WANTED.swap(on, Relaxed) != on {
        record(if on {
            Event::CaptureOn
        } else {
            Event::CaptureOff
        });
        capture.set(on);
    }
}

/// How the watching for crashes of this program stands.
pub fn captured() -> Status {
    CAPTURE.get().map(Capture::status).unwrap_or_default()
}

/// Watches the one thread of a window: when that takes too long over something, a report says over what. `None` for a
/// program that keeps none.
pub fn watchdog(home: &Path) -> Option<Arc<Watchdog>> {
    NAME.get()?;
    let folder = Folder::of(home);
    Some(Arc::new(Watchdog::new(PATIENCE, move |what, age| {
        record(Event::NoAnswer);
        let what = format!("{what}, for {} s", age.as_secs());
        // Who watches for crashes can say where every thread is.
        if let Some(capture) = CAPTURE.get() {
            capture.note(&what);
            if capture.dump() {
                return;
            }
        }
        let mut text = format!("{what}\n\n");
        trail(&mut text);
        let _ = folder.write(Kind::Hang, &program(), &text);
    })))
}

/// What was kept of the failures of Athena's programs in the state folder `home`. `service` is whether they are watched for
/// crashes, and how that stands for the service, while it answers.
pub fn failures(home: &Path, service: Option<(bool, Status)>) -> Failures {
    let folder = Folder::of(home);
    let state = |(name, status): (&str, _)| (failures::program(name), failures::state(status));
    let capture = |(on, status)| CrashCapture {
        on,
        programs: std::iter::once(("athena-daemon", status))
            .chain(NAME.get().map(|name| (*name, captured())))
            .map(state)
            .collect(),
    };
    Failures {
        rows: athena_view::failure_rows(&folder),
        folder: Some(folder.path().display().to_string()),
        capture: service.filter(|_| cfg!(target_os = "linux")).map(capture),
        endings: Vec::new(),
    }
}

/// The text of the report `name` in the state folder `home`.
pub fn text(home: &Path, name: &str) -> Result<String, Sentence> {
    Folder::of(home).read(name).map_err(Sentence::quoted)
}

/// Lets go of every report in the state folder `home`.
pub fn forget(home: &Path) -> Result<(), Sentence> {
    Folder::of(home).delete().map_err(Sentence::quoted)?;
    record(Event::ReportsDeleted);
    Ok(())
}

#[test]
fn trail_coalesces_adjacent_events_and_evicts_oldest() {
    let mut t = Trail::default();
    for n in 0..80 {
        t.add(
            if n % 2 == 0 {
                Event::HostStarted
            } else {
                Event::HostStopped
            },
            n,
        );
    }
    t.add(Event::HostStopped, 91);
    assert_eq!(t.0.front().unwrap().elapsed_ms, 16);
    assert_eq!(t.0.back().unwrap().count, 2);
    assert_eq!(t.0.back().unwrap().elapsed_ms, 91);
}
#[test]
fn a_report_says_what_was_done_and_waits_for_nobody() {
    record(Event::HostStarted);
    let mut said = String::new();
    trail(&mut said);
    assert!(said.contains("Host enabled") && said.trim_end().ends_with("this"));
    let _held = session().trail.lock().unwrap();
    let mut alone = String::new();
    trail(&mut alone);
    assert_eq!(alone.lines().count(), 1);
}
