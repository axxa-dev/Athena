//! Messages of the control protocol: one `Hello`, one `Welcome`.
use crate::{capability::Capability, card::Card, protocol::PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};

/// The caller says which version it speaks and, when its person set one, who it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub version: u16,
    /// Read by the host before it decides anything, so that a request shows a name and a face; checked with
    /// [`Card::checked`] before it is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Card>,
}

/// The host answers with the version both will use, what it would let this caller do and, when it has one, who it is.
///
/// `offered` lists capability names, not an enum, so a host newer than the caller can name things
/// the caller does not know and the caller can ignore them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Welcome {
    pub version: u16,
    pub offered: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Card>,
}

impl Hello {
    pub fn current(card: Option<Card>) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            card,
        }
    }
}

impl Welcome {
    /// The answer to `hello` from a host that grants `granted`. `None` when the caller's version
    /// is one no host understands.
    pub fn answer(hello: &Hello, granted: &[Capability], card: Option<Card>) -> Option<Welcome> {
        if hello.version == 0 {
            return None;
        }
        Some(Welcome {
            version: hello.version.min(PROTOCOL_VERSION),
            offered: granted.iter().map(|c| c.name().to_owned()).collect(),
            card,
        })
    }

    /// The capabilities in this answer that this build knows.
    pub fn known(&self) -> Vec<Capability> {
        self.offered
            .iter()
            .filter_map(|n| Capability::from_name(n))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_caller_gets_the_hosts_version() {
        let welcome = Welcome::answer(
            &Hello {
                version: 9,
                card: None,
            },
            &[Capability::AdbTunnel],
            None,
        )
        .unwrap();
        assert_eq!(welcome.version, PROTOCOL_VERSION);
        assert_eq!(welcome.known(), vec![Capability::AdbTunnel]);
    }

    #[test]
    fn version_zero_is_nobodys_protocol() {
        assert!(
            Welcome::answer(
                &Hello {
                    version: 0,
                    card: None
                },
                &[],
                None
            )
            .is_none()
        );
    }

    #[test]
    fn names_from_a_newer_host_are_ignored_not_guessed() {
        let welcome = Welcome {
            version: 1,
            offered: vec!["adb_tunnel".into(), "teleport".into()],
            card: None,
        };
        assert_eq!(welcome.known(), vec![Capability::AdbTunnel]);
    }

    #[test]
    fn a_hello_without_a_card_is_what_an_older_caller_sends() {
        let older: Hello = crate::frame::decode(br#"{"version":1}"#).unwrap();
        assert_eq!(older, Hello::current(None));
        let bytes = crate::frame::encode(&Hello::current(None)).unwrap();
        assert_eq!(&bytes[4..], br#"{"version":1}"#);
    }
}
