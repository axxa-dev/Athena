//! Whether the system held this process still while its host was meant to run.
//!
//! Some phones stop a process outright while they are idle: their maker's battery manager freezes it, also one whose
//! service Android itself would leave alone, and also one Android was told not to restrict. Nothing in the process runs
//! meanwhile, so nothing can say so at the time. It shows afterwards, as a clock that jumped: a beat due every [`BEAT`]
//! that comes much later.
//!
//! The clock is the one that stops while the phone itself sleeps. A sleeping phone is woken by a packet for the host, so
//! its sleep is not a stop and is not counted; what is counted is time the phone was awake and this process was not. A
//! stop is therefore at least as long as what is said here, and often longer.
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// How often the clock is looked at.
const BEAT: Duration = Duration::from_secs(10);
/// A beat this late was not a busy moment: the process did not run.
const HELD: Duration = Duration::from_secs(60);

/// What was seen since this process started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// How many times the process was stopped.
    pub times: u32,
    /// The longest stop, as far as the clock tells.
    pub longest: Duration,
}

/// The stops seen, for whoever shows them.
#[derive(Debug, Default)]
pub struct Still(Mutex<Option<Held>>);

impl Still {
    /// What was seen, if anything was.
    pub fn seen(&self) -> Option<Held> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A beat came `gap` after the one before it. How long the process stood still, when it did; it is counted.
    fn beat(&self, gap: Duration) -> Option<Duration> {
        let lost = lost(gap)?;
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let held = seen.get_or_insert_with(Held::default);
        held.times = held.times.saturating_add(1);
        held.longest = held.longest.max(lost);
        Some(lost)
    }
}

/// What a `gap` between two beats says was lost: nothing while it is a late timer, the time beyond the beat once it is
/// a stop.
fn lost(gap: Duration) -> Option<Duration> {
    (gap >= HELD).then(|| gap.saturating_sub(BEAT))
}

/// Look at the clock for as long as this is polled, which is as long as the host runs.
pub async fn watch(still: Arc<Still>) {
    let mut last = Instant::now();
    loop {
        tokio::time::sleep(BEAT).await;
        let now = Instant::now();
        if let Some(lost) = still.beat(now.duration_since(last)) {
            tracing::warn!(
                "the system held Athena still for at least {} s: nothing reached this device then",
                lost.as_secs()
            );
        }
        last = now;
    }
}

#[cfg(test)]
mod tests {
    use super::{BEAT, Duration, Held, Still, lost};

    #[test]
    fn a_late_timer_is_not_a_stop_and_a_stop_is_what_went_beyond_the_beat() {
        assert_eq!(lost(BEAT), None);
        assert_eq!(lost(Duration::from_secs(59)), None);
        assert_eq!(lost(Duration::from_secs(60)), Some(Duration::from_secs(50)));
        assert_eq!(
            lost(Duration::from_secs(310)),
            Some(Duration::from_secs(300))
        );
    }

    #[test]
    fn stops_are_counted_and_the_longest_is_kept() {
        let still = Still::default();
        assert_eq!(still.seen(), None);
        assert_eq!(still.beat(Duration::from_secs(11)), None);
        assert_eq!(still.seen(), None);
        assert_eq!(
            still.beat(Duration::from_secs(250)),
            Some(Duration::from_secs(240))
        );
        assert_eq!(
            still.beat(Duration::from_secs(70)),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            still.seen(),
            Some(Held {
                times: 2,
                longest: Duration::from_secs(240)
            })
        );
    }
}
