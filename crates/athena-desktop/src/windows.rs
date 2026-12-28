//! What the service knows of the windows that are open, and how it calls for one of them.
use athena_ui::desktop::Called;
use std::time::Duration;
use tokio::sync::{oneshot, watch};

/// A window is called for, and whoever called hears when one was told.
type Call = (Called, oneshot::Sender<()>);

#[derive(Default)]
pub struct Windows {
    /// How many of them have the keyboard.
    front: watch::Sender<usize>,
    call: watch::Sender<Option<Call>>,
    /// Changes whenever one says that it is there.
    there: watch::Sender<()>,
}

/// One of them has the keyboard, for as long as this is kept.
pub struct InFront<'a>(&'a Windows);

impl Drop for InFront<'_> {
    fn drop(&mut self) {
        self.0.front.send_modify(|count| *count -= 1);
    }
}

impl Windows {
    pub fn in_front(&self) -> InFront<'_> {
        self.front.send_modify(|count| *count += 1);
        self.there.send_replace(());
        InFront(self)
    }

    /// For who waits for a window: it changes when one is opened, or has the keyboard.
    pub fn there(&self) -> watch::Receiver<()> {
        self.there.subscribe()
    }

    /// How many have the keyboard, and when that is another number.
    pub fn front(&self) -> watch::Receiver<usize> {
        self.front.subscribe()
    }

    /// Whether any window follows what it may be called for.
    pub fn any(&self) -> bool {
        self.call.receiver_count() != 0
    }

    /// Calls for a window. Returns whether one was told `within` that time.
    pub async fn call(&self, called: Called, within: Duration) -> bool {
        let (told, hears) = oneshot::channel();
        self.call.send_replace(Some((called, told)));
        // Whoever calls after this one is answered in its place.
        let answered = tokio::time::timeout(within, hears).await.is_ok();
        if !answered {
            self.call.send_replace(None);
        }
        answered
    }

    /// For the connection a window is told everything over.
    pub fn follow(&self) -> Follower<'_> {
        self.there.send_replace(());
        Follower(self, self.call.subscribe())
    }
}

pub struct Follower<'a>(&'a Windows, watch::Receiver<Option<Call>>);

impl Follower<'_> {
    /// Tells the window what it is called for, if it is, with `tell`, which says whether that reached it. If not, the call
    /// is there for another one. Returns what `tell` did.
    pub fn told(&mut self, tell: impl FnOnce(Option<&Called>) -> bool) -> bool {
        self.1.mark_unchanged();
        let mut call = None;
        self.0.call.send_if_modified(|there| {
            call = there.take();
            false
        });
        let reached = tell(call.as_ref().map(|(called, _)| called));
        match call {
            Some((_, told)) if reached => {
                let _ = told.send(());
            }
            Some(call) => {
                self.0.call.send_replace(Some(call));
            }
            None => {}
        }
        reached
    }

    /// Ends when a window is called for.
    pub async fn called(&mut self) {
        // What is followed holds the other end.
        let _ = self.1.changed().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_ui::desktop::Matter;

    const SOON: Duration = Duration::from_millis(50);
    const LATE: Duration = Duration::from_secs(20);

    fn called(leave: &str) -> Called {
        Called {
            matter: Matter::Pairing,
            leave: Some(leave.to_owned()),
        }
    }

    #[tokio::test]
    async fn a_call_reaches_one_window_and_not_one_that_is_gone() {
        let windows = Windows::default();
        assert!(!windows.any());
        assert!(!windows.call(called("nobody"), SOON).await);

        let (mut gone, mut there, mut other) =
            (windows.follow(), windows.follow(), windows.follow());
        assert!(windows.any());
        let heard = async {
            gone.called().await;
            // Its window went away meanwhile.
            assert!(!gone.told(|call| {
                assert_eq!(call, Some(&called("now")));
                false
            }));
            there.called().await;
            assert!(there.told(|call| call == Some(&called("now"))));
            assert!(other.told(|call| call.is_none()));
        };
        let (answered, ()) = tokio::join!(windows.call(called("now"), LATE), heard);
        assert!(answered);
    }

    #[tokio::test]
    async fn a_window_that_opens_later_takes_what_it_was_opened_for() {
        let windows = Windows::default();
        let opens = async {
            tokio::time::sleep(SOON).await;
            assert!(windows.follow().told(|call| call == Some(&called("new"))));
        };
        let (answered, ()) = tokio::join!(windows.call(called("new"), LATE), opens);
        assert!(answered);
        // Nobody is called for twice.
        assert!(windows.follow().told(|call| call.is_none()));
    }

    #[test]
    fn a_window_is_in_front_until_it_says_otherwise_or_ends() {
        let windows = Windows::default();
        let front = windows.front();
        let (one, two) = (windows.in_front(), windows.in_front());
        drop(one);
        assert_eq!(*front.borrow(), 1);
        drop(two);
        assert_eq!(*front.borrow(), 0);
    }
}
