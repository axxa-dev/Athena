//! Whether the desktop asks for dark windows, which the toolkit does not learn on Linux: the freedesktop portal's
//! `org.freedesktop.appearance color-scheme`, read once and then followed by its change signal. Taken from Peersus. No
//! polling; when the portal goes away the answer is unknown until it is back (tried again after 1, 2, 4… up to 30 s).
use tokio::sync::watch;

/// `Some(true)` dark, `Some(false)` light, `None` when the desktop says nothing (the toolkit's own answer is used then).
pub fn watch(executor: &tokio::runtime::Handle) -> watch::Receiver<Option<bool>> {
    let (sender, receiver) = watch::channel(None);
    #[cfg(target_os = "linux")]
    executor.spawn(async move {
        let mut delay = 1;
        loop {
            tokio::select! {
                _ = sender.closed() => break,
                _ = follow(&sender) => {}
            }
            sender.send_replace(None);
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

#[cfg(target_os = "linux")]
async fn follow(sender: &watch::Sender<Option<bool>>) -> zbus::Result<()> {
    use futures_lite::StreamExt;
    use zbus::OwnedVariant;
    let connection = zbus::Connection::session().await?;
    let proxy = zbus::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .await?;
    // Subscribe before reading: a change made while starting is not lost.
    let mut signals = proxy
        .receive_signal_with_args(
            "SettingChanged",
            &[(0, "org.freedesktop.appearance"), (1, "color-scheme")],
        )
        .await?;
    let mut owners = proxy.receive_owner_changed().await?;
    let value: OwnedVariant = proxy
        .call("ReadOne", &("org.freedesktop.appearance", "color-scheme"))
        .await?;
    sender.send_replace(preference(u32::try_from(value).ok()));
    loop {
        tokio::select! {
            signal = signals.next() => {
                let Some(signal) = signal else { return Ok(()) };
                let (namespace, key, value): (String, String, OwnedVariant) = signal.body().deserialize()?;
                if namespace == "org.freedesktop.appearance" && key == "color-scheme" {
                    sender.send_replace(preference(u32::try_from(value).ok()));
                }
            }
            _ = owners.next() => return Ok(()),
        }
    }
}

/// The portal's value: 1 prefers dark, 2 prefers light, anything else is no preference.
#[cfg(any(target_os = "linux", test))]
fn preference(value: Option<u32>) -> Option<bool> {
    match value {
        Some(1) => Some(true),
        Some(2) => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_preference_and_unknown_values_leave_it_to_the_toolkit() {
        assert_eq!(preference(Some(1)), Some(true));
        assert_eq!(preference(Some(2)), Some(false));
        assert_eq!(preference(Some(0)), None);
        assert_eq!(preference(Some(99)), None);
        assert_eq!(preference(None), None);
    }
}
