//! Protocol names and the version this build speaks.

/// The version of the control messages. A host answers with the lower of its own and the
/// caller's, so a newer client can talk to an older host and say what it cannot do.
pub const PROTOCOL_VERSION: u16 = 1;

/// ADB over any network: raw TCP carried over QUIC streams to the host's own ADB port.
pub const ALPN_ADB: &[u8] = b"athena/adb/1";

/// Capability discovery: what this host would let the caller do.
pub const ALPN_CONTROL: &[u8] = b"athena/control/1";

/// Pairing two devices near each other: both screens show a code made from both keys and fresh numbers of each side, and
/// both people say whether the two are the same (see the `pair` messages).
pub const ALPN_PAIR: &[u8] = b"athena/pair/1";

/// Commands on a computer: one stream per command, which carries the command one way and what it prints, then how it
/// ended, the other (see the `shell` module).
pub const ALPN_SHELL: &[u8] = b"athena/shell/1";

/// Whether a paired device is there and awake: the device says it on a stream of its own for as long as the caller stays
/// (see the `presence` module).
pub const ALPN_PRESENCE: &[u8] = b"athena/presence/1";

/// Who a device says it is, changed from a device it lets in: one request, one answer (see `card::Change`). The name and
/// picture are the device's own, kept there; nothing a caller keeps about another device is edited by hand.
pub const ALPN_CARD: &[u8] = b"athena/card/1";

/// Another program's own stream: the caller names a service this host's person registered and allowed it, and from then on
/// the bytes are that program's (see the `service` module).
pub const ALPN_SERVICE: &[u8] = b"athena/service/1";
