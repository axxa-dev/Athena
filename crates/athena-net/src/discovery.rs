//! Finding Athena devices on this network without a connect code: a device whose host is on announces itself with DNS-SD
//! over multicast DNS (service `_athena._udp`), saying its key, the name it shows and its port; a device that reaches others
//! listens for those announcements.
//!
//! An announcement is a claim, not a proof: it is used only as a connect code would be (where to dial a key). Dialling then
//! proves the key, and the device asked still decides with its person whether to let the caller in.
use athena_api::{Sentence, sentence};
use athena_core::PeerKey;
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
};

/// The DNS-SD service type Athena devices announce.
pub const SERVICE: &str = "_athena._udp.local.";
/// TXT keys: the device's key, the name it shows, and the version of what is announced.
const KEY: &str = "k";
const NAME: &str = "n";
const VERSION: &str = "v";
/// The longest name announced, in bytes: a TXT entry is at most 255 bytes, key and `=` included.
const LONGEST_NAME: usize = 200;
/// How often a daemon reads this device's addresses again, in seconds. Its own default of 5 wakes a phone all day for a
/// change that comes a few times in it.
const ADDRESSES_AGAIN: u32 = 30;

/// A multicast DNS daemon, a thread of its own until it is shut down.
fn daemon() -> Result<ServiceDaemon, mdns_sd::Error> {
    let daemon = ServiceDaemon::new()?;
    daemon.set_ip_check_interval(ADDRESSES_AGAIN)?;
    Ok(daemon)
}

/// A device found on this network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub key: PeerKey,
    /// The name it says it shows; a claim, like the rest.
    pub name: String,
    /// Where it said it listens, as they can be dialled.
    pub addrs: Vec<SocketAddr>,
}

/// The instance name a device announces under: unique by its key (two phones may show the same name).
fn instance(key: &PeerKey) -> String {
    let key = key.to_string();
    format!("athena-{}", &key[..16])
}

/// An IPv6 address that is good on its own link only.
fn link_local_v6(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V6(v6) if (v6.segments()[0] & 0xffc0) == 0xfe80)
}

/// What can be dialled of an announced address: not loopback, and not an IPv6 link-local address, which needs the scope of
/// an interface that a connect code does not carry.
pub(crate) fn dialable(ip: IpAddr) -> bool {
    !ip.is_loopback() && !ip.is_unspecified() && !link_local_v6(ip)
}

/// What a device that listens on `listen` alone announces, given the addresses its interfaces have: the interface
/// `listen` is on, and, with `listen`, that interface's IPv6 link-local addresses. `None` when no interface has `listen`.
///
/// The link-local addresses are never dialled (see [`dialable`]). They are announced because an announcement goes out
/// over IPv6 only from a device that has an IPv6 address to say, and over IPv6 is how the phones tested are heard at all:
/// with the IPv4 address alone such a phone is found by nobody. Nothing is announced on another interface.
fn on_one_address(
    listen: IpAddr,
    interfaces: &[(String, IpAddr)],
) -> Option<(String, Vec<IpAddr>)> {
    let (interface, _) = interfaces.iter().find(|(_, ip)| *ip == listen)?;
    let mut addresses = vec![listen];
    addresses.extend(
        interfaces
            .iter()
            .filter(|(name, ip)| name == interface && link_local_v6(*ip) && *ip != listen)
            .map(|(_, ip)| *ip),
    );
    Some((interface.clone(), addresses))
}

/// `name`, cut at a character boundary to fit an announcement.
fn fitting(name: &str) -> &str {
    if name.len() <= LONGEST_NAME {
        return name;
    }
    let mut end = LONGEST_NAME;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// This device announced on the network while it is held; dropping it (or [`Announcement::stop`]) says goodbye.
pub struct Announcement {
    daemon: ServiceDaemon,
}

impl Announcement {
    /// Announce `key`, shown as `name`, listening on `port`: at every address this device has on its networks (followed as
    /// they change), or, when the endpoint listens on `listen` alone, at that address and only on the interface it is on
    /// (see [`on_one_address`]): nothing is said on a network where nothing answers.
    pub fn start(
        key: &PeerKey,
        name: &str,
        port: u16,
        listen: Option<IpAddr>,
    ) -> Result<Announcement, Sentence> {
        let failed = |error: mdns_sd::Error| {
            sentence!(
                "could not announce on the network: {reason}",
                reason = error.to_string()
            )
        };
        let daemon = daemon().map_err(failed)?;
        let instance = instance(key);
        let host = format!("{instance}.local.");
        let key_text = key.to_string();
        let properties = [
            (KEY, key_text.as_str()),
            (NAME, fitting(name)),
            (VERSION, "1"),
        ];
        let info = match listen {
            Some(address) => {
                let interfaces: Vec<(String, IpAddr)> = if_addrs::get_if_addrs()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|interface| (interface.name.clone(), interface.ip()))
                    .collect();
                let (interface, addresses) =
                    on_one_address(address, &interfaces).ok_or(sentence!("could not announce on the network: this device does not have the address it listens on"))?;
                daemon.disable_interface(IfKind::All).map_err(failed)?;
                daemon
                    .enable_interface(IfKind::Name(interface))
                    .map_err(failed)?;
                let addresses: Vec<String> = addresses.iter().map(ToString::to_string).collect();
                ServiceInfo::new(
                    SERVICE,
                    &instance,
                    &host,
                    addresses.join(","),
                    port,
                    &properties[..],
                )
                .map_err(failed)?
            }
            None => ServiceInfo::new(SERVICE, &instance, &host, "", port, &properties[..])
                .map_err(failed)?
                .enable_addr_auto(),
        };
        daemon.register(info).map_err(failed)?;
        Ok(Announcement { daemon })
    }

    /// Say goodbye on the network, and stop.
    pub fn stop(self) {}
}

impl Drop for Announcement {
    fn drop(&mut self) {
        // Unregistering sends the goodbye; shutting down follows it.
        let _ = self.daemon.shutdown();
    }
}

/// Listening for announcements while it is held. What is found is kept by its instance, and taken away when the device says
/// goodbye or stops answering.
pub struct Looking {
    daemon: ServiceDaemon,
    found: Arc<Mutex<HashMap<String, Found>>>,
}

impl Looking {
    /// Listen, calling `changed` whenever what is found changes (from a thread of its own).
    pub fn start(changed: impl Fn() + Send + 'static) -> Result<Looking, Sentence> {
        let daemon = daemon().map_err(|e| {
            sentence!(
                "could not look on the network: {reason}",
                reason = e.to_string()
            )
        })?;
        let events = daemon.browse(SERVICE).map_err(|e| {
            sentence!(
                "could not look on the network: {reason}",
                reason = e.to_string()
            )
        })?;
        let found: Arc<Mutex<HashMap<String, Found>>> = Arc::default();
        let kept = found.clone();
        std::thread::Builder::new()
            .name("athena-discovery".to_owned())
            .spawn(move || {
                while let Ok(event) = events.recv() {
                    let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
                    let differs = match event {
                        ServiceEvent::ServiceResolved(service) => {
                            let key = service
                                .get_property_val_str(KEY)
                                .and_then(|text| text.parse::<PeerKey>().ok());
                            let Some(key) = key else { continue };
                            let mut addrs: Vec<SocketAddr> = service
                                .get_addresses()
                                .iter()
                                .map(|ip| ip.to_ip_addr())
                                .filter(|ip| dialable(*ip))
                                .map(|ip| SocketAddr::new(ip, service.get_port()))
                                .collect();
                            // IPv4 first: what a connect code lists first is dialled first.
                            addrs.sort_by_key(|a| (a.is_ipv6(), *a));
                            let name = service
                                .get_property_val_str(NAME)
                                .map(str::to_owned)
                                .filter(|name| !name.trim().is_empty())
                                .unwrap_or_else(|| key.to_string()[..4].to_owned());
                            let id = service.get_fullname();
                            let next = Found { key, name, addrs };
                            if next.addrs.is_empty() || kept.get(id) == Some(&next) {
                                continue;
                            }
                            kept.insert(id.to_owned(), next);
                            true
                        }
                        ServiceEvent::ServiceRemoved(_, fullname) => {
                            kept.remove(&fullname).is_some()
                        }
                        ServiceEvent::SearchStopped(_) => break,
                        _ => continue,
                    };
                    drop(kept);
                    if differs {
                        changed();
                    }
                }
            })
            .map_err(|e| sentence!("could not look on the network: {reason}", reason = e))?;
        Ok(Looking { daemon, found })
    }

    /// The devices found now, by name.
    pub fn found(&self) -> Vec<Found> {
        let mut found: Vec<Found> = self
            .found
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        found.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then_with(|| a.key.to_string().cmp(&b.key.to_string()))
        });
        found.dedup_by(|a, b| a.key == b.key);
        found
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        let _ = self.daemon.stop_browse(SERVICE);
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_that_can_be_dialled_from_a_code_are_kept() {
        assert!(dialable("192.168.1.5".parse().unwrap()));
        assert!(dialable("2001:db8::5".parse().unwrap()));
        assert!(!dialable("127.0.0.1".parse().unwrap()));
        assert!(!dialable("::1".parse().unwrap()));
        assert!(
            !dialable("fe80::1".parse().unwrap()),
            "a link-local address needs a scope a code does not carry"
        );
        assert!(!dialable("0.0.0.0".parse().unwrap()));
    }

    #[test]
    fn one_address_is_announced_on_its_interface_alone_with_what_lets_it_be_heard() {
        let at = |name: &str, ip: &str| (name.to_owned(), ip.parse::<IpAddr>().unwrap());
        let interfaces = [
            at("lo", "127.0.0.1"),
            at("wlan0", "192.168.1.20"),
            at("wlan0", "fe80::1c2d:3eff:fe4f:5a6b"),
            at("wlan0", "2001:db8::20"),
            at("rmnet0", "10.20.30.40"),
            at("rmnet0", "fe80::aa"),
        ];
        // The address itself, and the link-local addresses of its own interface: no other address of that interface (nothing
        // listens there) and nothing of another interface.
        let (interface, addresses) =
            on_one_address("192.168.1.20".parse().unwrap(), &interfaces).unwrap();
        assert_eq!(interface, "wlan0");
        assert_eq!(
            addresses,
            ["192.168.1.20", "fe80::1c2d:3eff:fe4f:5a6b"].map(|ip| ip.parse::<IpAddr>().unwrap())
        );
        // Of what is announced, a device that finds it dials the one address that answers.
        let dialled: Vec<IpAddr> = addresses.into_iter().filter(|ip| dialable(*ip)).collect();
        assert_eq!(dialled, ["192.168.1.20".parse::<IpAddr>().unwrap()]);
        // An IPv6 address listened on is announced as it is.
        let (interface, addresses) =
            on_one_address("2001:db8::20".parse().unwrap(), &interfaces).unwrap();
        assert_eq!(interface, "wlan0");
        assert_eq!(addresses.len(), 2);
        // An address this device does not have is announced nowhere.
        assert_eq!(
            on_one_address("192.0.2.1".parse().unwrap(), &interfaces),
            None
        );
    }

    #[test]
    fn a_long_name_is_cut_on_a_character() {
        let name = "é".repeat(150);
        let cut = fitting(&name);
        assert!(cut.len() <= LONGEST_NAME);
        assert!(name.starts_with(cut));
        assert_eq!(fitting("Pixel 8"), "Pixel 8");
    }
}
