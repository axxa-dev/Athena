//! The list of a release, and what proves that it is its publisher's.
use crate::{
    Build, Channel, Kind, MOST_LISTED,
    name::{Named, is_plain},
};
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest as _, Sha256};
use std::{collections::BTreeMap, fmt, io};

/// The SHA-256 of a file.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hash(pub [u8; 32]);
impl Hash {
    /// Reads one as it stands in a list: 64 signs, in small letters.
    fn read(text: &str) -> Option<Self> {
        let digit = |sign: u8| match sign {
            b'0'..=b'9' => Some(sign - b'0'),
            b'a'..=b'f' => Some(sign - b'a' + 10),
            _ => None,
        };
        let (pairs, rest) = text.as_bytes().as_chunks::<2>();
        if pairs.len() != 32 || !rest.is_empty() {
            return None;
        }
        let mut hash = [0; 32];
        for (byte, [high, low]) in hash.iter_mut().zip(pairs) {
            *byte = digit(*high)? << 4 | digit(*low)?;
        }
        Some(Self(hash))
    }
}
impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}
impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Reckons the [`Hash`] of what is written into it.
#[derive(Clone, Default)]
pub struct Digest(Sha256);
impl Digest {
    /// Of everything that was written.
    pub fn hash(self) -> Hash {
        Hash(self.0.finalize().into())
    }
}
impl io::Write for Digest {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A list and its signature, as they were fetched.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Signed {
    /// What is in [`LIST`](crate::LIST).
    pub list: Vec<u8>,
    /// What is in [`SIGNATURE`](crate::SIGNATURE).
    pub signature: Vec<u8>,
}

/// Why a list is no release.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// The publisher did not sign it, or has no key yet for the channel it names.
    NotSigned,
    /// It is not written as a list is.
    Unreadable,
}
impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotSigned => "the list is not signed by the publisher",
            Self::Unreadable => "the list cannot be read",
        })
    }
}
impl std::error::Error for Refused {}

/// Who makes the releases of an application.
#[derive(Clone, Copy, Debug)]
pub struct Publisher {
    /// What the names of its files begin with: `athena`.
    pub product: &'static str,
    /// The key of each channel that has one. Nothing that is published in another is believed.
    pub keys: &'static [(Channel, [u8; 32])],
}
impl Publisher {
    /// What a signature is of: a list of this application, and nothing else that was ever signed with the same key.
    pub(crate) fn signed_text(product: &str, list: &[u8]) -> Vec<u8> {
        [format!("{product}-sums-v1\n").as_bytes(), list].concat()
    }
    /// Whether there is a key for this channel.
    pub fn has_key(&self, channel: Channel) -> bool {
        self.keys.iter().any(|(one, _)| *one == channel)
    }
    /// What a list says, if the publisher signed it.
    pub fn open(&self, signed: &Signed) -> Result<Release, Refused> {
        if signed.list.len() > MOST_LISTED {
            return Err(Refused::Unreadable);
        }
        let list = std::str::from_utf8(&signed.list).map_err(|_| Refused::Unreadable)?;
        // Nothing is believed yet: this only says which key it has to be signed with.
        let mut names = list.lines().filter_map(|line| line.split_once("  "));
        let said = names.find_map(|(_, file)| Named::read(self.product, file));
        let channel = said.ok_or(Refused::Unreadable)?.build.channel;
        let key = self.keys.iter().find(|(one, _)| *one == channel).map(|(_, key)| key);
        let key = VerifyingKey::from_bytes(key.ok_or(Refused::NotSigned)?).map_err(|_| Refused::NotSigned)?;
        let signature = Signature::from_slice(&signed.signature).map_err(|_| Refused::NotSigned)?;
        let text = Self::signed_text(self.product, &signed.list);
        key.verify_strict(&text, &signature).map_err(|_| Refused::NotSigned)?;
        Release::read(self.product, channel, list).ok_or(Refused::Unreadable)
    }
}

/// A release that its publisher signed, and nothing of it that was not signed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Release {
    /// Which one it is.
    pub build: Build,
    artifacts: Vec<Artifact>,
}
/// One file of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Artifact {
    /// What it is called where it is fetched.
    pub file: String,
    /// What it must be.
    pub hash: Hash,
    /// The files in an archive, by their names.
    pub inside: BTreeMap<String, Hash>,
    system: String,
    processor: String,
    kind: Kind,
}
impl Release {
    fn read(product: &str, channel: Channel, list: &str) -> Option<Self> {
        let mut artifacts: Vec<Artifact> = Vec::new();
        let mut inside = Vec::new();
        let mut which = None;
        for line in list.strip_suffix('\n')?.split('\n') {
            let (hash, file) = line.split_once("  ")?;
            let hash = Hash::read(hash)?;
            if let Some((archive, name)) = file.split_once('/') {
                inside.push((archive, name, hash));
                continue;
            }
            // Of a kind that a later version knows.
            let Some(named) = Named::read(product, file) else { continue };
            if *which.get_or_insert(named.build) != named.build || artifacts.iter().any(|one| one.file == file) {
                return None;
            }
            artifacts.push(Artifact {
                file: file.to_owned(),
                hash,
                inside: BTreeMap::new(),
                system: named.system.to_owned(),
                processor: named.processor.to_owned(),
                kind: named.kind,
            });
        }
        for (archive, name, hash) in inside {
            let of = |one: &&mut Artifact| one.file.strip_suffix(Kind::Archive.ending()) == Some(archive);
            let Some(artifact) = artifacts.iter_mut().find(of) else { continue };
            if !is_plain(name) || artifact.inside.insert(name.to_owned(), hash).is_some() {
                return None;
            }
        }
        let build = which.filter(|build| build.channel == channel)?;
        Some(Self { build, artifacts })
    }
    /// The file for a system and its processor.
    pub fn artifact(&self, system: &str, processor: &str, kind: Kind) -> Option<&Artifact> {
        let fits = |one: &&Artifact| one.system == system && one.processor == processor && one.kind == kind;
        self.artifacts.iter().find(fits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::io::Write;

    const DEV: [u8; 32] = [7; 32];
    const OTHER: [u8; 32] = [8; 32];
    fn publisher() -> Publisher {
        let public = |seed: &[u8; 32]| SigningKey::from_bytes(seed).verifying_key().to_bytes();
        let keys = vec![(Channel::Dev, public(&DEV)), (Channel::Stable, public(&OTHER))];
        Publisher { product: "athena", keys: keys.leak() }
    }
    fn sign(seed: [u8; 32], product: &str, list: &str) -> Signed {
        let signature = SigningKey::from_bytes(&seed).sign(&Publisher::signed_text(product, list.as_bytes()));
        Signed { list: list.as_bytes().to_vec(), signature: signature.to_bytes().to_vec() }
    }
    fn hash(of: &str) -> Hash {
        let mut digest = Digest::default();
        digest.write_all(of.as_bytes()).unwrap();
        digest.hash()
    }
    fn list(channel: &str) -> String {
        let stem = format!("athena-0.1.0-{channel}.42-linux-x86_64");
        format!(
            "{}  {stem}.tar.gz\n{}  {stem}/athena\n{}  {stem}/athena-desktop\n{}  athena-0.1.0-{channel}.42-android-arm64_v8a.apk\n",
            hash("archive"),
            hash("athena"),
            hash("window"),
            hash("package"),
        )
    }

    #[test]
    fn a_hash_is_written_and_read_the_same() {
        let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(hash("").to_string(), empty);
        assert_eq!(Hash::read(empty), Some(hash("")));
        for wrong in ["", &empty[1..], &empty.to_uppercase(), &format!("{empty}0"), &empty.replace('e', "g")] {
            assert_eq!(Hash::read(wrong), None);
        }
    }

    #[test]
    fn what_the_publisher_signed_says_which_file_is_for_whom() {
        let release = publisher().open(&sign(DEV, "athena", &list("dev"))).unwrap();
        assert_eq!(release.build.to_string(), "0.1.0-dev.42");
        let linux = release.artifact("linux", "x86_64", Kind::Archive).unwrap();
        assert_eq!((linux.hash, linux.inside.len()), (hash("archive"), 2));
        assert_eq!(linux.inside["athena-desktop"], hash("window"));
        let phone = release.artifact("android", "arm64_v8a", Kind::Package).unwrap();
        assert!(phone.inside.is_empty());
        assert_eq!(release.artifact("linux", "aarch64", Kind::Archive), None);
    }

    #[test]
    fn nothing_else_is_believed() {
        let publisher = publisher();
        let good = sign(DEV, "athena", &list("dev"));
        let mut changed = good.clone();
        let last = changed.list.len() - 10;
        changed.list[last] ^= 1;
        assert_eq!(publisher.open(&changed), Err(Refused::NotSigned));
        // The key of one channel is not that of another, and a channel without one has no releases.
        assert_eq!(publisher.open(&sign(DEV, "athena", &list("stable"))), Err(Refused::NotSigned));
        assert_eq!(publisher.open(&sign(DEV, "athena", &list("pre"))), Err(Refused::NotSigned));
        // What was signed for another application with the same key.
        assert_eq!(publisher.open(&sign(DEV, "minerva", &list("dev"))), Err(Refused::NotSigned));
        let short = Signed { signature: good.signature[1..].to_vec(), ..good };
        assert_eq!(publisher.open(&short), Err(Refused::NotSigned));
    }

    #[test]
    fn a_list_that_contradicts_itself_is_none() {
        let publisher = publisher();
        let good = list("dev");
        let (first, line) = (good.lines().next().unwrap(), format!("{}  ", hash("x")));
        for wrong in [
            good.trim_end().to_owned(),
            format!("{good}{first}\n"),
            format!("{good}{line}athena-0.1.0-dev.43-windows-x86_64.tar.gz\n"),
            format!("{good}{line}athena-0.1.0-dev.42-linux-x86_64/../athena\n"),
            format!("{good}{line}athena-0.1.0-dev.42-linux-x86_64/athena\n"),
            format!("{good}\n"),
            format!("{good}short  file\n"),
        ] {
            assert_eq!(publisher.open(&sign(DEV, "athena", &wrong)), Err(Refused::Unreadable), "{wrong}");
        }
        // A kind of file that this version has never heard of is no reason to miss the rest.
        let later = format!("{good}{line}athena-0.1.0-dev.42-linux-x86_64.flatpak\n");
        assert!(publisher.open(&sign(DEV, "athena", &later)).is_ok());
    }
}
