//! What the system itself keeps of a program that a signal ends: many a Linux writes its whole memory to the disk, with the
//! keys in it and whatever a person had open, and its arguments and environment to its journal. No report here is worth more
//! than those.
use std::io;
#[cfg(target_os = "linux")]
use {
    rustix::process::{Resource, Rlimit, getrlimit, setrlimit},
    std::sync::{Mutex, PoisonError},
};

/// The most of its memory that may be written. A system that hands it to a program of its own does so whatever the limit is,
/// and that one writes down the arguments and the environment; but for a limit of one byte the kernel starts none.
#[cfg(target_os = "linux")]
const NONE: u64 = 1;

/// The limit this program was started with, once it has another.
#[cfg(target_os = "linux")]
static BEFORE: Mutex<Option<Rlimit>> = Mutex::new(None);

/// The limit under which nothing is written. It cannot be more than the one that only an administrator raises.
#[cfg(target_os = "linux")]
fn without(limit: Rlimit) -> Rlimit {
    Rlimit { current: Some(limit.maximum.map_or(NONE, |most| most.min(NONE))), ..limit }
}

/// Has the system not write the memory of this program to the disk, however it ends. Called first, before there is a secret
/// in it. What it starts is treated the same, but for what is started [as before](as_before).
///
/// # Errors
/// When the system does not do it.
pub fn leave_no_core() -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        let mut before = BEFORE.lock().unwrap_or_else(PoisonError::into_inner);
        let now = getrlimit(Resource::Core);
        setrlimit(Resource::Core, without(now))?;
        before.get_or_insert(now);
    }
    Ok(())
}

/// Starts a program that is treated as this one was before [`leave_no_core`]: one of the person's own, as their shell, or one
/// that sees to itself. `start` does nothing else, and has started it when it returns.
pub fn as_before<T>(start: impl FnOnce() -> T) -> T {
    #[cfg(target_os = "linux")]
    let _held = {
        // One at a time: the limit is the whole program's.
        let before = BEFORE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(before) = *before {
            let _ = setrlimit(Resource::Core, before);
        }
        Lowered(before)
    };
    start()
}

/// Lowers the limit again when it goes.
#[cfg(target_os = "linux")]
struct Lowered<'a>(std::sync::MutexGuard<'a, Option<Rlimit>>);

#[cfg(target_os = "linux")]
impl Drop for Lowered<'_> {
    fn drop(&mut self) {
        if let Some(before) = *self.0 {
            let _ = setrlimit(Resource::Core, without(before));
        }
    }
}
