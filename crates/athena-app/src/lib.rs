//! The parts of Athena that are decisions rather than plumbing, kept apart so they can be tested without a terminal or a
//! network: the owner and settings a phone and a computer share, (feature `desk`) reaching other phones, and (feature
//! `desktop`) what only a computer does.
#[cfg(feature = "desktop")]
pub mod adb;
#[cfg(feature = "desk")]
pub mod desk;
pub mod events;
pub mod network;
pub mod owner;
#[cfg(feature = "desk")]
pub mod phones;
#[cfg(feature = "desktop")]
pub mod picture;
pub mod profile;
#[cfg(feature = "desktop")]
pub mod service;
#[cfg(feature = "desk")]
pub mod session;
pub mod settings;
#[cfg(feature = "desktop")]
pub mod shell_link;
pub mod still;
mod store;
pub mod terminal_font;

use athena_core::{Lifetime, PeerKey};
use athena_net::{EndpointAddr, endpoint_id};
use std::path::PathBuf;

/// Where this computer keeps its key and permissions: `--home`, else `ATHENA_HOME`, else the
/// platform's data folder.
pub fn state_dir(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit.or_else(|| std::env::var_os("ATHENA_HOME").map(PathBuf::from)) {
        return path;
    }
    if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(data).join("athena");
    }
    if let Some(data) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(data).join("athena");
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".local/share/athena"))
        .unwrap_or_else(|| PathBuf::from(".athena"))
}

/// `90s`, `15m`, `2h` or `7d`, in seconds. A bare number is refused: a unit is never guessed.
pub fn parse_duration(text: &str) -> Result<u64, String> {
    let text = text.trim();
    let split = text.len().saturating_sub(1);
    let (number, unit) = text.split_at(split);
    let scale = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => return Err("write a number and a unit: 90s, 15m, 2h or 7d".into()),
    };
    let number: u64 = number
        .parse()
        .map_err(|_| "write a whole number and a unit: 90s, 15m, 2h or 7d".to_owned())?;
    if number == 0 {
        return Err("a grant of zero seconds would end before it began".into());
    }
    number
        .checked_mul(scale)
        .ok_or_else(|| "that is too long".to_owned())
}

/// How long a grant lasts, from the two flags that can name it.
pub fn lifetime(always: bool, duration: Option<&str>, now: u64) -> Result<Lifetime, String> {
    match (always, duration) {
        (true, None) => Ok(Lifetime::Always),
        (false, Some(text)) => Ok(Lifetime::from_now(now, parse_duration(text)?)),
        (true, Some(_)) => Err("choose --always or --for, not both".into()),
        (false, None) => Err("say how long: --for 2h, or --always".into()),
    }
}

/// A device as another device is told about it: its key and, for a device on this network, where it listens:
/// `KEY` or `KEY@ip:port,ip:port`. The same text is shown by the interface and given to `athena connect`.
pub fn connect_code(key: &PeerKey, addrs: &[std::net::SocketAddr]) -> String {
    if addrs.is_empty() {
        return key.to_string();
    }
    let list: Vec<String> = addrs.iter().map(ToString::to_string).collect();
    format!("{key}@{}", list.join(","))
}

/// The device a [`connect_code`] names, and the address to dial it at: its listed addresses, or the key alone, which
/// the relay and lookup resolve. An address is `ip:port` or `name:port`; a name is looked up now, each time the code is
/// read, so that a device behind a name that moves is found where it is today. A name that does not answer is passed
/// over (the key may still be found by the relay); anything else wrong in the text is an error, and nothing is guessed.
pub fn parse_connect_code(text: &str) -> Result<(PeerKey, EndpointAddr), String> {
    let text = text.trim();
    let (key_text, addrs_text) = match text.split_once('@') {
        Some((key, addrs)) => (key, Some(addrs)),
        None => (text, None),
    };
    let key: PeerKey = key_text.parse()?;
    let mut address = EndpointAddr::from(endpoint_id(&key)?);
    if let Some(list) = addrs_text {
        for part in list.split(',') {
            for socket in connect_addresses(part)? {
                address = address.with_ip_addr(socket);
            }
        }
    }
    Ok((key, address))
}

/// How long a name in a connect code is waited for.
const NAME_LOOKUP: std::time::Duration = std::time::Duration::from_secs(3);

/// The addresses one part of a connect code stands for: itself when it is `ip:port`, what the name resolves to when it
/// is `name:port` (none when it does not answer in [`NAME_LOOKUP`]).
fn connect_addresses(part: &str) -> Result<Vec<std::net::SocketAddr>, String> {
    let wrong =
        || format!("`{part}` is not an address like 192.168.1.5:4000 or phone.example.org:4000");
    if let Ok(socket) = part.parse::<std::net::SocketAddr>() {
        if socket.port() == 0 {
            return Err("an address needs a port".into());
        }
        return Ok(vec![socket]);
    }
    let (name, port) = part.rsplit_once(':').ok_or_else(wrong)?;
    let port: u16 = port.parse().map_err(|_| wrong())?;
    if port == 0 {
        return Err("an address needs a port".into());
    }
    if !host_name(name) {
        return Err(wrong());
    }
    // The system's resolver blocks: asked on a thread of its own and waited for a moment, not for as long as it takes.
    let (answer, answered) = std::sync::mpsc::channel();
    let name = name.to_owned();
    std::thread::spawn(move || {
        use std::net::ToSocketAddrs;
        let found: Vec<_> = (name.as_str(), port)
            .to_socket_addrs()
            .map(Iterator::collect)
            .unwrap_or_default();
        let _ = answer.send(found);
    });
    let found = answered.recv_timeout(NAME_LOOKUP).unwrap_or_default();
    if found.is_empty() {
        // Said, not swallowed: with no relay to find the key, this is why the device is not reached.
        tracing::warn!(
            "the name in `{part}` gave no address within {}s",
            NAME_LOOKUP.as_secs()
        );
    }
    Ok(found)
}

/// A DNS name as a connect code may hold one: labels of letters, digits and hyphens, with dots between.
fn host_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_need_a_unit_and_a_positive_number() {
        assert_eq!(parse_duration("90s"), Ok(90));
        assert_eq!(parse_duration("15m"), Ok(900));
        assert_eq!(parse_duration("2h"), Ok(7200));
        assert_eq!(parse_duration("7d"), Ok(604_800));
        for bad in [
            "",
            "90",
            "m",
            "0s",
            "-5m",
            "1.5h",
            "5x",
            "99999999999999999999d",
        ] {
            assert!(parse_duration(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[test]
    fn a_grant_must_say_how_long() {
        assert_eq!(lifetime(true, None, 10), Ok(Lifetime::Always));
        assert_eq!(
            lifetime(false, Some("1m"), 10),
            Ok(Lifetime::Until { unix: 70 })
        );
        assert!(lifetime(false, None, 10).is_err());
        assert!(lifetime(true, Some("1m"), 10).is_err());
    }

    #[test]
    fn a_connect_code_round_trips_and_names_one_device() {
        let id = athena_net::SecretKey::generate().public();
        let key = hex(id.as_bytes());
        let (parsed, addr) = parse_connect_code(&key).unwrap();
        assert_eq!(parsed.to_string(), key);
        assert_eq!(addr.ip_addrs().count(), 0, "a bare key carries no address");

        let sockets: Vec<std::net::SocketAddr> = vec![
            "10.0.0.5:4000".parse().unwrap(),
            "[fd00::5]:4001".parse().unwrap(),
        ];
        let code = connect_code(&parsed, &sockets);
        assert_eq!(code, format!("{key}@10.0.0.5:4000,[fd00::5]:4001"));
        let (again, addr) = parse_connect_code(&code).unwrap();
        assert_eq!(again, parsed);
        assert_eq!(addr.ip_addrs().copied().collect::<Vec<_>>(), sockets);
        assert_eq!(connect_code(&parsed, &[]), key);
    }

    /// A name stands for what it resolves to now; one that is no name at all is refused, and one that does not answer
    /// leaves the key, which a relay may still find.
    #[test]
    fn a_connect_code_may_name_a_device_by_dns() {
        let key = hex(athena_net::SecretKey::generate().public().as_bytes());
        let (_, address) = parse_connect_code(&format!("{key}@localhost:4000")).unwrap();
        let found: Vec<_> = address.ip_addrs().collect();
        assert!(!found.is_empty());
        assert!(
            found
                .iter()
                .all(|a| a.ip().is_loopback() && a.port() == 4000)
        );

        // `.invalid` never resolves (RFC 6761): the key alone is left.
        let (_, address) = parse_connect_code(&format!("{key}@nowhere.invalid:4000")).unwrap();
        assert_eq!(address.ip_addrs().count(), 0);

        for bad in [
            "host:0",
            "host",
            "ho st:5",
            "-host.example:5",
            "host..example:5",
            ":5",
        ] {
            assert!(
                parse_connect_code(&format!("{key}@{bad}")).is_err(),
                "{bad:?} was accepted"
            );
        }
    }

    #[test]
    fn a_connect_code_that_is_not_one_is_refused_whole() {
        let key = hex(athena_net::SecretKey::generate().public().as_bytes());
        for bad in [
            "",
            "nothex",
            &format!("{key}@"),
            &format!("{key}@10.0.0.5"),
            &format!("{key}@10.0.0.5:4000,nope"),
            &format!("{key}@10.0.0.5:0"),
            &format!("{key}@@10.0.0.5:4000"),
        ] {
            assert!(parse_connect_code(bad).is_err(), "{bad:?} was accepted");
        }
        // Surrounding spaces from a paste are not part of the code.
        assert!(parse_connect_code(&format!("  {key}\n")).is_ok());
    }

    fn hex(bytes: &[u8; 32]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
}
