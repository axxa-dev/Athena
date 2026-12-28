//! Work that takes longer than it may.
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

type Now = Option<(Instant, &'static str)>;

struct State {
    now: Now,
    /// The thread waits to be told of work.
    asleep: bool,
    ended: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Watches the work of one thread from another, which sleeps while there is none and, while there is, wakes once in the time
/// that work may take. Dropping it ends that thread.
pub struct Watchdog(Arc<Shared>);

/// Work under way, until it is dropped.
#[must_use = "the work ends where this is dropped"]
pub struct Work {
    shared: Arc<Shared>,
    before: Now,
}

impl Watchdog {
    /// `late` is told, once for each, of work that took longer than `limit`: its name, and how long it took so far. The work
    /// may still end.
    pub fn new(limit: Duration, late: impl Fn(&'static str, Duration) + Send + 'static) -> Self {
        let state = Mutex::new(State { now: None, asleep: false, ended: false });
        let shared = Arc::new(Shared { state, wake: Condvar::new() });
        let watched = Arc::clone(&shared);
        // Without the thread nothing is watched, and nothing else changes.
        let _ = std::thread::Builder::new().name("watchdog".into()).spawn(move || watch(&watched, limit, late));
        Self(shared)
    }

    /// The work `what` begins, and ends when what is returned is dropped. Work within work goes back to the outer one.
    pub fn work(&self, what: &'static str) -> Work {
        let mut state = self.0.state();
        let before = state.now.replace((Instant::now(), what));
        if std::mem::take(&mut state.asleep) {
            self.0.wake.notify_one();
        }
        Work { shared: Arc::clone(&self.0), before }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.0.state().ended = true;
        self.0.wake.notify_one();
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.shared.state().now = self.before;
    }
}

fn watch(shared: &Shared, limit: Duration, late: impl Fn(&'static str, Duration)) {
    // The work already told of.
    let mut told: Now = None;
    let mut state = shared.state();
    while !state.ended {
        state = match state.now.filter(|_| state.now != told) {
            None => {
                state.asleep = true;
                let asleep = |state: &mut State| state.asleep && !state.ended;
                shared.wake.wait_while(state, asleep).unwrap_or_else(PoisonError::into_inner)
            }
            Some((since, what)) => match limit.checked_sub(since.elapsed()) {
                Some(left) if !left.is_zero() => {
                    shared.wake.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0
                }
                _ => {
                    told = state.now;
                    drop(state);
                    late(what, since.elapsed());
                    shared.state()
                }
            },
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    const LIMIT: Duration = Duration::from_millis(60);

    fn watchdog() -> (Watchdog, Receiver<(&'static str, Duration)>) {
        let (told, late) = channel();
        let tell = move |what, age| {
            let _ = told.send((what, age));
        };
        (Watchdog::new(LIMIT, tell), late)
    }

    #[test]
    fn work_that_takes_too_long_is_told_of_once_and_the_next_one_again() {
        let (watchdog, late) = watchdog();
        for what in ["paint", "a key"] {
            let work = watchdog.work(what);
            let (named, age) = late.recv_timeout(LIMIT * 50).unwrap();
            assert!(named == what && age >= LIMIT, "{named} after {age:?}");
            assert!(late.recv_timeout(LIMIT * 3).is_err(), "once is enough");
            drop(work);
        }
    }

    #[test]
    fn short_work_is_never_told_of_however_much_there_is_and_sleep_follows_it() {
        let (watchdog, late) = watchdog();
        let until = Instant::now() + LIMIT * 4;
        while Instant::now() < until {
            let _work = watchdog.work("paint");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(late.recv_timeout(LIMIT * 3).is_err());
        assert!(watchdog.0.state().asleep, "nothing to do, nothing runs");
    }

    #[test]
    fn work_within_work_goes_back_to_the_outer_one() {
        let (watchdog, late) = watchdog();
        let outer = watchdog.work("a key");
        drop(watchdog.work("paint"));
        assert_eq!(late.recv_timeout(LIMIT * 50).unwrap().0, "a key");
        drop(outer);
        assert_eq!(watchdog.0.state().now, None);
    }

    #[test]
    fn its_thread_ends_with_it() {
        let (watchdog, late) = watchdog();
        drop(watchdog);
        // The thread holds the other end: it is closed when the thread has ended.
        assert!(matches!(late.recv_timeout(LIMIT * 50), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)));
    }
}
