//! What a release and its files are called.
use std::fmt;

/// A version as it is written in every project: `0.1.0`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Reads one, which is written in one way only.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(whole);
        let version = Self(small(parts.next()?)?, small(parts.next()?)?, small(parts.next()?)?);
        parts.next().is_none().then_some(version)
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// A whole number without a sign and without zeros before it.
fn whole(text: &str) -> Option<u64> {
    let plain =
        !text.is_empty() && text.bytes().all(|sign| sign.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    plain.then(|| text.parse().ok())?
}
fn small(number: Option<u64>) -> Option<u32> {
    number?.try_into().ok()
}

/// Whom a release is for. Each has a key of its own.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Channel {
    /// While it is made.
    Dev,
    /// Before it is finished.
    Pre,
    /// For everybody.
    Stable,
}
impl Channel {
    /// All of them.
    pub const ALL: [Self; 3] = [Self::Dev, Self::Pre, Self::Stable];
    /// As it stands in a name.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Pre => "pre",
            Self::Stable => "stable",
        }
    }
    /// The one that is called so.
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|channel| channel.id() == id)
    }
}

/// One release. The number counts all of them, whatever their channel: a greater one is a newer one.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Build {
    /// The version of the project.
    pub version: Version,
    /// Whom it is for.
    pub channel: Channel,
    /// Which one it is, from 1.
    pub number: u64,
}
impl Build {
    /// What a program was built as: its version, and `dev.42` where that was said when it was built. None for one that
    /// somebody built by hand, which is no release and has none that is newer.
    pub fn of(version: &str, release: Option<&str>) -> Option<Self> {
        let (channel, number) = release?.split_once('.')?;
        Some(Self {
            version: Version::parse(version)?,
            channel: Channel::parse(channel)?,
            number: whole(number).filter(|number| *number > 0)?,
        })
    }
    /// Reads what it is called: `0.1.0-dev.42`.
    pub fn parse(text: &str) -> Option<Self> {
        let (version, release) = text.split_once('-')?;
        Self::of(version, Some(release))
    }
    /// The tag it is published under: `v0.1.0-dev.42`.
    pub fn tag(self) -> String {
        format!("v{self}")
    }
    /// Reads such a tag.
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::parse(tag.strip_prefix('v')?)
    }
    /// What its file for a system is called: `athena-0.1.0-dev.42-linux-x86_64.tar.gz`.
    pub fn file(self, product: &str, system: &str, processor: &str, kind: Kind) -> String {
        format!("{product}-{self}-{system}-{processor}{}", kind.ending())
    }
}
impl fmt::Display for Build {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}.{}", self.version, self.channel.id(), self.number)
    }
}

/// How a file takes the place of what runs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// The programs in one folder.
    Archive,
    /// A package that Android installs.
    Package,
}
impl Kind {
    const ALL: [Self; 2] = [Self::Archive, Self::Package];
    /// How the name of such a file ends.
    pub const fn ending(self) -> &'static str {
        match self {
            Self::Archive => ".tar.gz",
            Self::Package => ".apk",
        }
    }
}

/// What the name of a file says.
#[derive(PartialEq, Eq, Debug)]
pub(crate) struct Named<'a> {
    pub build: Build,
    pub system: &'a str,
    pub processor: &'a str,
    pub kind: Kind,
}
impl<'a> Named<'a> {
    /// Reads the name of a file of `product`. None for one that this version does not know what to do with: a later release
    /// may have more kinds of files, and is no worse for that.
    pub fn read(product: &str, file: &'a str) -> Option<Self> {
        let rest = file.strip_prefix(product)?.strip_prefix('-')?;
        let kind = Kind::ALL.into_iter().find(|kind| rest.ends_with(kind.ending()))?;
        let mut parts = rest.strip_suffix(kind.ending())?.splitn(4, '-');
        let (version, release) = (parts.next()?, parts.next()?);
        let build = Build::of(version, Some(release))?;
        let (system, processor) = (parts.next()?, parts.next()?);
        let word = |word: &str| {
            let sign = |sign: u8| sign.is_ascii_lowercase() || sign.is_ascii_digit() || sign == b'_';
            !word.is_empty() && word.bytes().all(sign)
        };
        (word(system) && word(processor)).then_some(Self { build, system, processor, kind })
    }
}

/// Whether `name` is only the name of a file: no way to another folder, nothing hidden and nothing that a terminal or a
/// system reads as something else.
pub(crate) fn is_plain(name: &str) -> bool {
    let sign = |sign: u8| sign.is_ascii_alphanumeric() || matches!(sign, b'.' | b'-' | b'_' | b'+');
    (1..=128).contains(&name.len()) && !name.starts_with(['.', '-']) && name.bytes().all(sign)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_called_one_thing_only() {
        let build = Build::of("0.1.0", Some("dev.42")).unwrap();
        assert_eq!(build.tag(), "v0.1.0-dev.42");
        assert_eq!(Build::from_tag("v0.1.0-dev.42"), Some(build));
        for wrong in [
            "0.1.0-dev.42",
            "v0.1-dev.42",
            "v0.01.0-dev.42",
            "v0.1.0-dev.042",
            "v0.1.0-dev.0",
            "v0.1.0-dev",
            "v0.1.0-dev.42.1",
            "v0.1.0-nightly.42",
            "v0.1.0-dev.+42",
            "v0.1.0-dev. 42",
            "v0.1.0-dev.99999999999999999999",
        ] {
            assert_eq!(Build::from_tag(wrong), None, "{wrong}");
        }
        assert_eq!(Build::of("0.1.0", None), None, "one that was built by hand");
    }

    #[test]
    fn a_file_says_what_it_is_and_one_that_is_not_known_says_nothing() {
        let build = Build::of("0.1.0", Some("stable.7")).unwrap();
        let file = build.file("athena", "linux", "x86_64", Kind::Archive);
        assert_eq!(file, "athena-0.1.0-stable.7-linux-x86_64.tar.gz");
        let named = Named { build, system: "linux", processor: "x86_64", kind: Kind::Archive };
        assert_eq!(Named::read("athena", &file), Some(named));
        assert_eq!(Named::read("minerva", &file), None);
        for other in [
            "athena-0.1.0-stable.7-linux-x86_64.flatpak",
            "athena-0.1.0-stable.7-android-arm64_v8a-debug.apk",
            "athena-0.1.0-stable.7-linux.tar.gz",
            "athena-0.1.0-stable.7-../x-x86_64.tar.gz",
        ] {
            assert_eq!(Named::read("athena", other), None, "{other}");
        }
    }

    #[test]
    fn only_the_name_of_a_file_is_one() {
        assert!(is_plain("athena-desktop.exe") && is_plain("libc++_shared.so"));
        for wrong in ["", ".", "..", ".hidden", "-rf", "a/b", "a\\b", "a b", "a\nb", "ă"] {
            assert!(!is_plain(wrong), "{wrong:?}");
        }
    }
}
