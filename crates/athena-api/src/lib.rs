//! The Athena contract, shared by every host and every client.
//!
//! This crate is the only part of Athena that is platform agnostic by design: it names the
//! protocols, the capabilities a host can offer and the bounded frames the control protocol
//! speaks. It holds no I/O, no transport and no operating-system handle. A host backend (the
//! Android server, a desktop service) and a client (the command line, an interface, a library in
//! another language) agree on this and on nothing else.
pub mod capability;
pub mod card;
pub mod close;
pub mod diagnostics;
pub mod frame;
pub mod message;
pub mod pair;
pub mod presence;
pub mod protocol;
pub mod sentence;
pub mod service;
pub mod shell;

pub use capability::{Audience, Capability, Risk};
pub use card::Card;
pub use languages::{self, Words};
pub use protocol::{
    ALPN_ADB, ALPN_CARD, ALPN_CONTROL, ALPN_PAIR, ALPN_PRESENCE, ALPN_SERVICE, ALPN_SHELL,
    PROTOCOL_VERSION,
};
pub use sentence::{Said, Sentence, Speech};
pub use service::ServiceName;
