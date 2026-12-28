//! Updates of an application: what a release of it is called, what it says, what proves that it is one, and how its
//! programs take the place of those that run.
//!
//! A release is a set of files, each named for what it is (`athena-0.1.0-dev.42-linux-x86_64.tar.gz`, see [`Build::file`]),
//! and one list of them, [`LIST`], in the form that `sha256sum` reads: one line for each file, and one for each file inside
//! an archive. That list is signed with the key of the channel it was published in, and nothing else about a release is
//! believed: where it was found, what is said beside it and how large it is only say where to look.
//!
//! An application holds the [`Publisher`] whose releases it takes. It asks what there is ([`listing`], [`newest`]), reads the
//! list ([`Publisher::open`]), fetches the one file that is for it ([`Release::artifact`]) and compares it ([`Digest`]).
//! A release is offered only where it is newer than what runs, so nobody can bring an older one back.
//!
//! Nothing here asks a server or says a word to a person: the application has its own way of doing both.
mod name;
#[cfg(feature = "programs")]
mod programs;
#[cfg(feature = "publish")]
pub mod publish;
mod signed;
mod whereabouts;

pub use name::{Build, Channel, Kind, Version};
#[cfg(feature = "programs")]
pub use programs::{Kept, NotReplaced, Programs};
pub use signed::{Artifact, Digest, Hash, Publisher, Refused, Release, Signed};
pub use whereabouts::{Follow, Found, listing, newest};

/// The list of the files of a release.
pub const LIST: &str = "SHA256SUMS";
/// Its signature: 64 bytes.
pub const SIGNATURE: &str = "SHA256SUMS.sig";
/// The most a list may be.
pub const MOST_LISTED: usize = 64 * 1024;
