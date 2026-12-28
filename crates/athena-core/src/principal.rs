//! Who a grant belongs to.
use athena_api::Sentence;
use athena_api::{Audience, sentence};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::{fmt, str::FromStr};

macro_rules! hex32 {
    ($(#[$meta:meta])* $name:ident, $refused:expr) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name([u8; 32]);

        impl $name {
            pub const fn from_bytes(bytes: [u8; 32]) -> Self {
                Self(bytes)
            }
            pub const fn as_bytes(&self) -> &[u8; 32] {
                &self.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&hex::encode(self.0))
            }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self)
            }
        }
        impl FromStr for $name {
            type Err = Sentence;
            fn from_str(text: &str) -> Result<Self, Sentence> {
                let mut bytes = [0u8; 32];
                hex::decode_to_slice(text.trim(), &mut bytes)
                    .map_err(|_| $refused)?;
                Ok(Self(bytes))
            }
        }
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let text = String::deserialize(d)?;
                text.parse().map_err(de::Error::custom)
            }
        }
    };
}

hex32!(
    /// A remote device: its Ed25519 public key. The transport proves it during the handshake, so it
    /// is never a claim a message makes.
    PeerKey,
    sentence!("a device key is 64 hexadecimal characters")
);
hex32!(
    /// SHA-256 of the certificate that signed a local app.
    Cert,
    sentence!("a certificate digest is 64 hexadecimal characters")
);

/// The party a grant is for.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Principal {
    /// A remote device, by key.
    Peer { key: PeerKey },
    /// An app on this device. The grant is for this package, **in this Android user**, *as signed by
    /// this certificate*. The same package signed by someone else, or installed in another user
    /// (a work profile, a clone, a second account), is a different principal and inherits nothing.
    /// `user` is the Android user id, not the Linux uid; the host derives all three from the
    /// Binder caller, never from what the app says.
    App {
        user: u32,
        package: String,
        cert: Cert,
    },
}

impl Principal {
    pub fn peer(key: PeerKey) -> Self {
        Principal::Peer { key }
    }

    pub fn app(user: u32, package: impl Into<String>, cert: Cert) -> Self {
        Principal::App {
            user,
            package: package.into(),
            cert,
        }
    }

    /// Which kind of party this is. Only a capability of the same audience can be granted to it.
    pub fn audience(&self) -> Audience {
        match self {
            Principal::Peer { .. } => Audience::Device,
            Principal::App { .. } => Audience::App,
        }
    }

    /// The text that names an app principal to an interface and back: `user:package:certificate`. `None` for a device, so
    /// that the name of one kind of party is never mistaken for the other's.
    pub fn app_id(&self) -> Option<String> {
        match self {
            Principal::App {
                user,
                package,
                cert,
            } => Some(format!("{user}:{package}:{cert}")),
            Principal::Peer { .. } => None,
        }
    }

    /// The app principal named by `text`, as [`app_id`](Self::app_id) wrote it. A device key, a package alone and anything
    /// else is refused.
    pub fn from_app_id(text: &str) -> Result<Self, Sentence> {
        let mut parts = text.splitn(3, ':');
        let (Some(user), Some(package), Some(cert)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(sentence!("an app is named user:package:certificate"));
        };
        let user: u32 = user
            .parse()
            .map_err(|_| sentence!("the Android user of an app is a number"))?;
        if !valid_package(package) {
            return Err(sentence!("that is not an Android package name"));
        }
        Ok(Principal::app(user, package, cert.parse()?))
    }
}

/// An Android package name: dot-separated words of letters, digits and underscores, as the system accepts them.
fn valid_package(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name.split('.').all(|word| {
            !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

impl fmt::Display for Principal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Principal::Peer { key } => write!(f, "peer {key}"),
            Principal::App {
                user,
                package,
                cert,
            } => {
                write!(f, "app {package} user {user} ({})", &cert.to_string()[..16])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_round_trips_through_text_and_json() {
        let key = PeerKey::from_bytes([7; 32]);
        assert_eq!(key.to_string().parse::<PeerKey>().unwrap(), key);
        let json = serde_json::to_string(&Principal::peer(key)).unwrap();
        assert_eq!(
            serde_json::from_str::<Principal>(&json).unwrap(),
            Principal::peer(key)
        );
    }

    #[test]
    fn an_app_is_named_by_user_package_and_certificate_and_read_back_whole() {
        let app = Principal::app(10, "dev.example.tool_2", Cert::from_bytes([9; 32]));
        let id = app.app_id().unwrap();
        assert_eq!(Principal::from_app_id(&id).unwrap(), app);
        // Another user or another certificate is another name.
        let other_user = Principal::app(0, "dev.example.tool_2", Cert::from_bytes([9; 32]));
        assert_ne!(other_user.app_id().unwrap(), id);
    }

    #[test]
    fn the_name_of_one_kind_of_party_is_never_read_as_the_other() {
        let device = Principal::peer(PeerKey::from_bytes([1; 32]));
        assert_eq!(device.app_id(), None);
        // A device key is not an app name, and an app name is not a device key.
        assert!(Principal::from_app_id(&PeerKey::from_bytes([1; 32]).to_string()).is_err());
        let app = Principal::app(0, "dev.example.tool", Cert::from_bytes([1; 32]));
        assert!(app.app_id().unwrap().parse::<PeerKey>().is_err());
    }

    #[test]
    fn text_that_is_not_an_app_name_is_refused() {
        let cert = "ab".repeat(32);
        for bad in [
            String::new(),
            "dev.example.tool".to_owned(),
            format!("x:dev.example.tool:{cert}"),
            format!("-1:dev.example.tool:{cert}"),
            format!("0:{}:{cert}", "a".repeat(256)),
            format!("0:dev..tool:{cert}"),
            format!("0:dev.exa mple:{cert}"),
            format!("0:dev.example.tool:{}", &cert[..62]),
            format!("0:dev.example.tool:{cert}:more"),
        ] {
            assert!(Principal::from_app_id(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn text_that_is_not_a_key_is_refused() {
        assert!("".parse::<PeerKey>().is_err());
        assert!("zz".repeat(32).parse::<PeerKey>().is_err());
        assert!("ab".repeat(31).parse::<PeerKey>().is_err());
        assert!("ab".repeat(33).parse::<PeerKey>().is_err());
    }
}
