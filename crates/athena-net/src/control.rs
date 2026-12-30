//! Capability discovery: one `Hello`, one `Welcome`.
//!
//! A host answers only a caller it has granted something to, and names only what that caller was
//! granted, so a stranger learns nothing about what the host could do. It does read every caller's
//! `Hello` first (bounded, and within one step's time): the card in it is what the person asked to
//! allow a stranger sees.
use crate::{Permissions, principal_of};
use athena_api::{
    ALPN_CONTROL, Card, close,
    frame::{self, FrameError},
    message::{Hello, Welcome},
};
use athena_api::{says, sentence};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{Connection, ConnectionError},
};
use serde::{Serialize, de::DeserializeOwned};
use std::time::Duration;

pub(crate) const STEP: Duration = Duration::from_secs(10);
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
/// Before a greeting cut short is said again.
const AGAIN: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub enum ControlError {
    /// The host answered and closed the connection: this device has no permission there.
    Refused,
    Unreachable(String),
    /// The connection ended before the answer: the host was stopped, or is starting again.
    Lost,
    Protocol,
}
says!(ControlError {
    Self::Refused => sentence!("the device refused this computer: it has not been granted anything there"),
    Self::Unreachable(reason) => sentence!("the device could not be reached: {reason}", reason = reason),
    Self::Lost => sentence!("the connection to the device was lost before it answered: it may be starting again"),
    Self::Protocol => sentence!("the device sent something this version does not understand"),
});

pub(crate) async fn write_frame<T: Serialize>(
    tx: &mut iroh::endpoint::SendStream,
    value: &T,
) -> Result<(), ()> {
    let bytes = frame::encode(value).map_err(|_| ())?;
    tx.write_all(&bytes).await.map_err(|_| ())
}

pub(crate) async fn read_frame<T: DeserializeOwned>(
    rx: &mut iroh::endpoint::RecvStream,
) -> Result<T, FrameError> {
    let mut header = [0u8; 4];
    rx.read_exact(&mut header)
        .await
        .map_err(|_| FrameError::Invalid)?;
    let length = frame::body_len(header)?;
    let mut body = vec![0u8; length];
    rx.read_exact(&mut body)
        .await
        .map_err(|_| FrameError::Invalid)?;
    frame::decode(&body)
}

/// Answer one `Hello` on `connection`.
pub async fn serve_connection(connection: Connection, permissions: Permissions) {
    let principal = principal_of(&connection);
    let asked = tokio::time::timeout(STEP, async {
        let (tx, mut rx) = connection.accept_bi().await.ok()?;
        let hello: Hello = read_frame(&mut rx).await.ok()?;
        Some((tx, hello))
    })
    .await;
    let Ok(Some((mut tx, hello))) = asked else {
        connection.close(close::PROTOCOL.into(), b"bad request");
        return;
    };
    if let Some(card) = hello.card.clone() {
        permissions.note_card(&principal, card);
    }
    let granted = permissions.granted(&principal);
    if granted.is_empty() {
        // Nothing is left for a person to allow: a device is let in only by pairing with it (pair.rs).
        connection.close(close::REFUSED.into(), b"not authorized");
        return;
    }
    let answered = tokio::time::timeout(STEP, async {
        let mut welcome = Welcome::answer(&hello, &granted, permissions.own_card())?;
        // An older caller passes over a word it does not know.
        let services = permissions.services_of(&principal);
        (welcome.offered).extend(services.iter().map(|(name, _)| name.offered()));
        write_frame(&mut tx, &welcome).await.ok()?;
        tx.finish().ok()?;
        Some(())
    })
    .await;
    if !matches!(answered, Ok(Some(()))) {
        connection.close(close::PROTOCOL.into(), b"bad request");
        return;
    }
    // Let the caller read the answer before the connection goes away.
    let _ = tokio::time::timeout(STEP, connection.closed()).await;
}

/// Ask the device at `peer` what it would let this computer do, saying who this computer is with `card`.
pub async fn hello(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    card: Option<Card>,
) -> Result<Welcome, ControlError> {
    let peer = peer.into();
    match hello_once(endpoint, peer.clone(), card.clone()).await {
        // A host that is starting again is there a moment later. Nothing but the greeting was sent, so nothing is done twice.
        Err(ControlError::Lost) => {
            tokio::time::sleep(AGAIN).await;
            hello_once(endpoint, peer, card).await
        }
        answered => answered,
    }
}

async fn hello_once(
    endpoint: &Endpoint,
    peer: EndpointAddr,
    card: Option<Card>,
) -> Result<Welcome, ControlError> {
    let connection =
        match tokio::time::timeout(CONNECT_TIMEOUT, endpoint.connect(peer, ALPN_CONTROL)).await {
            Ok(Ok(connection)) => connection,
            Ok(Err(error)) => return Err(ControlError::Unreachable(error.to_string())),
            Err(_) => return Err(ControlError::Unreachable("no answer in time".into())),
        };
    let result = tokio::time::timeout(STEP, async {
        let (mut tx, mut rx) = connection.open_bi().await.map_err(|_| ())?;
        write_frame(&mut tx, &Hello::current(card)).await?;
        tx.finish().map_err(|_| ())?;
        read_frame::<Welcome>(&mut rx).await.map_err(|_| ())
    })
    .await;
    let silent = result.is_err();
    let outcome = match result {
        Ok(Ok(welcome)) => Ok(Welcome {
            card: welcome.card.and_then(Card::checked),
            ..welcome
        }),
        _ => Err(match connection.close_reason() {
            Some(ConnectionError::ApplicationClosed(closed))
                if u64::from(closed.error_code) == u64::from(close::REFUSED) =>
            {
                ControlError::Refused
            }
            // Reached, and with no room: neither a refusal nor a fault, and gone a moment later.
            Some(ConnectionError::ApplicationClosed(closed))
                if u64::from(closed.error_code) == u64::from(close::BUSY) =>
            {
                ControlError::Unreachable(
                    "it serves as many devices as it allows at once; try again".into(),
                )
            }
            Some(ConnectionError::ApplicationClosed(closed))
                if u64::from(closed.error_code) == u64::from(close::PROTOCOL) =>
            {
                ControlError::Protocol
            }
            Some(_) => ControlError::Lost,
            None if silent => {
                ControlError::Unreachable("it was reached, but gave no answer in time".into())
            }
            None => ControlError::Protocol,
        }),
    };
    connection.close(0u32.into(), b"done");
    outcome
}
