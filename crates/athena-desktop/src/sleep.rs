//! Whether this computer sleeps, from the system's login manager (`org.freedesktop.login1`), told to the paired devices that
//! follow it (see `athena_net::presence`). Taken from Peersus.
//!
//! On a computer "sleeping" means a real suspend: the network is off and nothing answers until it wakes. A screen that goes
//! dark or a session that is idle is NOT it, because the machine still answers. A closed lid is counted as sleeping as well,
//! as Peersus does: nobody is in front of the machine, even when it is docked and does not suspend.
//!
//! The word has to leave BEFORE the machine suspends, or the other devices would see a connection that froze and call this
//! one offline instead of asleep. So a delay lock on sleep is held while this follows: the login manager waits for it to be
//! let go of before it suspends, which is done only once the word was handed over and given a moment to leave. That it
//! arrived is not promised. Where the system bus or the login manager is missing, this gives up quietly and the computer is
//! never said to sleep.
use athena_app::owner::Owner;
use std::{sync::Weak, time::Duration};

/// How long the word is given to leave before the machine may suspend.
const LEAVE: Duration = Duration::from_millis(400);

/// Follow the login manager for as long as `owner` lives, telling it when this computer sleeps and wakes.
pub async fn follow(owner: Weak<Owner>) {
    let mut delay = 1;
    loop {
        if owner.strong_count() == 0 {
            return;
        }
        if let Ok(connection) = zbus::Connection::system().await {
            let said = |asleep: bool| {
                let owner = owner.clone();
                async move {
                    if let Some(owner) = owner.upgrade() {
                        owner.set_asleep(asleep);
                        if asleep && owner.is_running() {
                            tokio::time::sleep(LEAVE).await;
                        }
                    }
                }
            };
            let _ = follow_on(&connection, "org.freedesktop.login1", said).await;
        }
        // A connection that ends is made again, slowly: a bus that restarts must not end the watching for good.
        tokio::time::sleep(Duration::from_secs(delay)).await;
        delay = (delay * 2).min(30);
    }
}

/// A delay lock on sleep: while it is held, the login manager waits before it suspends. Dropping the descriptor lets go of
/// it.
async fn hold_back(manager: &zbus::Proxy<'_>) -> zbus::Result<zbus::OwnedFd> {
    manager
        .call(
            "Inhibit",
            &(
                "sleep",
                "Athena",
                "Telling the paired devices that this computer is going to sleep",
                "delay",
            ),
        )
        .await
}

/// Watch `destination`'s login manager and call `say` with `true` when the machine is about to sleep (or its lid closed) and
/// with `false` when it woke. `say` is awaited before the lock is let go of, so the word is handed over before the machine
/// may suspend.
async fn follow_on<F, Fut>(
    connection: &zbus::Connection,
    destination: &str,
    say: F,
) -> zbus::Result<()>
where
    F: Fn(bool) -> Fut,
    Fut: Future<Output = ()>,
{
    use futures_lite::StreamExt;
    let manager = zbus::Proxy::new(
        connection,
        destination,
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    // Subscribe before reading: a sleep that begins while this starts must not be lost.
    let mut signals = manager.receive_signal("PrepareForSleep").await?;
    let mut lid_changes = manager.receive_property_changed::<bool>("LidClosed").await;
    let mut owners = manager.receive_owner_changed().await?;
    let mut lock = hold_back(&manager).await.ok();
    let mut suspending = manager
        .get_property::<bool>("PreparingForSleep")
        .await
        .unwrap_or(false);
    let mut lid = manager
        .get_property::<bool>("LidClosed")
        .await
        .unwrap_or(false);
    let mut said = suspending || lid;
    say(said).await;
    loop {
        tokio::select! {
            signal = signals.next() => {
                let Some(signal) = signal else { return Ok(()) };
                suspending = signal.body().deserialize()?;
            }
            change = lid_changes.next() => {
                let Some(change) = change else { return Ok(()) };
                lid = change.get().await.unwrap_or(lid);
            }
            _ = owners.next() => return Ok(()),
        }
        let now = suspending || lid;
        if now != said {
            // Told first, and only then is the machine let go to sleep: dropping the lock is what lets it.
            say(now).await;
            said = now;
        }
        if suspending {
            lock = None;
        } else if lock.is_none() {
            // Awake again: held back once more for the next sleep.
            lock = hold_back(&manager).await.ok();
        }
    }
}
