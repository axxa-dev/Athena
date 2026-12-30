//! Athena's network side: identity, the encrypted transport, persisted permissions, and the two
//! protocols a host serves. Nothing here knows about an interface; the command line, a window and
//! an Android service all drive the same [`Host`] and the same [`Permissions`].
//!
//! Nothing starts by itself. Binding an endpoint, serving and dialling are explicit calls, so a
//! process that only edits permissions or prints its identity opens no socket.
pub mod card_change;
mod cards;
pub mod control;
pub mod discovery;
pub mod endpoint;
pub mod host;
pub mod identity;
#[cfg(feature = "shell")]
pub mod outside;
pub mod pair;
pub mod permissions;
pub mod presence;
pub mod service;
pub mod shell;
pub mod store;
pub mod tunnel;
pub mod web;

use athena_api::{Sentence, sentence};
pub use endpoint::{
    Network, NetworkError, Reach, bind, bind_on, direct, listening_port, local_addresses, nearby,
    valid_relay_url,
};
pub use host::Host;
pub use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey, Watcher};
pub use permissions::Permissions;

use athena_core::{PeerKey, Principal};

/// The principal a connection belongs to: the key the handshake proved, never a claimed one.
pub fn principal_of(connection: &iroh::endpoint::Connection) -> Principal {
    Principal::peer(peer_key(connection.remote_id()))
}

pub fn peer_key(id: EndpointId) -> PeerKey {
    PeerKey::from_bytes(*id.as_bytes())
}

/// The endpoint a key names, or why the bytes are not a valid public key.
pub fn endpoint_id(key: &PeerKey) -> Result<EndpointId, Sentence> {
    EndpointId::from_bytes(key.as_bytes()).map_err(|_| sentence!("that is not a valid device key"))
}
