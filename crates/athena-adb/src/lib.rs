//! The phone's own ADB, reached from the phone itself: what lets Athena start its privileged process without a computer, as
//! Shizuku and Stellar do. [`pair`] gives the phone's `adbd` this app's key in exchange for the code of the "Pair device with
//! pairing code" dialog; [`client::AdbConnection`] then connects with that key and runs the start command as the shell user;
//! [`speak_for`] lets a device the person allowed use that same trust, so it needs no pairing of its own.
//!
//! Written from the protocol (AOSP `adb`, BoringSSL's SPAKE2) with the Kotlin of Shizuku-Next (Apache-2.0) as a reference for
//! the order of the steps; no code was copied. Nothing here knows Android: the tests run on a desktop, and one of them proves the
//! pairing against the real `adb` client.
pub mod client;
pub mod exec;
pub mod key;
pub mod pair;
pub mod proxy;
pub mod spake2;
mod tls;
mod wire;

pub use client::{AdbConnection, AdbError, offers_tls};
pub use key::{AdbKey, KeyError};
pub use pair::{PairError, pair};
pub use proxy::speak_for;

/// Fill `bytes` from the operating system's secure random source.
pub(crate) fn fill_random(bytes: &mut [u8]) {
    use ring::rand::SecureRandom;
    // The system source does not fail on the systems this runs on; if it ever did, nothing secret could be made.
    ring::rand::SystemRandom::new()
        .fill(bytes)
        .expect("the system's random source is available");
}

pub(crate) fn random_64() -> [u8; 64] {
    let mut bytes = [0u8; 64];
    fill_random(&mut bytes);
    bytes
}
