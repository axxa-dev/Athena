//! Bounded per-process event trail. No worker, timer, backtrace or memory dump.
pub use athena_api::diagnostics::Event;
use athena_api::diagnostics::{Entry, Report};
use std::{
    collections::VecDeque,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Instant,
};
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
    match kind {
        Event::RendererFallback
        | Event::RequestFailed
        | Event::CommandFailed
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

/// One latest completed session and one latest incident per executable.
/// Write only at shutdown or panic, never in the render or IPC hot path.
pub struct Log {
    home: PathBuf,
    role: &'static str,
}
pub fn install(home: &Path, role: &'static str) -> Log {
    let log = Log {
        home: home.to_owned(),
        role,
    };
    record(Event::Started);
    let folder = log.home.clone();
    std::panic::set_hook(Box::new(move |_| {
        // Do not wait on a lock that may already be held by the panicking thread.
        let _ = save(&folder, role, Event::Panic);
        eprintln!("{role}: panic; local diagnostic capture attempted");
    }));
    log
}
fn save(home: &Path, role: &str, last: Event) -> std::io::Result<()> {
    let s = session();
    let mut file = tempfile::NamedTempFile::new_in(home)?;
    writeln!(
        file,
        "{role} {} · CPU ms {:?} · IPC {} · refreshes {}",
        env!("CARGO_PKG_VERSION"),
        cpu_ms(),
        REQUESTS.load(Relaxed),
        REFRESHES.load(Relaxed)
    )?;
    if let Ok(trail) = s.trail.try_lock() {
        for entry in &trail.0 {
            writeln!(
                file,
                "{} ms · {} ×{}",
                entry.elapsed_ms,
                entry.kind.label(),
                entry.count
            )?;
        }
    }
    writeln!(
        file,
        "{} ms · {}",
        s.start.elapsed().as_millis(),
        last.label()
    )?;
    let suffix = if last == Event::Panic {
        "incident"
    } else {
        "session"
    };
    file.persist(home.join(format!("{role}-{suffix}.log")))?;
    Ok(())
}
impl Drop for Log {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = save(&self.home, self.role, Event::Stopped);
        }
    }
}
#[test]
fn incident_and_normal_shutdown_have_separate_bounded_reports() {
    let dir = tempfile::tempdir().unwrap();
    for event in [Event::Panic, Event::Stopped, Event::Stopped] {
        save(dir.path(), "window", event).unwrap();
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    for name in ["window-incident.log", "window-session.log"] {
        let contents = std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert!(contents.lines().count() <= LIMIT + 2);
        assert!(!contents.contains(dir.path().to_str().unwrap()));
    }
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
