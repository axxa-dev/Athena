//! The accept loop: one acceptor for every protocol, routed by the protocol the handshake agreed.
//!
//! iroh hands every connection to a single acceptor, so two loops on one endpoint would steal each
//! other's callers. Routing therefore happens here, in one place.
use crate::{Permissions, card_change, control, pair, presence, service, tunnel};
use athena_api::{
    ALPN_ADB, ALPN_CARD, ALPN_CONTROL, ALPN_PAIR, ALPN_PRESENCE, ALPN_SERVICE, ALPN_SHELL,
    Capability, close,
};
use iroh::{Endpoint, endpoint::Connection};
use std::{collections::VecDeque, sync::Arc, time::Duration};
use tokio::{
    sync::{Semaphore, watch},
    task::JoinSet,
};

/// Connections served at once. A caller beyond them is told the host is busy, once its handshake has ended.
pub const MAX_CONNECTIONS: usize = 16;
/// Presence connections held at once, apart from the others: each paired device keeps one open for as long as it follows
/// this one, which must never leave the work (pairing, commands, ADB) without room.
pub const MAX_FOLLOWERS: usize = 64;
const HANDSHAKE: Duration = Duration::from_secs(45);
/// Handshakes under way at once, counted apart from the connections served. A caller that went away after its first
/// packet holds one until [`HANDSHAKE`] is over, and a device that was stopped for a while (a phone its battery manager
/// froze) finds many of them at once when it runs again: counted with the connections, they left no room for anyone
/// who was there, for as long as that takes. When there is no room here, the oldest gives way to the newest, which is
/// the one most likely to be there still.
pub const MAX_HANDSHAKES: usize = 32;

/// A running host. Dropping it stops accepting; [`close`](Host::close) also closes the endpoint.
pub struct Host {
    endpoint: Endpoint,
    task: tokio::task::JoinHandle<()>,
    /// Whether this device sleeps, as the paired devices that follow it are told (see [`crate::presence`]).
    asleep: watch::Sender<bool>,
    /// Whether a device is paired from anywhere, not on this device's own network only (see
    /// [`Host::pair_from_anywhere`]).
    anywhere: Arc<std::sync::atomic::AtomicBool>,
}

/// What a host offers a paired device.
#[derive(Clone)]
enum Offer {
    /// Its ADB, at this target; without one the tunnel protocol answers "unavailable". A phone.
    Adb(Option<Arc<dyn tunnel::AdbTarget>>),
    /// Commands run as the person signed in, as `ssh` does. A computer.
    #[cfg_attr(not(feature = "shell"), allow(dead_code))]
    Shell,
}

impl Offer {
    /// What pairing with this host allows.
    fn paired(&self) -> Capability {
        match self {
            Offer::Adb(_) => Capability::AdbTunnel,
            Offer::Shell => Capability::Shell,
        }
    }
}

impl Host {
    /// Start serving a phone on `endpoint`. `adb` is where this device's ADB daemon listens; without it the tunnel protocol
    /// answers "unavailable". Pairing with it allows its ADB.
    pub fn start(
        endpoint: Endpoint,
        permissions: Permissions,
        adb: Option<Arc<dyn tunnel::AdbTarget>>,
    ) -> Host {
        Host::serve(endpoint, permissions, Offer::Adb(adb))
    }

    /// Start serving a computer on `endpoint`: a paired device runs commands here as the person signed in
    /// ([`crate::shell`]). Pairing with it allows that.
    #[cfg(feature = "shell")]
    pub fn start_shell(endpoint: Endpoint, permissions: Permissions) -> Host {
        Host::serve(endpoint, permissions, Offer::Shell)
    }

    fn serve(endpoint: Endpoint, permissions: Permissions, offer: Offer) -> Host {
        let accept_endpoint = endpoint.clone();
        let own = endpoint.id();
        let (asleep, watching) = watch::channel(false);
        let anywhere = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let far = anywhere.clone();
        let task = tokio::spawn(async move {
            let connections = Arc::new(Semaphore::new(MAX_CONNECTIONS));
            let followers = Arc::new(Semaphore::new(MAX_FOLLOWERS));
            let streams = Arc::new(Semaphore::new(tunnel::MAX_STREAMS));
            let mut handshakes: JoinSet<Option<Connection>> = JoinSet::new();
            // The handshakes under way, oldest first.
            let mut waiting: VecDeque<tokio::task::AbortHandle> = VecDeque::new();
            let mut jobs = JoinSet::new();
            loop {
                tokio::select! {
                    incoming = accept_endpoint.accept() => {
                        let Some(incoming) = incoming else { break };
                        waiting.retain(|handshake| !handshake.is_finished());
                        if waiting.len() >= MAX_HANDSHAKES
                            && let Some(oldest) = waiting.pop_front()
                        {
                            oldest.abort();
                        }
                        waiting.push_back(handshakes.spawn(async move {
                            tokio::time::timeout(HANDSHAKE, incoming).await.ok()?.ok()
                        }));
                    }
                    Some(shaken) = handshakes.join_next(), if !handshakes.is_empty() => {
                        // Ended by its time, by the caller, or because it gave way: nothing to serve.
                        let Ok(Some(connection)) = shaken else { continue };
                        let Ok(permit) = connections.clone().try_acquire_owned() else {
                            tracing::warn!("{MAX_CONNECTIONS} connections are served: a caller was told the host is busy");
                            connection.close(close::BUSY.into(), b"busy");
                            continue;
                        };
                        let (permissions, offer, streams, watching, followers, far) = (
                            permissions.clone(),
                            offer.clone(),
                            streams.clone(),
                            watching.clone(),
                            followers.clone(),
                            far.clone(),
                        );
                        jobs.spawn(async move {
                            let permit = permit;
                            let alpn = connection.alpn().to_vec();
                            if alpn == ALPN_ADB {
                                match offer {
                                    Offer::Adb(Some(target)) => {
                                        tunnel::serve_connection(connection, permissions, target, streams).await;
                                    }
                                    _ => connection.close(close::UNAVAILABLE.into(), b"adb unavailable"),
                                }
                            } else if alpn == ALPN_SHELL {
                                match offer {
                                    #[cfg(feature = "shell")]
                                    Offer::Shell => crate::shell::serve_connection(connection, permissions, streams).await,
                                    _ => connection.close(close::UNAVAILABLE.into(), b"no commands here"),
                                }
                            } else if alpn == ALPN_CONTROL {
                                control::serve_connection(connection, permissions).await;
                            } else if alpn == ALPN_SERVICE {
                                service::serve_connection(connection, permissions).await;
                            } else if alpn == ALPN_CARD {
                                card_change::serve_connection(connection, permissions).await;
                            } else if alpn == ALPN_PRESENCE {
                                // Held from the followers' room, and the room of the work given back.
                                let Ok(following) = followers.try_acquire_owned() else {
                                    connection.close(close::BUSY.into(), b"busy");
                                    return;
                                };
                                drop(permit);
                                let _following = following;
                                presence::serve_connection(connection, permissions, watching).await;
                            } else if alpn == ALPN_PAIR {
                                let anywhere = far.load(std::sync::atomic::Ordering::Relaxed);
                                pair::serve_connection(connection, permissions, own, offer.paired(), anywhere).await;
                            } else {
                                connection.close(close::PROTOCOL.into(), b"unknown protocol");
                            }
                        });
                    }
                    Some(_) = jobs.join_next(), if !jobs.is_empty() => {}
                }
            }
        });
        Host {
            endpoint,
            task,
            asleep,
            anywhere,
        }
    }

    /// Let a device pair with this one from anywhere, as a host that is reached from anywhere does; `false`, the way a
    /// host starts, keeps pairing to this device's own network, as one that is reached there only does.
    pub fn pair_from_anywhere(&self, anywhere: bool) {
        self.anywhere
            .store(anywhere, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// Say whether this device sleeps to every paired device that follows it; the same word twice says nothing new.
    pub fn set_asleep(&self, asleep: bool) {
        self.asleep.send_if_modified(|now| {
            let changed = *now != asleep;
            *now = asleep;
            changed
        });
    }

    /// Stop accepting, end every session and close the endpoint.
    pub async fn close(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
        self.endpoint.close().await;
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.task.abort();
    }
}
