//! Named services over the network ([`ALPN_SERVICE`](athena_api::ALPN_SERVICE)): another program's own stream to a paired
//! device. See `docs/decisions/0003-named-services.md`.
//!
//! The caller says a name and nothing else. Where it leads is what this computer's person registered, so this cannot become
//! an open proxy.
use crate::{Permissions, control::write_frame, principal_of, tunnel::Direct};
use athena_api::{
    PROTOCOL_VERSION, Sentence, ServiceName, close, frame, says, sentence,
    service::{Ask, Caller, OPEN},
};
use athena_core::{Lifetime, Principal, Service, services::Address};
use iroh::endpoint::{Connection, ConnectionError, ReadError, ReadExactError};
pub use iroh::endpoint::{RecvStream, SendStream};
use std::{io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    sync::Semaphore,
    task::JoinSet,
    time::timeout,
};

/// Streams of one connection at once.
pub const MAX_STREAMS: usize = 8;
/// For the caller's frame, and for the program to be reached and told who calls.
const STEP: Duration = Duration::from_secs(10);
/// A caller waits longer than a host works, so that what it hears is the host's answer.
const ANSWER: Duration = Duration::from_secs(25);
const COPY_BUFFER: usize = 32 * 1024;

#[derive(Debug)]
pub enum ServiceError {
    /// Not reached, or lost before it answered.
    Unreachable(Sentence),
    /// No such service, or not for this device: a host does not say which.
    Refused,
    /// Allowed, and the program does not run there.
    NotRunning,
    Busy,
    /// Allowed until a moment ago.
    Revoked,
}
says!(ServiceError {
    Self::Unreachable(reason) => reason.clone(),
    Self::Refused => sentence!("the device does not offer that service to this one"),
    Self::NotRunning => sentence!("the program behind that service does not run on the device"),
    Self::Busy => sentence!("as many streams are open to that device as it allows at once"),
    Self::Revoked => sentence!("the device no longer allows this one that service"),
});

/// Opens a stream to the service `name`. What is read and written on it is the program's.
pub async fn open(
    device: &Direct,
    name: ServiceName,
) -> Result<(SendStream, RecvStream), ServiceError> {
    let connection = device
        .connected()
        .await
        .map_err(ServiceError::Unreachable)?;
    let opened = async {
        let (mut tx, mut rx) = connection.open_bi().await.map_err(|e| lost(&e))?;
        // An error here is told by the answer.
        let _ = write_frame(&mut tx, &Ask { service: name }).await;
        let mut answer = [0u8; 1];
        match rx.read_exact(&mut answer).await {
            Ok(()) if answer[0] == OPEN => Ok((tx, rx)),
            Ok(()) => Err(silent()),
            Err(ReadExactError::ReadError(ReadError::Reset(code))) => Err(said(code.into_inner())),
            Err(ReadExactError::ReadError(ReadError::ConnectionLost(error))) => Err(lost(&error)),
            Err(_) => Err(silent()),
        }
    };
    timeout(ANSWER, opened)
        .await
        .unwrap_or_else(|_| Err(silent()))
}

fn silent() -> ServiceError {
    ServiceError::Unreachable(sentence!("the device did not answer in time"))
}

fn said(code: u64) -> ServiceError {
    match u32::try_from(code) {
        Ok(close::REFUSED) => ServiceError::Refused,
        Ok(close::UNAVAILABLE) => ServiceError::NotRunning,
        Ok(close::BUSY) => ServiceError::Busy,
        Ok(close::REVOKED) => ServiceError::Revoked,
        _ => silent(),
    }
}

fn lost(error: &ConnectionError) -> ServiceError {
    match error {
        ConnectionError::ApplicationClosed(closed) => said(closed.error_code.into_inner()),
        error => ServiceError::Unreachable(sentence!(
            "the device closed the connection: {reason}",
            reason = error.to_string()
        )),
    }
}

/// Serves one accepted connection until the caller leaves or there is no service it may reach any more.
pub(crate) async fn serve_connection(connection: Connection, permissions: Permissions) {
    let principal = principal_of(&connection);
    // Watch first, ask second: a change between the two is then seen as a change.
    let mut changed = permissions.subscribe();
    let mut code = close::REFUSED;
    let slots = Arc::new(Semaphore::new(MAX_STREAMS));
    let mut streams = JoinSet::new();
    loop {
        let rights = permissions.services_of(&principal);
        if rights.is_empty() {
            connection.close(code.into(), b"not authorized");
            return;
        }
        code = close::REVOKED;
        let last =
            rights
                .iter()
                .map(|(_, lifetime)| *lifetime)
                .max_by_key(|lifetime| match lifetime {
                    Lifetime::Always => u64::MAX,
                    Lifetime::Until { unix } => *unix,
                });
        tokio::select! {
            accepted = connection.accept_bi() => {
                let Ok((mut tx, rx)) = accepted else { return };
                let Ok(slot) = slots.clone().try_acquire_owned() else {
                    let _ = tx.reset(close::BUSY.into());
                    continue;
                };
                let (permissions, principal) = (permissions.clone(), principal.clone());
                streams.spawn(async move {
                    let _slot = slot;
                    serve_stream(tx, rx, &permissions, &principal).await;
                });
            }
            _ = changed.changed() => {}
            () = until(last.unwrap_or(Lifetime::Always)) => {}
            Some(_) = streams.join_next(), if !streams.is_empty() => {}
        }
    }
}

/// Ends when `lifetime` does.
async fn until(lifetime: Lifetime) {
    match lifetime {
        Lifetime::Always => std::future::pending().await,
        Lifetime::Until { unix } => {
            let left = unix.saturating_sub(crate::permissions::now());
            tokio::time::sleep(Duration::from_secs(left)).await;
        }
    }
}

/// Ends when `principal` may no longer reach `service`, or that name is another service.
async fn ended(permissions: &Permissions, principal: &Principal, service: &Service) {
    let mut changed = permissions.subscribe();
    loop {
        let lifetime = match permissions.service_for(principal, &service.name) {
            Some((now, lifetime)) if &now == service => lifetime,
            _ => return,
        };
        tokio::select! {
            _ = changed.changed() => {}
            () = until(lifetime) => {}
        }
    }
}

async fn serve_stream(
    mut tx: SendStream,
    mut rx: RecvStream,
    permissions: &Permissions,
    principal: &Principal,
) {
    let read = async {
        let mut head = [0u8; 4];
        rx.read_exact(&mut head).await.ok()?;
        let mut body = vec![0u8; frame::body_len(head).ok()?];
        rx.read_exact(&mut body).await.ok()?;
        frame::decode::<Ask>(&body).ok()
    };
    let Ok(Some(Ask { service: name })) = timeout(STEP, read).await else {
        let _ = tx.reset(close::PROTOCOL.into());
        return;
    };
    let Some((service, _)) = permissions.service_for(principal, &name) else {
        tracing::info!(caller = %principal, service = %name, "a device asked for a service it is not allowed");
        let _ = tx.reset(close::REFUSED.into());
        return;
    };
    tracing::info!(caller = %principal, service = %name, "opening a service for a paired device");
    let code = tokio::select! {
        // A right that ended is seen before anything else is carried.
        biased;
        () = ended(permissions, principal, &service) => Some(close::REVOKED),
        carried = carry(&mut tx, &mut rx, &service, permissions, principal) => match carried {
            Ok(()) => None,
            Err(error) => {
                tracing::info!(service = %name, "the stream of a service ended: {error}");
                Some(close::UNAVAILABLE)
            }
        },
    };
    if let Some(code) = code {
        let _ = tx.reset(code.into());
        let _ = rx.stop(code.into());
    }
}

async fn carry(
    tx: &mut SendStream,
    rx: &mut RecvStream,
    service: &Service,
    permissions: &Permissions,
    principal: &Principal,
) -> io::Result<()> {
    let late = |_| io::Error::from(io::ErrorKind::TimedOut);
    match &service.address {
        Address::Port { port } => {
            let port = ("127.0.0.1", *port);
            let program = timeout(STEP, TcpStream::connect(port))
                .await
                .map_err(late)??;
            let _ = program.set_nodelay(true);
            let (from, to) = program.into_split();
            both_ways(tx, rx, from, to).await
        }
        #[cfg(unix)]
        Address::Socket { path } => {
            let connect = tokio::net::UnixStream::connect(path);
            let mut program = timeout(STEP, connect).await.map_err(late)??;
            if service.told {
                // Whoever took the place of the program would learn who calls, and be given what the device sends to it.
                if program.peer_cred()?.uid() != rustix::process::geteuid().as_raw() {
                    return Err(io::Error::other("another account listens on that socket"));
                }
                let line = caller(permissions, principal).line();
                timeout(STEP, program.write_all(&line))
                    .await
                    .map_err(late)??;
            }
            let (from, to) = program.into_split();
            both_ways(tx, rx, from, to).await
        }
        #[cfg(unix)]
        Address::App { app } => {
            let (ours, theirs) = std::os::unix::net::UnixStream::pair()?;
            ours.set_nonblocking(true)?;
            let handed = {
                let (permissions, app) = (permissions.clone(), app.clone());
                let name = service.name.clone();
                tokio::task::spawn_blocking(move || permissions.hand_to_app(&app, &name, theirs))
            };
            let handed = timeout(STEP, handed).await.map_err(late)?;
            if !handed.map_err(io::Error::other)? {
                return Err(io::ErrorKind::NotConnected.into());
            }
            let mut program = tokio::net::UnixStream::from_std(ours)?;
            // An app that Android has frozen is given the stream and does nothing with it. So it says that it has it.
            let taken = async {
                program
                    .write_all(&caller(permissions, principal).line())
                    .await?;
                program.read_u8().await
            };
            if timeout(STEP, taken).await.map_err(late)?? != OPEN {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let (from, to) = program.into_split();
            both_ways(tx, rx, from, to).await
        }
        #[cfg(not(unix))]
        Address::Socket { .. } | Address::App { .. } => {
            let _ = (permissions, principal, late);
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(unix)]
fn caller(permissions: &Permissions, principal: &Principal) -> Caller {
    Caller {
        version: PROTOCOL_VERSION,
        key: match principal {
            Principal::Peer { key } => key.to_string(),
            Principal::App { .. } => String::new(),
        },
        name: permissions.card(principal).map(|card| card.name),
    }
}

/// Says that the program is reached, then carries both directions until the program ends its own. The caller may end its side
/// first and still read the answer; when it leaves, reading from it fails.
async fn both_ways(
    tx: &mut SendStream,
    rx: &mut RecvStream,
    mut from: impl AsyncRead + Unpin,
    mut to: impl AsyncWrite + Unpin,
) -> io::Result<()> {
    tx.write_all(&[OPEN]).await?;
    let down = async {
        let mut buffer = vec![0u8; COPY_BUFFER];
        while let Some(count) = rx.read(&mut buffer).await.map_err(io::Error::other)? {
            to.write_all(&buffer[..count]).await?;
        }
        let _ = to.shutdown().await;
        io::Result::Ok(())
    };
    let up = async {
        let mut buffer = vec![0u8; COPY_BUFFER];
        loop {
            let count = from.read(&mut buffer).await?;
            if count == 0 {
                let _ = tx.finish();
                return io::Result::Ok(());
            }
            tx.write_all(&buffer[..count]).await?;
        }
    };
    tokio::pin!(down, up);
    tokio::select! {
        result = &mut up => result,
        result = &mut down => {
            result?;
            up.await
        }
    }
}
