//! Who a device says it is, changed from a device it lets in ([`ALPN_CARD`]): one [`Change`], one [`Changed`].
//!
//! The name and the picture are the device's own. Another device does not keep its own idea of them: it asks, and what it
//! shows afterwards is what the device answered. So the device has to be there, and has to let the caller in: the same
//! test as for what it offers (`control.rs`), made before a byte of a picture is read. Whoever may use a phone's ADB or
//! run commands on a computer can do far more there than name it.
use crate::{
    Permissions,
    control::{CONNECT_TIMEOUT, STEP, read_frame, write_frame},
    permissions::OwnChange,
    principal_of,
};
use athena_api::{
    ALPN_CARD, Card,
    card::{Change, Changed, KEPT_BYTES},
    close,
};
use athena_api::{says, sentence};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{Connection, ConnectionError},
};

#[derive(Debug, PartialEq, Eq)]
pub enum ChangeError {
    /// The device answered and closed the connection: it does not let this one in.
    Refused,
    Unreachable(String),
    /// Reached, and it keeps its name and picture to itself, or could not keep the new one.
    Unavailable,
    Protocol,
    /// Its Athena does not know this protocol: it was reached, and the handshake found nothing in common.
    Older,
    /// The picture is not [`KEPT_BYTES`] of pixels, or the name is not one a device can have.
    Invalid,
}
says!(ChangeError {
    Self::Refused => sentence!("it does not let this device in: pair with it first"),
    Self::Unreachable(reason) => sentence!("it could not be reached: {reason}", reason = reason),
    Self::Unavailable => sentence!("it did not take the change"),
    Self::Protocol => sentence!("it sent something this version does not understand"),
    Self::Older => sentence!("its Athena is older than this one: update it there, then its name and picture can be changed from here"),
    Self::Invalid => sentence!("that is not a name or a picture a device can have"),
});

/// Answer one [`Change`] on `connection`.
pub async fn serve_connection(connection: Connection, permissions: Permissions) {
    let principal = principal_of(&connection);
    let refuse = |code: u32, why: &'static [u8]| connection.close(code.into(), why);
    let asked = tokio::time::timeout(STEP, async {
        let (tx, mut rx) = connection.accept_bi().await.ok()?;
        let change: Change = read_frame(&mut rx).await.ok()?;
        Some((tx, rx, change))
    })
    .await;
    let Ok(Some((mut tx, mut rx, change))) = asked else {
        return refuse(close::PROTOCOL, b"bad request");
    };
    if permissions.granted(&principal).is_empty() {
        return refuse(close::REFUSED, b"not authorized");
    }
    let change = match change.checked() {
        Some(Change::Name { name }) => OwnChange::Name(name),
        Some(Change::Picture { present: false }) => OwnChange::Picture(None),
        Some(Change::Picture { present: true }) => {
            let mut pixels = vec![0u8; KEPT_BYTES];
            match tokio::time::timeout(STEP, rx.read_exact(&mut pixels)).await {
                Ok(Ok(())) => OwnChange::Picture(Some(pixels)),
                _ => return refuse(close::PROTOCOL, b"bad request"),
            }
        }
        None => return refuse(close::PROTOCOL, b"bad request"),
    };
    let kept = {
        let (permissions, principal) = (permissions.clone(), principal.clone());
        tokio::task::spawn_blocking(move || permissions.keep_change(&principal, change)).await
    };
    match kept {
        Ok(Some(Ok(()))) => {}
        Ok(Some(Err(why))) => {
            tracing::warn!("a change of this device's name or picture was not kept: {why}");
            return refuse(close::UNAVAILABLE, b"not kept");
        }
        _ => return refuse(close::UNAVAILABLE, b"no changes here"),
    }
    let Some(card) = permissions.own_card() else {
        return refuse(close::UNAVAILABLE, b"not kept");
    };
    let answered = tokio::time::timeout(STEP, async {
        write_frame(&mut tx, &Changed { card }).await.ok()?;
        tx.finish().ok()
    })
    .await;
    if !matches!(answered, Ok(Some(()))) {
        return refuse(close::PROTOCOL, b"bad request");
    }
    // Let the caller read the answer before the connection goes away.
    let _ = tokio::time::timeout(STEP, connection.closed()).await;
}

/// Ask the device at `peer` to be called, or to wear, what `change` says. Who it says it is from now on.
pub async fn change(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    change: OwnChange,
) -> Result<Card, ChangeError> {
    let (request, pixels) = match change {
        OwnChange::Name(name) => (
            Change::Name { name }
                .checked()
                .ok_or(ChangeError::Invalid)?,
            None,
        ),
        OwnChange::Picture(None) => (Change::Picture { present: false }, None),
        OwnChange::Picture(Some(pixels)) if pixels.len() == KEPT_BYTES => {
            (Change::Picture { present: true }, Some(pixels))
        }
        OwnChange::Picture(Some(_)) => return Err(ChangeError::Invalid),
    };
    let connection =
        match tokio::time::timeout(CONNECT_TIMEOUT, endpoint.connect(peer, ALPN_CARD)).await {
            Ok(Ok(connection)) => connection,
            Ok(Err(error)) if no_such_protocol(&error) => return Err(ChangeError::Older),
            Ok(Err(error)) => return Err(ChangeError::Unreachable(error.to_string())),
            Err(_) => return Err(ChangeError::Unreachable("no answer in time".into())),
        };
    // A picture is four frames' worth of bytes: the same time again for it.
    let result = tokio::time::timeout(STEP * 2, async {
        let (mut tx, mut rx) = connection.open_bi().await.map_err(|_| ())?;
        write_frame(&mut tx, &request).await?;
        if let Some(pixels) = &pixels {
            tx.write_all(pixels).await.map_err(|_| ())?;
        }
        tx.finish().map_err(|_| ())?;
        read_frame::<Changed>(&mut rx).await.map_err(|_| ())
    })
    .await;
    let closed_with = |code: u32| {
        matches!(
            connection.close_reason(),
            Some(ConnectionError::ApplicationClosed(closed)) if u64::from(closed.error_code) == u64::from(code)
        )
    };
    let outcome = match result {
        Ok(Ok(changed)) => changed.card.checked().ok_or(ChangeError::Protocol),
        _ if closed_with(close::REFUSED) => Err(ChangeError::Refused),
        _ if closed_with(close::UNAVAILABLE) => Err(ChangeError::Unavailable),
        _ if closed_with(close::BUSY) => Err(ChangeError::Unreachable(
            "it serves as many devices as it allows at once; try again".into(),
        )),
        _ => Err(ChangeError::Protocol),
    };
    connection.close(0u32.into(), b"done");
    outcome
}

/// The device was reached and the handshake found no protocol in common (the TLS alert `no_application_protocol`, 120):
/// its Athena is from before this protocol.
fn no_such_protocol(error: &iroh::endpoint::ConnectError) -> bool {
    use iroh::endpoint::{ConnectError, ConnectingError, TransportErrorCode};
    let closed = match error {
        ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        } => source,
        ConnectError::Connection { source, .. } => source,
        _ => return false,
    };
    matches!(
        closed,
        ConnectionError::ConnectionClosed(close) if close.error_code == TransportErrorCode::crypto(120)
    )
}
