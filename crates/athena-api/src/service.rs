//! A named service: another program's own stream to a paired device ([`ALPN_SERVICE`](crate::ALPN_SERVICE)).
//!
//! The caller opens a stream and sends one frame, [`Ask`]. The host answers with the byte [`OPEN`], or resets the stream with
//! a close code. After that byte the stream is the program's, in both directions, and Athena reads nothing in it.
use crate::sentence;
use crate::sentence::Sentence;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// The most characters of a service's name.
pub const MAX_NAME: usize = 32;
/// What a host says once the program is reached.
pub const OPEN: u8 = 0;
/// The most bytes of a [`Caller`] line, with its end.
pub const MAX_LINE: usize = 4096;
/// How a service is called among what a host offers (`Welcome.offered`): this, and its name.
const OFFERED: &str = "service:";

/// What a service is called: small letters, digits and `-`, beginning with a letter.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ServiceName(String);

impl ServiceName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// The word for it in `Welcome.offered`.
    pub fn offered(&self) -> String {
        format!("{OFFERED}{}", self.0)
    }
    /// The service that such a word names, if it names one.
    pub fn from_offered(word: &str) -> Option<Self> {
        word.strip_prefix(OFFERED)?.parse().ok()
    }
}
impl FromStr for ServiceName {
    type Err = Sentence;
    fn from_str(text: &str) -> Result<Self, Sentence> {
        let sign = |sign: u8| sign.is_ascii_lowercase() || sign.is_ascii_digit() || sign == b'-';
        let good = text.len() <= MAX_NAME
            && text.starts_with(|first: char| first.is_ascii_lowercase())
            && text.bytes().all(sign);
        good.then(|| Self(text.to_owned())).ok_or(sentence!(
            "a service is called with small letters, digits and -, a letter first, {most} at most",
            most = MAX_NAME
        ))
    }
}
impl TryFrom<String> for ServiceName {
    type Error = Sentence;
    fn try_from(text: String) -> Result<Self, Sentence> {
        text.parse()
    }
}
impl From<ServiceName> for String {
    fn from(name: ServiceName) -> String {
        name.0
    }
}
impl fmt::Display for ServiceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The one frame a caller sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    pub service: ServiceName,
}

/// Who calls, as a program that wants to know is told before the caller's first byte: one line of JSON. A later version may
/// say more, so a program passes over what it does not know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caller {
    pub version: u16,
    /// The key the connection proved: what the program decides by.
    pub key: String,
    /// What the device calls itself. A claim, to be shown and nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}
impl Caller {
    /// The line with its end. A name for which there is no room is left out.
    pub fn line(&self) -> Vec<u8> {
        let written = |caller: &Self| {
            let mut line = serde_json::to_vec(caller).expect("a caller always serializes");
            line.push(b'\n');
            line
        };
        let line = written(self);
        if line.len() <= MAX_LINE {
            return line;
        }
        written(&Self {
            name: None,
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_plain_and_is_told_apart_from_a_capability() {
        let name: ServiceName = "my-db2".parse().unwrap();
        assert_eq!(ServiceName::from_offered(&name.offered()), Some(name));
        assert_eq!(ServiceName::from_offered("shell"), None);
        for wrong in [
            "",
            "-a",
            "2a",
            "A",
            "a b",
            "a/b",
            "a\n",
            &"a".repeat(MAX_NAME + 1),
        ] {
            assert!(wrong.parse::<ServiceName>().is_err(), "{wrong:?}");
        }
        assert!(serde_json::from_str::<Ask>(r#"{"service":"../x"}"#).is_err());
    }

    #[test]
    fn who_calls_is_one_bounded_line_whatever_the_device_calls_itself() {
        let caller = |name: &str| Caller {
            version: 1,
            key: "ab".repeat(32),
            name: Some(name.to_owned()),
        };
        let line = caller("a\nb\"").line();
        assert_eq!(line.iter().filter(|&&byte| byte == b'\n').count(), 1);
        assert_eq!(
            serde_json::from_slice::<Caller>(&line).unwrap(),
            caller("a\nb\"")
        );
        let long = caller(&"n".repeat(MAX_LINE)).line();
        assert!(long.len() <= MAX_LINE);
        assert_eq!(serde_json::from_slice::<Caller>(&long).unwrap().name, None);
    }
}
