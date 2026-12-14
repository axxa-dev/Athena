//! What a host can be asked to do, named once for every platform.
use serde::{Deserialize, Serialize};
use std::fmt;

/// How much a caller can do with a capability if it is misused. A client may use this to decide how
/// loudly to ask; a host never relaxes a check because of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    High,
    Critical,
}

/// One thing a host offers. Names are stable on the wire; a name this build does not know is
/// ignored rather than guessed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Capability {
    /// Reach the host's own ADB port through the encrypted tunnel. An authorized `adb` can then do
    /// whatever it can do over USB, so this is full control of the device.
    AdbTunnel,
    /// Call this device's privileged service from an app installed on it, as the shell user does. Never offered to a
    /// remote device and never reached over the network: only the system's own Binder tells who the caller is.
    LocalApi,
    /// Run commands on a computer as the person signed in there, as `ssh` does: full control of that account.
    Shell,
}

/// Which kind of party a capability is for: a remote device that proved its key, or an app on this device that the system
/// identified. The two are kept apart so that a grant of one kind can never admit the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    Device,
    App,
}

impl Capability {
    /// Every capability this build knows.
    pub const ALL: &'static [Capability] = &[
        Capability::AdbTunnel,
        Capability::LocalApi,
        Capability::Shell,
    ];

    /// The name used on the wire and in stored grants.
    pub const fn name(self) -> &'static str {
        match self {
            Capability::AdbTunnel => "adb_tunnel",
            Capability::LocalApi => "local_api",
            Capability::Shell => "shell",
        }
    }

    /// The capability called `name`, or `None` for a name this build does not know.
    pub fn from_name(name: &str) -> Option<Capability> {
        Self::ALL.iter().copied().find(|c| c.name() == name)
    }

    pub const fn risk(self) -> Risk {
        match self {
            Capability::AdbTunnel | Capability::LocalApi | Capability::Shell => Risk::Critical,
        }
    }

    /// Who can ever be granted it. A grant for the other audience is not a weaker grant, it is not a grant at all.
    pub const fn audience(self) -> Audience {
        match self {
            Capability::AdbTunnel | Capability::Shell => Audience::Device,
            Capability::LocalApi => Audience::App,
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_round_trips_and_matches_serde() {
        for &capability in Capability::ALL {
            assert_eq!(Capability::from_name(capability.name()), Some(capability));
            let json = serde_json::to_string(&capability).unwrap();
            assert_eq!(json, format!("\"{}\"", capability.name()));
        }
    }

    #[test]
    fn every_capability_is_for_one_audience_only() {
        assert_eq!(Capability::AdbTunnel.audience(), Audience::Device);
        assert_eq!(Capability::LocalApi.audience(), Audience::App);
        assert_eq!(Capability::Shell.audience(), Audience::Device);
    }

    #[test]
    fn an_unknown_name_is_not_guessed() {
        assert_eq!(Capability::from_name("root_shell"), None);
        assert_eq!(Capability::from_name(""), None);
    }
}
