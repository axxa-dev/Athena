//! Tells the person that a device asks to pair with this phone, in the phone's notifications, while no window of Athena is in
//! front of them.
use crate::{java::HostService, phones, shared_owner, words};
use athena_ui::desktop::{Called, Matter};
use athena_view::announce::{Place, Step, asked};
use std::{
    path::Path,
    sync::{
        LazyLock, Once,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tokio::sync::watch;

static FRONT: LazyLock<watch::Sender<bool>> = LazyLock::new(Default::default);

/// Whether the person has the window before them.
pub(crate) fn in_front(front: bool) {
    FRONT.send_replace(front);
}

/// The person pressed what they were told, and no window has shown it yet.
static PRESSED: AtomicBool = AtomicBool::new(false);

/// They pressed it: the window goes to who asks.
pub(crate) fn pressed(directory: &Path) {
    PRESSED.store(true, Ordering::Release);
    if let Ok(owner) = shared_owner(directory) {
        owner.permissions().touch();
    }
}

/// What the window is called for, once.
pub(crate) fn called() -> Option<Called> {
    PRESSED.swap(false, Ordering::AcqRel).then_some(Called {
        matter: Matter::Pairing,
        leave: None,
    })
}

/// Has `host` say it from now on, for the life of the process.
pub(crate) fn follow(directory: &Path, host: HostService) {
    static FOLLOWED: Once = Once::new();
    let Ok(owner) = shared_owner(directory) else {
        return;
    };
    let work = async move {
        let (mut changes, mut front) = (owner.permissions().subscribe(), FRONT.subscribe());
        let mut place = Place::passing();
        loop {
            changes.mark_unchanged();
            let seen = *front.borrow_and_update();
            let (note, now) = (asked(owner.permissions()), Instant::now());
            let mut waits = None;
            match (place.step(note.as_ref(), seen, now), note) {
                (Step::Say, Some(note)) => {
                    let words = words(owner.home(), None);
                    let (title, text) = (note.title.said_in(words), note.text.said_in(words));
                    host.tell(Some([&title, &text]));
                    place.said(note, Some(0), now);
                }
                (Step::Close, _) => {
                    host.tell(None);
                    place.shown = None;
                }
                (Step::Wait(until), _) => waits = Some(until),
                _ => {}
            }
            tokio::select! {
                changed = changes.changed() => if changed.is_err() { return },
                _ = front.changed() => {}
                () = tokio::time::sleep_until(waits.unwrap_or(now).into()), if waits.is_some() => {}
            }
        }
    };
    FOLLOWED.call_once(|| {
        phones::runtime().spawn(work);
    });
}
