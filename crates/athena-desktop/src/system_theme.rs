//! What the desktop asks of its windows and the toolkit does not learn on Linux: whether they move less. The freedesktop portal is asked once and then followed by its change signal. Taken from Peersus. No polling; when
//! the portal goes away the answer is unknown until it is back (tried again after 1, 2, 4… up to 30 s).
use tokio::sync::watch;

/// What the desktop asks for, as far as it says anything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wishes {
    /// Nothing that only looks nice moves.
    pub still: bool,
}

pub fn watch(executor: &tokio::runtime::Handle) -> watch::Receiver<Wishes> {
    let (sender, receiver) = watch::channel(Wishes::default());
    #[cfg(target_os = "linux")]
    executor.spawn(async move {
        let mut delay = 1;
        loop {
            tokio::select! {
                _ = sender.closed() => break,
                _ = follow(&sender) => {}
            }
            sender.send_replace(Wishes::default());
            tokio::select! {
                _ = sender.closed() => break,
                _ = tokio::time::sleep(std::time::Duration::from_secs(delay)) => {}
            }
            delay = (delay * 2).min(30);
        }
    });
    #[cfg(not(target_os = "linux"))]
    let _ = (executor, sender);
    receiver
}

/// Every setting that says something of it. GNOME had the last one before there was one for all desktops.
#[cfg(target_os = "linux")]
const ASKED: [(&str, &str); 2] = [
    ("org.freedesktop.appearance", "reduced-motion"),
    ("org.gnome.desktop.interface", "enable-animations"),
];

#[cfg(target_os = "linux")]
async fn follow(sender: &watch::Sender<Wishes>) -> zbus::Result<()> {
    use futures_lite::{StreamExt, stream};
    use zbus::OwnedVariant;
    let number = |value: OwnedVariant| match bool::try_from(&*value) {
        Ok(is) => Some(u32::from(is)),
        Err(_) => u32::try_from(&*value).ok(),
    };
    let connection = zbus::Connection::session().await?;
    let proxy = zbus::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .await?;
    // Subscribe before reading: a change made while starting is not lost.
    let mut changes = stream::empty().boxed();
    for (namespace, key) in ASKED {
        let one = proxy
            .receive_signal_with_args("SettingChanged", &[(0, namespace), (1, key)])
            .await?;
        changes = changes.or(one).boxed();
    }
    let mut owners = proxy.receive_owner_changed().await?;
    let mut said = [None; ASKED.len()];
    for (said, asked) in said.iter_mut().zip(ASKED) {
        *said = match proxy.call("ReadOne", &asked).await {
            Ok(value) => number(value),
            // This desktop has no such setting, or no portal: whoever takes its place is heard of.
            Err(zbus::Error::MethodError(..)) => None,
            Err(why) => return Err(why),
        };
    }
    // Also when it asks for nothing: a window that opens waits for the answer.
    sender.send_replace(wishes(said));
    loop {
        tokio::select! {
            change = changes.next() => {
                let Some(change) = change else { return Ok(()) };
                let (namespace, key, value): (String, String, OwnedVariant) = change.body().deserialize()?;
                if let Some(at) = ASKED.iter().position(|one| *one == (&*namespace, &*key)) {
                    said[at] = number(value);
                    let now = wishes(said);
                    sender.send_if_modified(|told| std::mem::replace(told, now) != now);
                }
            }
            _ = owners.next() => return Ok(()),
        }
    }
}

/// From what the settings say, in their order. Motion: 1 asks for less. Animations: 0 turns them off.
#[cfg(any(target_os = "linux", test))]
fn wishes([motion, animations]: [Option<u32>; 2]) -> Wishes {
    Wishes {
        still: motion == Some(1) || animations == Some(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_setting_for_less_motion_is_enough_and_silence_is_not() {
        let still = |motion, animations| wishes([motion, animations]).still;
        assert!(still(Some(1), Some(1)) && still(Some(0), Some(0)) && still(None, Some(0)));
        assert!(!still(Some(0), Some(1)) && !still(None, None) && !still(Some(2), None));
    }
}
