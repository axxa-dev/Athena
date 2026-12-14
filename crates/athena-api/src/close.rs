//! Close codes a host sends. Every refusal reason shares [`REFUSED`] so a stranger cannot tell
//! which rule applied; the others are for a caller that is already known.

/// The caller is not allowed: no grant, an expired grant or a protocol that is switched off.
pub const REFUSED: u32 = 1;
/// The host does not offer this protocol right now (for example no ADB port is known).
pub const UNAVAILABLE: u32 = 2;
/// The host is serving as many callers as it allows.
pub const BUSY: u32 = 3;
/// The caller was allowed and no longer is: its grant was revoked or ran out while it was connected.
pub const REVOKED: u32 = 4;
/// The caller sent something this host does not accept.
pub const PROTOCOL: u32 = 5;
