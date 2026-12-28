//! Whether a paired device is there and awake, over the network ([`ALPN_PRESENCE`]); see `athena_api::presence` for what
//! travels.
//!
//! A host serves it ([`serve_connection`]) to a caller it has granted something to: the word for asleep or awake at once,
//! again at every change and every beat, for as long as the caller stays and keeps a grant. A device that shows its paired
//! devices [`follow`]s each one: it hears the words until the connection ends or falls silent.
use crate::{Permissions, principal_of};
use athena_api::{
    ALPN_PRESENCE, close,
    presence::{BEAT, SILENCE, read as read_word, word},
};
use athena_api::{says, sentence};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{Connection, ConnectionError},
};
use std::time::Duration;
use tokio::sync::watch;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);

/// Why following a device ended.
#[derive(Debug, PartialEq, Eq)]
pub enum PresenceError {
    /// The device does not let this one know: nothing is granted to it there, or no longer.
    Refused,
    Unreachable(String),
    /// The device was reached and then went away: the connection ended or fell silent.
    Lost,
    /// The device is there and sleeps: it was left alone, to be asked again later (see `athena_api::presence`).
    Asleep,
}
says!(PresenceError {
    Self::Refused => sentence!("the device does not let this one see it"),
    Self::Unreachable(reason) => sentence!("the device could not be reached: {reason}", reason = reason),
    Self::Lost => sentence!("the device went away"),
    Self::Asleep => sentence!("the device sleeps"),
});

/// Serve one accepted presence connection: say whether this device sleeps, as `asleep` says, until the caller leaves, its
/// grants end, or the host stops.
pub async fn serve_connection(
    connection: Connection,
    permissions: Permissions,
    mut asleep: watch::Receiver<bool>,
) {
    let principal = principal_of(&connection);
    if permissions.granted(&principal).is_empty() {
        connection.close(close::REFUSED.into(), b"not authorized");
        return;
    }
    let Ok(Ok(mut tx)) = tokio::time::timeout(BEAT, connection.open_uni()).await else {
        connection.close(close::PROTOCOL.into(), b"no stream");
        return;
    };
    let mut changes = permissions.subscribe();
    loop {
        // Asked at every word: a grant that ran out by itself changes nothing that is watched.
        if permissions.granted(&principal).is_empty() {
            connection.close(close::REVOKED.into(), b"revoked");
            return;
        }
        let sleeps = *asleep.borrow_and_update();
        if tx.write_all(&[word(sleeps)]).await.is_err() {
            return;
        }
        // A device that sleeps says so once: no beat, which would wake it every time.
        let beat = async {
            if sleeps {
                std::future::pending().await
            } else {
                tokio::time::sleep(BEAT).await
            }
        };
        tokio::select! {
            () = beat => {}
            changed = asleep.changed() => {
                // The host is stopping.
                if changed.is_err() {
                    return;
                }
            }
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            _ = connection.closed() => return,
        }
    }
}

/// Follow the device at `peer`: `said` is told `true` when it sleeps and `false` when it is awake, each time it says so, until
/// the device goes away or says it sleeps (the error says which). Never returns `Ok`: a device is followed for as long as
/// it is there and awake.
pub async fn follow(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    mut said: impl FnMut(bool),
) -> PresenceError {
    let connection =
        match tokio::time::timeout(CONNECT_TIMEOUT, endpoint.connect(peer, ALPN_PRESENCE)).await {
            Ok(Ok(connection)) => connection,
            Ok(Err(error)) => return PresenceError::Unreachable(error.to_string()),
            Err(_) => return PresenceError::Unreachable("no answer in time".into()),
        };
    let heard = async {
        let mut rx = match tokio::time::timeout(SILENCE, connection.accept_uni()).await {
            Ok(Ok(rx)) => rx,
            _ => return false,
        };
        loop {
            let mut byte = [0u8; 1];
            match tokio::time::timeout(SILENCE, rx.read_exact(&mut byte)).await {
                Ok(Ok(())) => {
                    if let Some(asleep) = read_word(byte[0]) {
                        said(asleep);
                        // A device that sleeps is left alone (see `athena_api::presence`).
                        if asleep {
                            return true;
                        }
                    }
                }
                // Silent for too long while awake, or the stream ended: either way the device is gone.
                _ => return false,
            }
        }
    };
    if heard.await {
        connection.close(0u32.into(), b"done");
        return PresenceError::Asleep;
    }
    let error = match connection.close_reason() {
        Some(ConnectionError::ApplicationClosed(closed))
            if [close::REFUSED, close::REVOKED]
                .contains(&(u64::from(closed.error_code) as u32)) =>
        {
            PresenceError::Refused
        }
        _ => PresenceError::Lost,
    };
    connection.close(0u32.into(), b"done");
    error
}
