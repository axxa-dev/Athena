//! The person's choices about the network, kept in the settings and read wherever an endpoint is opened: how far this device
//! reaches and through whose relay, on which of its addresses it listens, and whether it announces itself. They are three
//! separate choices: announcing changes nothing about who can connect, and listening changes nothing about who is allowed.
//!
//! Every value is remembered and applies only where it belongs: the relay's address while the relay is chosen, the address
//! listened on while only this network is reached. A choice that cannot be kept (a relay that is no address, a listening
//! address that cannot be read) opens nothing; it is never replaced by a wider one.
use crate::settings::Settings;
use athena_api::{Sentence, sentence};
use athena_net::{Network, Reach, valid_relay_url};
use std::net::IpAddr;

const MODE: &str = "reach";
const RELAY: &str = "relay";
const LISTEN: &str = "listen";
const DISCOVERABLE: &str = "discoverable";
/// What said "this network only" before there were three choices. Honoured while `reach` is not kept, so that nobody who
/// turned the relays off is put back on them.
const BEFORE: &str = "internet";

/// How far this device reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// This network only: no relay, no lookup, nothing published.
    Lan,
    /// Anywhere, through the public relays.
    Public,
    /// Anywhere, through the person's own relay and no other.
    Relay,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Lan, Mode::Public, Mode::Relay];

    /// The word it is kept as, and named by on the command line.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Lan => "lan",
            Mode::Public => "public",
            Mode::Relay => "relay",
        }
    }

    pub fn from_id(id: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|mode| mode.id() == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub mode: Mode,
    /// The person's own relay, `https://host`; used with [`Mode::Relay`].
    pub relay: Option<String>,
    /// The one address listened on, `None` being every address; used with [`Mode::Lan`].
    pub listen: Option<IpAddr>,
    /// Whether a running host announces itself on its network, so that devices there find it without a connect code. Off,
    /// it is reached exactly as before by whoever has its code or is paired; it is only not shown to the others.
    pub discoverable: bool,
}

impl Default for Choices {
    /// Until the person chooses: found on this network and reached from anywhere, as a paired device expects.
    fn default() -> Self {
        Choices {
            mode: Mode::Public,
            relay: None,
            listen: None,
            discoverable: true,
        }
    }
}

impl Choices {
    /// What is kept in `settings`. A value that cannot be read is an error, not the default: the default reaches further.
    pub fn read(settings: &Settings) -> Result<Choices, Sentence> {
        let mode = match settings.get(MODE) {
            Some(id) => Mode::from_id(&id).ok_or(sentence!(
                "The kept network choice cannot be read. Choose it again under Network."
            ))?,
            None if settings.flag(BEFORE, true) => Mode::Public,
            None => Mode::Lan,
        };
        let listen = match settings.get(LISTEN) {
            Some(text) => Some(text.parse().map_err(|_| {
                sentence!(
                    "The kept listening address cannot be read. Choose it again under Network."
                )
            })?),
            None => None,
        };
        Ok(Choices {
            mode,
            relay: settings.get(RELAY),
            listen,
            discoverable: settings.flag(DISCOVERABLE, true),
        })
    }

    /// The choices as a person gave them in text (a window's fields, a command's flags): the reach by its word, the relay
    /// and the address as typed, empty being none.
    pub fn parse(
        mode: &str,
        relay: &str,
        listen: &str,
        discoverable: bool,
    ) -> Result<Choices, Sentence> {
        let mode = Mode::from_id(mode).ok_or_else(|| {
            sentence!(
                "`{mode}` is not a reach: lan, public or relay",
                mode = mode.to_string()
            )
        })?;
        let relay = relay.trim();
        let listen = listen.trim();
        Ok(Choices {
            mode,
            relay: (!relay.is_empty()).then(|| relay.to_owned()),
            listen: if listen.is_empty() {
                None
            } else {
                Some(listen.parse().map_err(|_| {
                    sentence!(
                        "`{listen}` is not an address like 192.168.1.5",
                        listen = listen.to_string()
                    )
                })?)
            },
            discoverable,
        })
    }

    /// The endpoint these choices ask for, or why they cannot be had.
    pub fn network(&self) -> Result<Network, Sentence> {
        let network = match self.mode {
            Mode::Lan => Network {
                listen: self.listen,
                ..Network::from(Reach::Lan)
            },
            Mode::Public => Network::from(Reach::Internet),
            Mode::Relay => Network {
                relay: Some(
                    self.relay
                        .clone()
                        .ok_or(sentence!("Name your relay first: https:// and its host."))?,
                ),
                ..Network::from(Reach::Internet)
            },
        };
        network.check()?;
        Ok(network)
    }

    /// Keep these choices, all in one write. Refused whole when they cannot be had, or when the remembered relay is no
    /// address (it would be kept for later, and found broken then).
    pub fn save(&self, settings: &Settings) -> Result<(), Sentence> {
        self.network()?;
        if self
            .relay
            .as_deref()
            .is_some_and(|url| !valid_relay_url(url))
        {
            return Err(sentence!("A relay is https:// and its host, nothing more."));
        }
        let listen = self.listen.map(|address| address.to_string());
        settings.set_all(&[
            (MODE, Some(self.mode.id())),
            (RELAY, self.relay.as_deref()),
            (LISTEN, listen.as_deref()),
            (
                DISCOVERABLE,
                Some(if self.discoverable { "on" } else { "off" }),
            ),
            (BEFORE, None),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept() -> (tempfile::TempDir, Settings) {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings::open(dir.path()).unwrap();
        (dir, settings)
    }

    #[test]
    fn until_chosen_a_device_is_found_here_and_reached_from_anywhere() {
        let (_dir, settings) = kept();
        let choices = Choices::read(&settings).unwrap();
        assert_eq!(choices, Choices::default());
        assert_eq!(choices.network(), Ok(Network::from(Reach::Internet)));
    }

    #[test]
    fn whoever_turned_the_relays_off_before_stays_on_this_network() {
        let (_dir, settings) = kept();
        settings.set_flag(BEFORE, false).unwrap();
        let choices = Choices::read(&settings).unwrap();
        assert_eq!(choices.mode, Mode::Lan);
        // Kept again, the old word is gone and the choice is the same.
        choices.save(&settings).unwrap();
        assert_eq!(settings.get(BEFORE), None);
        assert_eq!(Choices::read(&settings).unwrap().mode, Mode::Lan);
    }

    #[test]
    fn every_value_is_remembered_and_applies_only_where_it_belongs() {
        let (dir, settings) = kept();
        let mut choices = Choices::parse(
            "relay",
            " https://relay.example.org ",
            "192.168.1.20",
            false,
        )
        .unwrap();
        choices.save(&settings).unwrap();
        let again = Choices::read(&Settings::open(dir.path()).unwrap()).unwrap();
        assert_eq!(again, choices);
        // Through the relay the address is not used; on this network the relay is not.
        let through = again.network().unwrap();
        assert_eq!(through.reach, Reach::Internet);
        assert_eq!(through.relay.as_deref(), Some("https://relay.example.org"));
        assert_eq!(through.listen, None);
        choices.mode = Mode::Lan;
        let here = choices.network().unwrap();
        assert_eq!(here.reach, Reach::Lan);
        assert_eq!(here.relay, None);
        assert_eq!(here.listen, Some("192.168.1.20".parse().unwrap()));
        choices.mode = Mode::Public;
        assert_eq!(choices.network(), Ok(Network::from(Reach::Internet)));
    }

    #[test]
    fn a_choice_that_cannot_be_had_is_not_kept() {
        let (_dir, settings) = kept();
        // No relay named, a relay that is no address, an address nothing listens on, a word that is no reach.
        assert!(
            Choices::parse("relay", "", "", true)
                .unwrap()
                .save(&settings)
                .is_err()
        );
        for relay in [
            "http://relay.example.org",
            "https://u:p@relay.example.org",
            "relay",
        ] {
            let choices = Choices::parse("relay", relay, "", true).unwrap();
            assert!(choices.save(&settings).is_err(), "{relay}");
            // Nor remembered for later while another reach is chosen.
            let later = Choices::parse("public", relay, "", true).unwrap();
            assert!(later.save(&settings).is_err(), "{relay}");
        }
        assert!(
            Choices::parse("lan", "", "0.0.0.0", true)
                .unwrap()
                .save(&settings)
                .is_err()
        );
        assert!(Choices::parse("lan", "", "wlan0", true).is_err());
        assert!(Choices::parse("everywhere", "", "", true).is_err());
        assert_eq!(Choices::read(&settings).unwrap(), Choices::default());
    }

    #[test]
    fn what_cannot_be_read_is_an_error_and_never_the_wider_default() {
        let (_dir, settings) = kept();
        settings.set(LISTEN, "wlan0").unwrap();
        assert!(Choices::read(&settings).is_err());
        settings.set(LISTEN, "192.168.1.20").unwrap();
        settings.set(MODE, "everywhere").unwrap();
        assert!(Choices::read(&settings).is_err());
        // A relay chosen and its address gone: nothing is opened, and the public relays are not used instead.
        settings.set(MODE, "relay").unwrap();
        assert!(Choices::read(&settings).unwrap().network().is_err());
    }
}
