//! ADB over any network: carried over the mutually authenticated QUIC connection.
//!
//! The host bridges each stream to its **own** loopback ADB port; the caller never names a
//! destination, so this cannot become an open proxy. The caller listens on loopback and opens one
//! stream per local TCP connection, which is what lets an unmodified `adb` talk to a device on
//! another network.
//!
//! A stream is bridged in one of two ways. With an ADB key that this device's `adbd` trusts (a phone that paired with its own
//! wireless debugging), this device speaks for the caller ([`athena_adb::speak_for`]): the grant the person gave is all the
//! caller needs, and it pairs nothing. Without one, the bytes go to `adbd` as they are, and `adbd` decides on its own whether
//! the caller's `adb` key is trusted.
use crate::{Permissions, principal_of};
use athena_api::Sentence;
use athena_api::{ALPN_ADB, Capability, close};
use athena_api::{says, sentence};
use athena_core::Principal;
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{Connection, RecvStream, SendStream},
};
use std::{
    net::{IpAddr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicU16, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    task::JoinSet,
};

/// Streams a host bridges at once, over all callers.
pub const MAX_STREAMS: usize = 8;
const DRAIN: Duration = Duration::from_secs(2);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const ADB_DIAL_TIMEOUT: Duration = Duration::from_secs(5);
const COPY_BUFFER: usize = 32 * 1024;

#[derive(Debug)]
pub enum TunnelError {
    NotLoopback,
    Listen(std::io::Error),
    TargetNotLoopback,
}
says!(TunnelError {
    Self::NotLoopback => sentence!("the local tunnel port must be on loopback, not exposed to the network"),
    Self::Listen(error) => sentence!("cannot open the local port: {reason}", reason = error),
    Self::TargetNotLoopback => sentence!("the ADB target must be on loopback; the tunnel reaches this device's own adbd and nothing else"),
});

/// Where this device's ADB daemon listens, asked for again at every stream because a wireless
/// debugging port changes whenever it is switched.
pub trait AdbTarget: Send + Sync + 'static {
    fn address(&self) -> Option<SocketAddr>;

    /// Where it listens now, for a caller that has arrived. May block, to look for a daemon that is not at `address`.
    fn locate(&self) -> Option<SocketAddr> {
        self.address()
    }

    /// The key this device's `adbd` trusts, when this device speaks ADB for its callers; `None` passes their bytes as they
    /// are.
    fn key(&self) -> Option<Arc<athena_adb::AdbKey>> {
        None
    }
}

/// A fixed loopback address.
pub struct LoopbackTarget(SocketAddr);

impl LoopbackTarget {
    pub fn new(address: SocketAddr) -> Result<Self, TunnelError> {
        if address.ip().is_loopback() {
            Ok(Self(address))
        } else {
            Err(TunnelError::TargetNotLoopback)
        }
    }
}

impl AdbTarget for LoopbackTarget {
    fn address(&self) -> Option<SocketAddr> {
        Some(self.0)
    }
}

/// The port adbd listens on now, updated by whatever watches it, and the key it trusts once there is one. Always dialled
/// on loopback.
#[derive(Default)]
pub struct LiveAdbPort {
    port: AtomicU16,
    key: std::sync::Mutex<Option<Arc<athena_adb::AdbKey>>>,
    finder: std::sync::OnceLock<fn() -> Option<u16>>,
    /// Held while the port is looked for: callers that arrive together share one search.
    looking: std::sync::Mutex<()>,
}

impl LiveAdbPort {
    pub fn set(&self, port: Option<u16>) {
        self.port.store(port.unwrap_or(0), Ordering::SeqCst);
    }

    /// The key this device's `adbd` trusts, so that callers are spoken for; `None` passes their bytes as they are.
    pub fn set_key(&self, key: Option<Arc<athena_adb::AdbKey>>) {
        *self.key.lock().unwrap_or_else(|e| e.into_inner()) = key;
    }

    /// How this device looks for the port itself, when it was told none or nothing listens there any more. It blocks.
    pub fn set_finder(&self, finder: fn() -> Option<u16>) {
        let _ = self.finder.set(finder);
    }
}

impl AdbTarget for LiveAdbPort {
    fn address(&self) -> Option<SocketAddr> {
        match self.port.load(Ordering::SeqCst) {
            0 => None,
            port => Some(SocketAddr::new(IpAddr::from([127, 0, 0, 1]), port)),
        }
    }

    fn locate(&self) -> Option<SocketAddr> {
        let Some(finder) = self.finder.get() else {
            return self.address();
        };
        let _looking = self.looking.lock().unwrap_or_else(|e| e.into_inner());
        let known = self.address();
        if let Some(address) = known
            && std::net::TcpStream::connect_timeout(&address, ADB_DIAL_TIMEOUT).is_ok()
        {
            return known;
        }
        self.set(finder());
        self.address()
    }

    fn key(&self) -> Option<Arc<athena_adb::AdbKey>> {
        self.key.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Where this device's ADB daemon listens now, looked for if need be (see [`AdbTarget::locate`]).
pub async fn listening(target: Arc<dyn AdbTarget>) -> Option<SocketAddr> {
    let found = tokio::task::spawn_blocking(move || target.locate())
        .await
        .ok()
        .flatten();
    if found.is_none() {
        tracing::info!("this device's ADB daemon is not listening");
    }
    found
}

/// Serve one accepted tunnel connection until the caller leaves or its grant ends (see [`serve_granted`]).
pub async fn serve_connection(
    connection: Connection,
    permissions: Permissions,
    target: Arc<dyn AdbTarget>,
    slots: Arc<Semaphore>,
) {
    let capability = Capability::AdbTunnel;
    serve_granted(
        connection,
        permissions,
        capability,
        slots,
        move |tx, rx, permissions, principal| {
            let target = target.clone();
            async move {
                let Some(address) = listening(target.clone()).await else {
                    return;
                };
                // Ask again at the last moment before touching adbd, and once more when the socket exists: a revoke that
                // arrives after this stream was accepted must not leave a new connection to adbd behind. What cannot be closed
                // is a revoke landing between the second check and the next instruction; the connection-wide watch closes
                // everything it started a moment later.
                if !permissions.check(&principal, capability).is_allowed() {
                    return;
                }
                if let Some(key) = target.key() {
                    let spoken = athena_adb::speak_for(tokio::io::join(rx, tx), address, key).await;
                    if let Err(error) = spoken {
                        tracing::info!("speaking ADB for a caller ended: {error}");
                    }
                    return;
                }
                let Ok(Ok(socket)) =
                    tokio::time::timeout(ADB_DIAL_TIMEOUT, TcpStream::connect(address)).await
                else {
                    return;
                };
                if !permissions.check(&principal, capability).is_allowed() {
                    return;
                }
                let _ = pipe(socket, tx, rx).await;
            }
        },
    )
    .await;
}

/// Serve one accepted connection whose caller holds `capability`, until the caller leaves or its grant ends: every stream
/// it opens goes to `stream`, at most as many at once over all callers as `slots` allows.
///
/// The grant is checked when the caller arrives, and again whenever the permissions change and when a timed grant runs out.
/// Cutting is not best effort: the connection is closed, which ends every stream and, with them, whatever was started for
/// the caller. There is no timer when the grant never expires, so an idle session costs nothing.
pub(crate) async fn serve_granted<F, Fut>(
    connection: Connection,
    permissions: Permissions,
    capability: Capability,
    slots: Arc<Semaphore>,
    stream: F,
) where
    F: Fn(SendStream, RecvStream, Permissions, Principal) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let principal = principal_of(&connection);
    // Watch first, ask second: a change between the two is then seen as a change, never lost.
    let Some(mut changed) = open_session(&permissions, &principal, capability, || {}) else {
        connection.close(close::REFUSED.into(), b"not authorized");
        return;
    };
    let mut streams = JoinSet::new();
    loop {
        let expiry = permissions.seconds_left(&principal, capability);
        let ends = async move {
            match expiry {
                Some(seconds) => tokio::time::sleep(Duration::from_secs(seconds)).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            accepted = connection.accept_bi() => {
                let Ok((tx, rx)) = accepted else { return };
                // At capacity the stream is dropped, which resets it: the caller sees it close.
                let Ok(permit) = slots.clone().try_acquire_owned() else { continue };
                let work = stream(tx, rx, permissions.clone(), principal.clone());
                streams.spawn(async move {
                    let _permit = permit;
                    work.await;
                });
            }
            _ = changed.changed() => {}
            () = ends => {}
            Some(_) = streams.join_next(), if !streams.is_empty() => continue,
        }
        if !permissions.check(&principal, capability).is_allowed() {
            permissions.record_cut(&principal, capability);
            connection.close(close::REVOKED.into(), b"permission ended");
            return;
        }
    }
}

/// Begin a session: subscribe to permission changes, then admit. In this order a revoke that
/// lands at any point is either seen by the admission (and the session never starts) or arrives
/// as a change on the receiver. `after_subscribe` runs between the two steps, which is how a test
/// puts a revoke in exactly that window.
pub(crate) fn open_session(
    permissions: &Permissions,
    principal: &Principal,
    capability: Capability,
    after_subscribe: impl FnOnce(),
) -> Option<tokio::sync::watch::Receiver<u64>> {
    let changed = permissions.subscribe();
    after_subscribe();
    permissions.admit(principal, capability).then_some(changed)
}

/// Copy both directions, and end the whole session as soon as either side ends. Waiting for both
/// would leak a slot: a caller can leave while the device's adbd keeps its socket open for ever.
async fn pipe(
    socket: TcpStream,
    mut tx: iroh::endpoint::SendStream,
    mut rx: iroh::endpoint::RecvStream,
) -> std::io::Result<()> {
    let (mut local_read, mut local_write) = socket.into_split();
    let upstream = async {
        let mut buffer = vec![0_u8; COPY_BUFFER];
        loop {
            let count = local_read.read(&mut buffer).await?;
            if count == 0 {
                break;
            }
            tx.write_all(&buffer[..count]).await?;
        }
        let _ = tx.finish();
        std::io::Result::Ok(())
    };
    let downstream = async {
        let mut buffer = vec![0_u8; COPY_BUFFER];
        loop {
            let count = rx.read(&mut buffer).await.map_err(std::io::Error::other)?;
            let Some(count) = count else { break };
            local_write.write_all(&buffer[..count]).await?;
        }
        local_write.shutdown().await
    };
    tokio::pin!(upstream, downstream);
    tokio::select! {
        result = &mut upstream => {
            // The local side is done; give the other side a moment to drain what is in flight.
            let _ = tokio::time::timeout(DRAIN, &mut downstream).await;
            result
        }
        result = &mut downstream => result,
    }
}

/// How many pieces of what a stream carries went over `connection`, both ways. It stays the same while nothing uses it: what
/// only keeps the connection alive is not counted.
fn carried(connection: Option<&Connection>) -> u64 {
    connection.map_or(0, |connection| {
        let stats = connection.stats();
        stats.frame_tx.stream + stats.frame_rx.stream
    })
}

/// A local port that forwards to a remote device. Stopping it, or dropping it, frees the port and
/// closes the connection; sessions in flight end with it.
pub struct Forward {
    local: SocketAddr,
    task: Option<tokio::task::JoinHandle<()>>,
    connection: Arc<std::sync::Mutex<Option<Connection>>>,
}

impl Forward {
    /// The loopback address `adb connect` should be given.
    pub fn local(&self) -> SocketAddr {
        self.local
    }

    /// See [`carried`].
    pub fn carried(&self) -> u64 {
        carried(
            self.connection
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref(),
        )
    }

    /// Stop listening and close the connection. When this returns the port is free.
    pub async fn stop(mut self) {
        self.shutdown().await;
    }

    async fn shutdown(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
            let _ = task.await;
        }
        if let Some(connection) = self
            .connection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            connection.close(0u32.into(), b"done");
        }
    }
}

impl Drop for Forward {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if let Some(connection) = self
            .connection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            connection.close(0u32.into(), b"done");
        }
    }
}

/// Listen on `bind` (loopback only) and forward every local connection to `peer`.
///
/// The connection to the peer is made when the first local connection arrives and made again if it
/// closed, so a listener costs nothing until `adb` uses it.
pub async fn listen(
    endpoint: Endpoint,
    peer: impl Into<EndpointAddr>,
    bind: SocketAddr,
) -> Result<Forward, TunnelError> {
    if !bind.ip().is_loopback() {
        return Err(TunnelError::NotLoopback);
    }
    let listener = TcpListener::bind(bind).await.map_err(TunnelError::Listen)?;
    let local = listener.local_addr().map_err(TunnelError::Listen)?;
    let peer: EndpointAddr = peer.into();
    let connection = Arc::new(std::sync::Mutex::new(None::<Connection>));
    let shared = connection.clone();
    let task = tokio::spawn(async move {
        let mut sessions = JoinSet::new();
        loop {
            let socket = tokio::select! {
                accepted = listener.accept() => match accepted {
                    Ok((socket, _)) => socket,
                    Err(_) => break,
                },
                Some(_) = sessions.join_next(), if !sessions.is_empty() => continue,
            };
            let live = shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .filter(|c| c.close_reason().is_none())
                .cloned();
            let current = match live {
                Some(existing) => existing,
                None => match tokio::time::timeout(
                    CONNECT_TIMEOUT,
                    endpoint.connect(peer.clone(), ALPN_ADB),
                )
                .await
                {
                    Ok(Ok(fresh)) => {
                        *shared.lock().unwrap_or_else(|e| e.into_inner()) = Some(fresh.clone());
                        fresh
                    }
                    Ok(Err(error)) => {
                        tracing::warn!(%error, "could not reach the device");
                        continue;
                    }
                    Err(_) => {
                        tracing::warn!("the device did not answer in time");
                        continue;
                    }
                },
            };
            sessions.spawn(async move {
                if let Ok((tx, rx)) = current.open_bi().await {
                    let _ = pipe(socket, tx, rx).await;
                }
            });
        }
    });
    Ok(Forward {
        local,
        task: Some(task),
        connection,
    })
}

/// A remote device's ADB (or, [`Direct::shell`], a computer's commands) opened in this process, one stream at a time, with
/// no port on this device: for a client that speaks ADB itself (a phone controlling another), where a loopback port could be
/// used by any other app on it. The connection is made at the first stream and made again if it closed.
#[derive(Clone)]
pub struct Direct {
    endpoint: Endpoint,
    peer: EndpointAddr,
    alpn: &'static [u8],
    connection: Arc<tokio::sync::Mutex<Option<Connection>>>,
}

impl Direct {
    pub fn new(endpoint: Endpoint, peer: impl Into<EndpointAddr>) -> Self {
        Direct::with_alpn(endpoint, peer, ALPN_ADB)
    }

    /// The commands of the computer `peer` (see [`crate::shell`]).
    pub fn shell(endpoint: Endpoint, peer: impl Into<EndpointAddr>) -> Self {
        Direct::with_alpn(endpoint, peer, athena_api::ALPN_SHELL)
    }

    /// The named services of `peer` (see [`crate::service`]).
    pub fn services(endpoint: Endpoint, peer: impl Into<EndpointAddr>) -> Self {
        Direct::with_alpn(endpoint, peer, athena_api::ALPN_SERVICE)
    }

    fn with_alpn(endpoint: Endpoint, peer: impl Into<EndpointAddr>, alpn: &'static [u8]) -> Self {
        Direct {
            endpoint,
            peer: peer.into(),
            alpn,
            connection: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }

    /// Whether this is a computer's commands rather than a device's ADB.
    pub fn is_shell(&self) -> bool {
        self.alpn == athena_api::ALPN_SHELL
    }

    /// One ADB connection to the device, as a stream: what it says is what its `adbd` says (spoken for, see the module).
    pub async fn open(&self) -> Result<tokio::io::Join<RecvStream, SendStream>, Sentence> {
        let (tx, rx) = self.open_bi().await?;
        Ok(tokio::io::join(rx, tx))
    }

    /// One stream to the device, both ways.
    pub async fn open_bi(&self) -> Result<(SendStream, RecvStream), Sentence> {
        let connection = self.connected().await?;
        connection.open_bi().await.map_err(|error| {
            sentence!(
                "the device closed the connection: {reason}",
                reason = error.to_string()
            )
        })
    }

    /// The connection the streams are on: the one there is, or a new one.
    pub(crate) async fn connected(&self) -> Result<Connection, Sentence> {
        let mut slot = self.connection.lock().await;
        let live = slot
            .as_ref()
            .filter(|c| c.close_reason().is_none())
            .cloned();
        let connection = match live {
            Some(existing) => existing,
            None => {
                let fresh = tokio::time::timeout(
                    CONNECT_TIMEOUT,
                    self.endpoint.connect(self.peer.clone(), self.alpn),
                )
                .await
                .map_err(|_| sentence!("the device did not answer in time"))?
                .map_err(|error| {
                    sentence!(
                        "the device could not be reached: {reason}",
                        reason = error.to_string()
                    )
                })?;
                *slot = Some(fresh.clone());
                fresh
            }
        };
        Ok(connection)
    }

    /// See [`carried`]. Zero while the connection is being made.
    pub fn carried(&self) -> u64 {
        self.connection
            .try_lock()
            .map_or(0, |connection| carried(connection.as_ref()))
    }

    /// End the connection, and every stream on it.
    pub async fn close(&self) {
        if let Some(connection) = self.connection.lock().await.take() {
            connection.close(0u32.into(), b"done");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use athena_core::{Lifetime, PeerKey};

    const CAP: Capability = Capability::AdbTunnel;

    fn caller() -> Principal {
        Principal::peer(PeerKey::from_bytes([9; 32]))
    }

    #[test]
    fn a_revoke_between_watching_and_asking_stops_the_session_from_starting() {
        let permissions = Permissions::in_memory();
        permissions.grant(caller(), CAP, Lifetime::Always).unwrap();
        let session = open_session(&permissions, &caller(), CAP, || {
            permissions.revoke(&caller(), CAP).unwrap();
        });
        assert!(
            session.is_none(),
            "a session started on a grant that was already revoked"
        );
    }

    #[test]
    fn a_revoke_right_after_admission_reaches_the_session_as_a_change() {
        let permissions = Permissions::in_memory();
        permissions.grant(caller(), CAP, Lifetime::Always).unwrap();
        let session = open_session(&permissions, &caller(), CAP, || {}).expect("granted");
        assert!(!session.has_changed().unwrap());
        permissions.revoke(&caller(), CAP).unwrap();
        assert!(session.has_changed().unwrap(), "the revoke was lost");
    }

    #[test]
    fn nobody_is_admitted_without_a_grant_whatever_the_timing() {
        let permissions = Permissions::in_memory();
        assert!(open_session(&permissions, &caller(), CAP, || {}).is_none());
        let grant_in_window = open_session(&permissions, &caller(), CAP, || {
            permissions.grant(caller(), CAP, Lifetime::Always).unwrap();
        });
        // A grant that appears in the window is a real grant; the session starts and, having been
        // subscribed before it, is told about the change it already saw only through admission.
        assert!(grant_in_window.is_some());
    }
}
