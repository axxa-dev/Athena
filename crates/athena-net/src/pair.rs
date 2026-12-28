//! Pairing over the network: the ceremony of `athena_core::pairing` on one stream of [`ALPN_PAIR`], and unpairing.
//!
//! The host serves the responder side ([`serve_connection`]): it shows the five numbers to its person through [`Permissions`]
//! and pairs the other device only when the person tapped the same sequence on both devices. A device that wants to pair runs [`pair`]; one that no
//! longer wants to be paired tells the other side with [`unpair`].
//!
//! Only a device that is near can pair: the host is reached on its own network (or over Bluetooth, later), never through a
//! relay, so a pairing needs a person beside each device. Once paired, the two find each other however they can.
use crate::{Permissions, principal_of};
use athena_api::{
    ALPN_PAIR, Capability, Card, PROTOCOL_VERSION, close,
    frame::{self, FrameError},
    pair::{Opening, Step},
};
use athena_api::{says, sentence};
use athena_core::pairing::{
    Commitment, Initiator, Numbers, Parties, Responder, Role, sequences_match,
};
use iroh::{
    Endpoint, EndpointAddr, EndpointId,
    endpoint::{Connection, RecvStream, SendStream},
};
use serde::{Serialize, de::DeserializeOwned};
use std::time::Duration;

/// How long one message may take to arrive, apart from the people's answers.
const STEP: Duration = Duration::from_secs(10);
/// How long the person has to tap the sequence on both devices.
pub const DECIDE: Duration = Duration::from_secs(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
/// How the device that was asked closes a pairing it kept.
const PAIRED: u32 = 0;

/// How a pairing ended for the device that asked.
#[derive(Debug, PartialEq, Eq)]
pub enum PairError {
    Unreachable(String),
    Differs,
    Refused,
    Expired,
    Busy,
    NotNearby,
    Protocol,
}
says!(PairError {
    Self::Unreachable(reason) => sentence!("the other device could not be reached: {reason}", reason = reason),
    Self::Differs => sentence!("the two sequences were not the same: nothing was paired. Pair again, and tap the same order on both"),
    Self::Refused => sentence!("the pairing was cancelled"),
    Self::Expired => sentence!("nobody answered in time"),
    Self::Busy => sentence!("the other device is asked to pair by too many devices right now"),
    Self::NotNearby => sentence!("the other device pairs on its own network only, and was reached from beyond it: pair there, or have its person \
         choose under Network to be reached from anywhere"),
    Self::Protocol => sentence!("the other device did not keep to the pairing protocol"),
});

async fn write<T: Serialize>(tx: &mut SendStream, value: &T) -> Result<(), PairError> {
    let bytes = frame::encode(value).map_err(|_| PairError::Protocol)?;
    tx.write_all(&bytes).await.map_err(|_| PairError::Protocol)
}

async fn read<T: DeserializeOwned>(rx: &mut RecvStream) -> Result<T, PairError> {
    let read = async {
        let mut header = [0u8; 4];
        rx.read_exact(&mut header)
            .await
            .map_err(|_| FrameError::Invalid)?;
        let mut body = vec![0u8; frame::body_len(header)?];
        rx.read_exact(&mut body)
            .await
            .map_err(|_| FrameError::Invalid)?;
        frame::decode(&body)
    };
    match tokio::time::timeout(STEP, read).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(_)) => Err(PairError::Protocol),
        Err(_) => Err(PairError::Expired),
    }
}

/// The other side's sequence, read while waiting for nothing else; none for a cancel or anything that is not a decision.
async fn decision(rx: &mut RecvStream) -> (Option<Vec<u8>>, Option<Card>) {
    let read = async {
        let mut header = [0u8; 4];
        rx.read_exact(&mut header).await.ok()?;
        let mut body = vec![0u8; frame::body_len(header).ok()?];
        rx.read_exact(&mut body).await.ok()?;
        match frame::decode::<Step>(&body).ok()? {
            Step::Decision { sequence, card } => Some((sequence, card.and_then(Card::checked))),
            _ => None,
        }
    };
    match tokio::time::timeout(DECIDE, read).await {
        Ok(Some(decided)) => decided,
        _ => (None, None),
    }
}

fn random() -> Result<[u8; 32], PairError> {
    let mut nonce = [0u8; 32];
    getrandom::fill(&mut nonce).map_err(|_| PairError::Protocol)?;
    Ok(nonce)
}

/// Answer one pairing stream on `connection`, as the device that is asked. The numbers are shown through `permissions` and
/// answered there by the person; the other device is paired only when the person tapped the same sequence on both, and is
/// then told what this device says about itself. `own` is this device's key, the responder's in the ceremony; `allows` is
/// what being paired with it lets the other device do (a phone's ADB, a computer's commands).
pub async fn serve_connection(
    connection: Connection,
    permissions: Permissions,
    own: EndpointId,
    allows: Capability,
    anywhere: bool,
) {
    // A device its person keeps to its own network pairs there only: a caller through a relay, or from the internet,
    // is turned away. One that is reached from anywhere is paired from anywhere: the five numbers, tapped by a person
    // at each device, are what makes a pairing, not where the devices are.
    if !anywhere && !crate::nearby(&connection) {
        connection.close(close::REFUSED.into(), b"pair beside the device");
        return;
    }
    let principal = principal_of(&connection);
    let outcome = respond(&connection, &permissions, &principal, own, allows).await;
    permissions.pairing_ended(&principal);
    // The device that asked learns the end from how this side closes: it reads both decisions as this side does, but only
    // this side keeps the pairing, and keeping it can still fail.
    match outcome {
        Ok(()) => connection.close(PAIRED.into(), b"paired"),
        Err(PairError::Busy) => connection.close(close::BUSY.into(), b"busy"),
        Err(_) => connection.close(close::REFUSED.into(), b"not paired"),
    }
}

async fn respond(
    connection: &Connection,
    permissions: &Permissions,
    principal: &athena_core::Principal,
    own: EndpointId,
    allows: Capability,
) -> Result<(), PairError> {
    let (mut tx, mut rx) = tokio::time::timeout(STEP, connection.accept_bi())
        .await
        .map_err(|_| PairError::Expired)?
        .map_err(|_| PairError::Protocol)?;
    let card = match read::<Opening>(&mut rx).await? {
        Opening::Unpair => {
            // The key proved by the connection is the one unpaired: a device can only end its own pairing.
            let _ = permissions.revoke_principal(principal);
            connection.close(0u32.into(), b"unpaired");
            return Ok(());
        }
        Opening::Ask { version: 0, .. } => return Err(PairError::Protocol),
        Opening::Ask { card, .. } => card,
    };
    if let Some(card) = card {
        permissions.note_card(principal, card);
    }
    let parties = Parties {
        initiator: *connection.remote_id().as_bytes(),
        responder: *own.as_bytes(),
    };
    let responder = Responder::new(parties, random()?);
    write(
        &mut tx,
        &Step::Commit {
            commitment: responder.commitment().0,
        },
    )
    .await?;
    let Step::Nonce { nonce } = read::<Step>(&mut rx).await? else {
        return Err(PairError::Protocol);
    };
    let (revealed, numbers) = responder.reveal(nonce);
    write(&mut tx, &Step::Reveal { nonce: revealed }).await?;
    let answered = permissions
        .pairing_shown(principal, numbers.shown(Role::Responder).to_vec())
        .ok_or(PairError::Busy)?;
    let (mine, theirs, _) = decide(&mut tx, &mut rx, answered, permissions.own_card()).await?;
    // Closing the connection drops what the other side has not read yet: this side's decision is read before it goes.
    let _ = tokio::time::timeout(STEP, tx.stopped()).await;
    outcome(&numbers, mine, theirs)?;
    permissions
        .pair(principal.clone(), allows)
        .map_err(|_| PairError::Protocol)?;
    Ok(())
}

/// Wait for this side's person (`answered`) and for the other side's sequence, together: each side sends its sequence as soon
/// as its person completes it, with this side's card. This side's sequence, the other side's, and its card. When the other
/// side cancels first, this side's person is not waited for.
async fn decide(
    tx: &mut SendStream,
    rx: &mut RecvStream,
    answered: tokio::sync::oneshot::Receiver<Option<Vec<u8>>>,
    own_card: Option<Card>,
) -> Result<(Option<Vec<u8>>, Option<Vec<u8>>, Option<Card>), PairError> {
    let mut theirs: Option<Option<Vec<u8>>> = None;
    let mut their_card = None;
    let mine = {
        let mine = tokio::time::timeout(DECIDE, answered);
        let theirs_read = decision(rx);
        tokio::pin!(mine, theirs_read);
        loop {
            tokio::select! {
                answer = &mut mine => break answer.ok().and_then(Result::ok).flatten(),
                (sequence, card) = &mut theirs_read, if theirs.is_none() => {
                    let cancelled = sequence.is_none();
                    theirs = Some(sequence);
                    their_card = card;
                    // The other side cancelled: nothing will be paired, whatever this one taps.
                    if cancelled {
                        break None;
                    }
                }
            }
        }
    };
    // The other side may be gone already (it cancelled): what this side says then changes nothing.
    let _ = write(
        tx,
        &Step::Decision {
            card: mine.as_ref().and(own_card),
            sequence: mine.clone(),
        },
    )
    .await;
    let _ = tx.finish();
    let theirs = match theirs {
        Some(theirs) => theirs,
        None if mine.is_some() => {
            let (sequence, card) = decision(rx).await;
            their_card = card;
            sequence
        }
        None => None,
    };
    Ok((mine, theirs, their_card))
}

/// How a ceremony ended, from the sequence tapped on each side: paired, cancelled, or two sequences that differ.
fn outcome(
    numbers: &Numbers,
    mine: Option<Vec<u8>>,
    theirs: Option<Vec<u8>>,
) -> Result<(), PairError> {
    match (mine, theirs) {
        (Some(mine), Some(theirs)) if sequences_match(numbers, &mine, &theirs) => Ok(()),
        (Some(_), Some(_)) => Err(PairError::Differs),
        _ => Err(PairError::Refused),
    }
}

/// What the device that asked learnt when it is paired: what the other device says about itself.
#[derive(Debug, PartialEq, Eq)]
pub struct Paired {
    pub card: Option<Card>,
}

/// Pair with the device at `peer`, saying `card` about this one. `show` is given the five numbers, in this screen's order, as
/// soon as they are known, and returns where the sequence this side's person taps arrives (none: cancelled). Paired only when
/// the person tapped the same sequence on both devices.
pub async fn pair(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    card: Option<Card>,
    show: impl FnOnce(
        [u8; athena_core::pairing::COUNT],
    ) -> tokio::sync::oneshot::Receiver<Option<Vec<u8>>>,
) -> Result<Paired, PairError> {
    let connection = connect(endpoint, peer).await?;
    let outcome = ask(&connection, endpoint.id(), card, show).await;
    connection.close(0u32.into(), b"done");
    outcome
}

async fn connect(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
) -> Result<Connection, PairError> {
    match tokio::time::timeout(CONNECT_TIMEOUT, endpoint.connect(peer, ALPN_PAIR)).await {
        Ok(Ok(connection)) => Ok(connection),
        Ok(Err(error)) => Err(PairError::Unreachable(error.to_string())),
        Err(_) => Err(PairError::Unreachable("no answer in time".into())),
    }
}

async fn ask(
    connection: &Connection,
    own: EndpointId,
    card: Option<Card>,
    show: impl FnOnce(
        [u8; athena_core::pairing::COUNT],
    ) -> tokio::sync::oneshot::Receiver<Option<Vec<u8>>>,
) -> Result<Paired, PairError> {
    let closed_with = |code: u32| {
        matches!(
            connection.close_reason(),
            Some(iroh::endpoint::ConnectionError::ApplicationClosed(closed))
                if u64::from(closed.error_code) == u64::from(code)
        )
    };
    let busy = || closed_with(close::BUSY);
    // Turned away before the first step: a device kept to its own network, asked from beyond it.
    let kept_away = || closed_with(close::REFUSED);
    let (mut tx, mut rx) = connection
        .open_bi()
        .await
        .map_err(|_| PairError::Protocol)?;
    write(
        &mut tx,
        &Opening::Ask {
            version: PROTOCOL_VERSION,
            card: card.clone(),
        },
    )
    .await?;
    let Step::Commit { commitment } = read::<Step>(&mut rx).await.map_err(|error| {
        if busy() {
            PairError::Busy
        } else if kept_away() {
            PairError::NotNearby
        } else {
            error
        }
    })?
    else {
        return Err(PairError::Protocol);
    };
    let parties = Parties {
        initiator: *own.as_bytes(),
        responder: *connection.remote_id().as_bytes(),
    };
    let initiator = Initiator::new(parties, random()?, Commitment(commitment));
    write(
        &mut tx,
        &Step::Nonce {
            nonce: initiator.nonce(),
        },
    )
    .await?;
    let Step::Reveal { nonce } = read::<Step>(&mut rx).await? else {
        return Err(PairError::Protocol);
    };
    let numbers = initiator.numbers(nonce).map_err(|_| PairError::Protocol)?;
    let answered = show(numbers.shown(Role::Initiator));
    let (mine, theirs, their_card) = decide(&mut tx, &mut rx, answered, card).await?;
    // Read to the end of the other side's stream, which tells it that its decision arrived and it may close.
    let _ = tokio::time::timeout(STEP, rx.read_to_end(frame::MAX_FRAME)).await;
    outcome(&numbers, mine, theirs)?;
    // The same sequence on both; it is paired when the other side says it kept the pairing, by how it closes.
    match tokio::time::timeout(STEP, connection.closed()).await {
        Ok(iroh::endpoint::ConnectionError::ApplicationClosed(closed))
            if u64::from(closed.error_code) == u64::from(PAIRED) =>
        {
            Ok(Paired { card: their_card })
        }
        _ => Err(PairError::Refused),
    }
}

/// Tell the device at `peer` that this one no longer wants to be paired with it; it forgets the pairing. The pairing kept
/// here is the caller's to forget, whether or not the other side could be told.
pub async fn unpair(endpoint: &Endpoint, peer: impl Into<EndpointAddr>) -> Result<(), PairError> {
    let connection = connect(endpoint, peer).await?;
    let told = async {
        let (mut tx, _rx) = connection
            .open_bi()
            .await
            .map_err(|_| PairError::Protocol)?;
        write(&mut tx, &Opening::Unpair).await?;
        let _ = tx.finish();
        let _ = tokio::time::timeout(STEP, connection.closed()).await;
        Ok(())
    }
    .await;
    connection.close(0u32.into(), b"done");
    told
}
