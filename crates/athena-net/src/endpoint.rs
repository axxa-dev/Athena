//! Binding the encrypted endpoint. This is the only place a socket is opened.
use athena_api::{
    ALPN_ADB, ALPN_CARD, ALPN_CONTROL, ALPN_PAIR, ALPN_PRESENCE, ALPN_SERVICE, ALPN_SHELL,
};
use athena_api::{says, sentence};
use iroh::{
    Endpoint, RelayMap, RelayMode, RelayUrl, SecretKey, TransportAddr,
    endpoint::{AfterHandshakeOutcome, Builder, Connection, EndpointHooks, presets},
};
use std::{
    net::{IpAddr, Ipv6Addr, SocketAddr},
    time::Duration,
};

/// How long a connection waits for a direct path before it may carry data through a relay.
const DIRECT_WAIT: Duration = Duration::from_millis(2500);

/// How far the endpoint reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// This network only: no relay, no lookup service, nothing published. A peer needs the
    /// address it is dialled at.
    Lan,
    /// Direct first, then anywhere: the same network is tried first and a relay only carries a connection that found no direct
    /// path in time. The relays (the public ones, or the person's own: [`Network::relay`]) and the public lookup find a peer
    /// by its key alone; a relay learns which keys talk to which, never the traffic, which stays encrypted end to end.
    Internet,
}

/// The longest relay address kept, in bytes: past any real host name, and a bound on what a settings file can hold.
pub const MAX_RELAY_URL_BYTES: usize = 300;

/// A single `https://` address with a host, and nothing that could carry a secret or break the line it is saved on: no user
/// name, password, path, query or fragment. Taken from Peersus.
pub fn valid_relay_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.strip_suffix('/').unwrap_or(rest);
    url.len() <= MAX_RELAY_URL_BYTES
        && !host.is_empty()
        && !host.contains(['/', '?', '#', '@', '\\'])
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// How the endpoint stands on the network, as its person chose: how far it reaches, through whose relay, and on which of
/// this device's addresses it listens. A [`Reach`] alone is the public relays and every address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub reach: Reach,
    /// The one relay used instead of the public ones, as `https://host`; with [`Reach::Internet`] only. No other relay then
    /// learns which keys talk to which. Finding a device by its key alone still asks the public lookup.
    pub relay: Option<String>,
    /// The one address of this device the endpoint listens on; `None` is every address. With [`Reach::Lan`] only: a relay
    /// is reached from whatever address the system picks, which would go around the choice.
    pub listen: Option<IpAddr>,
}

impl From<Reach> for Network {
    fn from(reach: Reach) -> Self {
        Network {
            reach,
            relay: None,
            listen: None,
        }
    }
}

/// Why a [`Network`] cannot be had. Nothing is opened then: a choice that cannot be kept is never replaced by a wider one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkError {
    Relay,
    RelayOnLan,
    ListenWithRelay,
    Listen,
}
says!(NetworkError {
    Self::Relay => sentence!("a relay is https:// and its host, nothing more"),
    Self::RelayOnLan => sentence!("a relay of your own is used only when reaching beyond this network"),
    Self::ListenWithRelay => sentence!("listening on one address is for this network only: a relay would go around it"),
    Self::Listen => sentence!("a device cannot listen on that address"),
});

impl Network {
    /// Whether these choices can be had together.
    pub fn check(&self) -> Result<(), NetworkError> {
        if let Some(relay) = &self.relay {
            if self.reach != Reach::Internet {
                return Err(NetworkError::RelayOnLan);
            }
            if !valid_relay_url(relay) {
                return Err(NetworkError::Relay);
            }
        }
        if let Some(address) = self.listen {
            if self.reach != Reach::Lan {
                return Err(NetworkError::ListenWithRelay);
            }
            if address.is_unspecified() || address.is_multicast() {
                return Err(NetworkError::Listen);
            }
        }
        Ok(())
    }

    /// The person's own relay as the only one; `None` leaves the relays of the reach (none on this network, the public ones
    /// beyond it).
    fn relay_mode(&self) -> Result<Option<RelayMode>, NetworkError> {
        let Some(relay) = &self.relay else {
            return Ok(None);
        };
        let url: RelayUrl = relay.parse().map_err(|_| NetworkError::Relay)?;
        Ok(Some(RelayMode::Custom(RelayMap::from(url))))
    }
}

fn builder(network: &Network) -> Result<Builder, NetworkError> {
    network.check()?;
    let builder = match network.reach {
        Reach::Lan => Builder::new(presets::Minimal),
        Reach::Internet => {
            // Where the way out is an HTTP proxy (a cloud agent's container), relays are reached only through it.
            let builder = Builder::new(presets::N0)
                .hooks(DirectFirst)
                .proxy_from_env();
            match network.relay_mode()? {
                Some(mode) => builder.relay_mode(mode),
                None => builder,
            }
        }
    };
    // No port is asked of the router (UPnP, PCP, NAT-PMP): the gateway is not probed at every report, and nothing is
    // opened on a router its person did not open. A direct path is found by the two devices reaching out, or a relay
    // carries them. As in Peersus.
    Ok(builder.portmapper_config(iroh::endpoint::PortmapperConfig::Disabled))
}

/// A relay may carry the handshake and the search for a direct path, but no data passes through it while a direct path can
/// still be found: a connection between two devices on one network stays on it. Taken from Peersus.
#[derive(Debug)]
struct DirectFirst;

impl EndpointHooks for DirectFirst {
    async fn after_handshake(&self, connection: &Connection) -> AfterHandshakeOutcome {
        if direct(connection) {
            return AfterHandshakeOutcome::Accept;
        }
        let mut paths = connection.paths_stream();
        let found = tokio::time::timeout(DIRECT_WAIT, async {
            use n0_future::StreamExt;
            while let Some(paths) = paths.next().await {
                if paths.iter().any(|path| path.is_selected() && path.is_ip()) {
                    return true;
                }
            }
            false
        })
        .await;
        match found {
            Ok(false) => AfterHandshakeOutcome::Reject {
                error_code: 1_u32.into(),
                reason: b"connection closed while looking for a direct path".to_vec(),
            },
            // A direct path wins at once; only when none was found in time does the relay carry the data.
            Ok(true) | Err(_) => AfterHandshakeOutcome::Accept,
        }
    }
}

/// Whether `connection` carries its data on a direct IP path now, not through a relay.
pub fn direct(connection: &Connection) -> bool {
    connection
        .paths()
        .iter()
        .any(|path| path.is_selected() && path.is_ip())
}

/// Whether `connection` reaches a device beside this one: its data goes directly to an address of a local network (see
/// [`local_network`]), not through a relay nor over the internet. Pairing is allowed only on such a connection.
pub fn nearby(connection: &Connection) -> bool {
    connection.paths().iter().any(|path| {
        path.is_selected()
            && match path.remote_addr() {
                TransportAddr::Ip(address) => local_network(address.ip()),
                _ => false,
            }
    })
}

/// An address of a local network: private, link-local, loopback, or of the shared space (100.64.0.0/10) that a network
/// of one's own devices gives them (NetBird, Tailscale, and many WireGuard set-ups). None of these is reached from the
/// internet: only from the same network.
pub fn local_network(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let shared = v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64;
            v4.is_private() || v4.is_link_local() || v4.is_loopback() || shared
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return local_network(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            v6.is_loopback() || (first & 0xffc0) == 0xfe80 || (first & 0xfe00) == 0xfc00
        }
    }
}

#[derive(Debug)]
pub enum BindError {
    Bind(iroh::endpoint::BindError),
    Address(iroh::endpoint::InvalidSocketAddr),
    Network(NetworkError),
}
says!(BindError {
    Self::Bind(error) => sentence!("could not open the network endpoint: {reason}", reason = error.to_string()),
    Self::Address(error) => sentence!("could not open the network endpoint on that port: {reason}", reason = error.to_string()),
    Self::Network(error) => error.sentence(),
});
impl From<iroh::endpoint::BindError> for BindError {
    fn from(error: iroh::endpoint::BindError) -> Self {
        Self::Bind(error)
    }
}
impl From<iroh::endpoint::InvalidSocketAddr> for BindError {
    fn from(error: iroh::endpoint::InvalidSocketAddr) -> Self {
        Self::Address(error)
    }
}
impl From<NetworkError> for BindError {
    fn from(error: NetworkError) -> Self {
        Self::Network(error)
    }
}

/// Every protocol an Athena endpoint offers.
fn alpns() -> Vec<Vec<u8>> {
    [
        ALPN_ADB,
        ALPN_CONTROL,
        ALPN_PAIR,
        ALPN_SHELL,
        ALPN_PRESENCE,
        ALPN_CARD,
        ALPN_SERVICE,
    ]
    .iter()
    .map(|alpn| alpn.to_vec())
    .collect()
}

/// An endpoint with `key` as its identity, offering every Athena protocol, on a free port.
pub async fn bind(key: SecretKey, network: impl Into<Network>) -> Result<Endpoint, BindError> {
    open(key, &network.into(), 0).await
}

/// [`bind`], listening on `port` when it is free, so that the connect code another device kept still reaches this one after
/// a restart. On every address that is the IPv4 port, and IPv6 takes a free port of its own: one port for both families can
/// collide where an IPv6 socket also answers IPv4. `0`, or a port that cannot be had, gives a free one: the caller learns
/// which from [`listening_port`] and keeps it for the next time. Only the port gives way; the address asked for never does.
pub async fn bind_on(
    key: SecretKey,
    network: impl Into<Network>,
    port: u16,
) -> Result<Endpoint, BindError> {
    let network = network.into();
    if port != 0 {
        match open(key.clone(), &network, port).await {
            Ok(endpoint) => return Ok(endpoint),
            // Another port does not mend a choice that cannot be had.
            Err(error @ BindError::Network(_)) => return Err(error),
            Err(error) => {
                tracing::info!("port {port} could not be had ({error}); taking a free one")
            }
        }
    }
    open(key, &network, 0).await
}

async fn open(key: SecretKey, network: &Network, port: u16) -> Result<Endpoint, BindError> {
    let builder = builder(network)?.secret_key(key).alpns(alpns());
    let builder = match (network.listen, port) {
        (Some(address), port) => builder
            .clear_ip_transports()
            .bind_addr(SocketAddr::new(address, port))?,
        (None, 0) => builder,
        (None, port) => builder
            .clear_ip_transports()
            .bind_addr(SocketAddr::from(([0, 0, 0, 0], port)))?
            .bind_addr(SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)))?,
    };
    Ok(builder.bind().await?)
}

/// The port this endpoint listens on, the one [`bind_on`] can be asked for again: the IPv4 one where there is one.
pub fn listening_port(endpoint: &Endpoint) -> Option<u16> {
    let sockets = endpoint.bound_sockets();
    sockets
        .iter()
        .find(|a| a.is_ipv4())
        .or(sockets.first())
        .map(|a| a.port())
}

/// The addresses this device has on its networks now, any of which it can be asked to listen on; IPv4 first.
pub fn local_addresses() -> Vec<IpAddr> {
    let mut addresses: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|interface| interface.ip())
        .filter(|ip| crate::discovery::dialable(*ip))
        .collect();
    addresses.sort_by_key(|ip| (ip.is_ipv6(), *ip));
    addresses.dedup();
    addresses
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_of_a_local_network_are_beside_this_device() {
        for local in [
            "192.168.1.20",
            "10.0.0.5",
            "172.20.3.4",
            "169.254.9.9",
            "127.0.0.1",
            "fe80::1",
            "fd12::3",
            "::1",
            "::ffff:192.168.0.2",
            "100.64.1.1",
            "100.127.255.254",
        ] {
            assert!(local_network(local.parse().unwrap()), "{local}");
        }
        for far in [
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "2a00:1450::1",
            "::ffff:8.8.8.8",
        ] {
            assert!(!local_network(far.parse().unwrap()), "{far}");
        }
    }

    #[tokio::test]
    async fn a_port_kept_from_one_start_is_had_again_at_the_next() {
        let first = bind_on(SecretKey::generate(), Reach::Lan, 0).await.unwrap();
        let port = first
            .bound_sockets()
            .iter()
            .find(|a| a.is_ipv4())
            .map(|a| a.port())
            .unwrap();
        first.close().await;
        // Its sockets go with the endpoint itself, as when a host is switched off.
        drop(first);
        let again = bind_on(SecretKey::generate(), Reach::Lan, port)
            .await
            .unwrap();
        assert_eq!(listening_port(&again), Some(port));
        // While it is held, another endpoint asking for it gets a free port instead of failing.
        let other = bind_on(SecretKey::generate(), Reach::Lan, port)
            .await
            .unwrap();
        assert_ne!(listening_port(&other), Some(port));
        other.close().await;
        again.close().await;
    }

    #[test]
    fn a_relay_is_an_https_host_and_nothing_more() {
        for good in [
            "https://relay.example.org",
            "https://relay.example.org/",
            "https://relay.example.org:8443",
        ] {
            assert!(valid_relay_url(good), "{good}");
        }
        let long = format!("https://{}.example.org", "a".repeat(MAX_RELAY_URL_BYTES));
        for bad in [
            "",
            "relay.example.org",
            "http://relay.example.org",
            "https://",
            "https:///",
            "https://relay.example.org/path",
            "https://relay.example.org?token=1",
            "https://relay.example.org#part",
            "https://user:secret@relay.example.org",
            "https://relay.example.org ",
            "https://relay.example.org\nreach=lan",
            long.as_str(),
        ] {
            assert!(!valid_relay_url(bad), "{bad:?}");
        }
    }

    fn lan_on(address: &str) -> Network {
        Network {
            listen: Some(address.parse().unwrap()),
            ..Network::from(Reach::Lan)
        }
    }

    fn through(relay: &str) -> Network {
        Network {
            relay: Some(relay.to_owned()),
            ..Network::from(Reach::Internet)
        }
    }

    #[test]
    fn a_choice_that_cannot_be_kept_is_refused_not_widened() {
        assert_eq!(Network::from(Reach::Lan).check(), Ok(()));
        assert_eq!(Network::from(Reach::Internet).check(), Ok(()));
        assert_eq!(lan_on("192.168.1.20").check(), Ok(()));
        assert_eq!(through("https://relay.example.org").check(), Ok(()));
        // A relay goes out from whatever address the system picks, so one address and a relay are not had together.
        let both = Network {
            reach: Reach::Internet,
            ..lan_on("192.168.1.20")
        };
        assert_eq!(both.check(), Err(NetworkError::ListenWithRelay));
        let relay_on_lan = Network {
            reach: Reach::Lan,
            ..through("https://relay.example.org")
        };
        assert_eq!(relay_on_lan.check(), Err(NetworkError::RelayOnLan));
        assert_eq!(
            through("http://relay.example.org").check(),
            Err(NetworkError::Relay)
        );
        for nowhere in ["0.0.0.0", "::", "224.0.0.251", "ff02::fb"] {
            assert_eq!(
                lan_on(nowhere).check(),
                Err(NetworkError::Listen),
                "{nowhere}"
            );
        }
    }

    #[test]
    fn a_relay_of_ones_own_is_the_only_relay() {
        let mode = through("https://relay.example.org")
            .relay_mode()
            .unwrap()
            .expect("a relay was named");
        let map = mode.relay_map();
        assert_eq!(map.len(), 1, "nothing public is left beside it");
        let url: RelayUrl = "https://relay.example.org".parse().unwrap();
        assert!(map.get(&url).is_some());
        // Without one, the relays are those of the reach, which the builder already has.
        assert!(
            Network::from(Reach::Internet)
                .relay_mode()
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn an_endpoint_listens_only_on_the_address_it_was_given() {
        let home = lan_on("127.0.0.1");
        let host = bind(SecretKey::generate(), home.clone()).await.unwrap();
        let sockets = host.bound_sockets();
        assert!(!sockets.is_empty());
        assert!(
            sockets.iter().all(|a| a.ip() == home.listen.unwrap()),
            "{sockets:?}"
        );
        // The port asked for is had on that address, and only there.
        let port = listening_port(&host).unwrap();
        host.close().await;
        drop(host);
        // A closed endpoint lets go of its sockets a moment later.
        for _ in 0..100 {
            if std::net::UdpSocket::bind((home.listen.unwrap(), port)).is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let again = bind_on(SecretKey::generate(), home.clone(), port)
            .await
            .unwrap();
        assert_eq!(
            again.bound_sockets(),
            vec![SocketAddr::new(home.listen.unwrap(), port)]
        );
        // While that port is held, another endpoint asking for it gets a free one on the same address, never the others.
        let beside = bind_on(SecretKey::generate(), home.clone(), port)
            .await
            .unwrap();
        let sockets = beside.bound_sockets();
        assert!(
            sockets
                .iter()
                .all(|a| a.ip() == home.listen.unwrap() && a.port() != port),
            "{sockets:?}"
        );
        beside.close().await;
        // It is reached there by another endpoint, as on any network.
        let caller = bind(SecretKey::generate(), home).await.unwrap();
        let accepting = again.clone();
        let accepted = tokio::spawn(async move { accepting.accept().await?.await.ok() });
        let connection = tokio::time::timeout(
            Duration::from_secs(10),
            caller.connect(again.addr(), ALPN_PRESENCE),
        )
        .await
        .expect("an answer in time")
        .expect("a connection");
        assert_eq!(connection.remote_id(), again.id());
        assert!(accepted.await.unwrap().is_some());
        caller.close().await;
        again.close().await;
    }

    #[tokio::test]
    async fn an_address_this_device_does_not_have_opens_nothing() {
        // TEST-NET-1 is nobody's: the endpoint is refused rather than opened on every address instead.
        let result = bind_on(SecretKey::generate(), lan_on("192.0.2.1"), 4711).await;
        assert!(matches!(result, Err(BindError::Bind(_))), "{result:?}");
    }

    #[test]
    fn the_addresses_offered_can_all_be_dialled() {
        for address in local_addresses() {
            assert!(crate::discovery::dialable(address), "{address}");
        }
    }
}
