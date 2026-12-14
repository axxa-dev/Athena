//! Whether a paired device is there and awake ([`ALPN_PRESENCE`](crate::protocol::ALPN_PRESENCE)).
//!
//! ```text
//!   caller                                   device
//!   (opens the connection)         ─▶
//!                                  ◀─      AWAKE or ASLEEP  (one byte, at once)
//!                                  ◀─      the byte again at every change, and every BEAT while nothing changes
//! ```
//!
//! The device opens one stream to the caller and only writes on it. A caller that hears nothing for [`SILENCE`] from a
//! device that said it is awake takes it as gone, as when the connection itself ends.
//!
//! A device that sleeps is left alone. It says `ASLEEP` once and no beat after it, and a caller that hears `ASLEEP` hangs
//! up, keeps the device as asleep and asks again after [`ASLEEP_AGAIN`], or sooner when it has a reason to (the device is
//! announced again on its network, or its person asks something of it). An open connection is not free for a phone that
//! sleeps: the path under it is kept alive every few seconds, which is most of what an idle host would send. A caller
//! that stays (an older one) is not sent away, and is told when the device wakes. A byte this version does not know is
//! passed over, as a newer device may say more. Only a caller the device has granted something to is answered; another is
//! closed with `REFUSED`, and a caller whose last grant ends while it listens is closed with `REVOKED`.
use std::time::Duration;

/// The device is there and its person may be using it.
pub const AWAKE: u8 = 0;
/// The device is there but sleeps: a phone's screen is off, a computer is suspending or its lid is closed.
pub const ASLEEP: u8 = 1;

/// How often the device says its state while nothing changes.
pub const BEAT: Duration = Duration::from_secs(10);
/// How long a caller waits for a word from a device that is awake before it takes the device as gone: three beats and a
/// little.
pub const SILENCE: Duration = Duration::from_secs(35);
/// How long a caller leaves a device that said it sleeps before it asks again.
pub const ASLEEP_AGAIN: Duration = Duration::from_secs(300);

/// The byte that says `asleep`.
pub fn word(asleep: bool) -> u8 {
    if asleep { ASLEEP } else { AWAKE }
}

/// What a byte says: asleep or awake, `None` for a byte this version does not know.
pub fn read(byte: u8) -> Option<bool> {
    match byte {
        AWAKE => Some(false),
        ASLEEP => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_read_back_and_an_unknown_byte_says_nothing() {
        assert_eq!(read(word(true)), Some(true));
        assert_eq!(read(word(false)), Some(false));
        assert_eq!(read(7), None);
        assert!(SILENCE > BEAT * 3);
    }
}
