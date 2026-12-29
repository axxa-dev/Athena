//! Starting the privileged process from the phone itself, the way Shizuku and Stellar do: this app pairs with the phone's own
//! `adbd` once (wireless debugging), and from then on connects to it and runs the start command as the shell user. The Java side
//! finds the ports (the system's network-service discovery) and asks the person for the pairing code; what is done with them is
//! here.
use athena_adb::{AdbConnection, AdbKey, PairError, offers_tls};
use athena_api::{Sentence, sentence};
use athena_app::owner::Owner;
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// What the phone's list of paired devices shows for this app.
const KEY_NAME: &str = "Athena";
/// The setting that remembers a pairing: the phone's GUID.
const PAIRED: &str = "adb_paired";

fn address(host: &str, port: i32) -> Result<SocketAddr, Sentence> {
    let ip: IpAddr = host
        .parse()
        .map_err(|_| sentence!("{host} is not an address", host = host))?;
    let port = u16::try_from(port).map_err(|_| sentence!("{port} is not a port", port = &port))?;
    Ok(SocketAddr::new(ip, port))
}

/// The range the system hands out to a listener that asked for any port, as `adbd` does for wireless debugging.
fn listener_ports() -> (u16, u16) {
    std::fs::read_to_string("/proc/sys/net/ipv4/ip_local_port_range")
        .ok()
        .and_then(|text| {
            let mut words = text.split_whitespace().map(|word| word.parse::<u16>().ok());
            Some((words.next()??, words.next()??))
        })
        .filter(|(low, high)| low <= high)
        .unwrap_or((32_768, 60_999))
}

/// This phone's own wireless-debugging port, asked of the phone itself: some systems (an ASUS ROG phone, for one) never announce
/// it on the network, so the system's service discovery cannot find it. Each local port in the listener range is offered a
/// `CNXN`; only `adbd` answers it with `STLS`. Closed local ports refuse at once, so the whole range takes about a second.
pub(crate) fn local_port() -> Option<u16> {
    answering_ports(true).first().copied()
}

/// The same port, for carrying a caller's session: only when a single listener answers so. Any app may listen on this phone
/// and answer as `adbd` does, so between two nothing is chosen.
pub(crate) fn only_local_port() -> Option<u16> {
    only(&answering_ports(false))
}

fn only(ports: &[u16]) -> Option<u16> {
    match ports {
        [port] => Some(*port),
        _ => None,
    }
}

/// The local ports that answer as a wireless-debugging `adbd`; no more are looked for after one when `first` is enough.
fn answering_ports(first: bool) -> Vec<u16> {
    const LANES: usize = 8;
    let (low, high) = listener_ports();
    let found = Mutex::new(Vec::new());
    let enough = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for lane in 0..LANES {
            let (found, enough) = (&found, &enough);
            scope.spawn(move || {
                for port in (u32::from(low) + lane as u32..=u32::from(high)).step_by(LANES) {
                    if enough.load(Ordering::Relaxed) {
                        return;
                    }
                    let Ok(port) = u16::try_from(port) else {
                        return;
                    };
                    let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
                    if offers_tls(address, Duration::from_millis(500)) {
                        found
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push(port);
                        enough.store(first, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    found
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn key(directory: &Path) -> Result<AdbKey, Sentence> {
    AdbKey::load_or_create(directory, KEY_NAME).map_err(Sentence::quoted)
}

/// Pair with the pairing dialog at `host:port` using `code`. Remembered on success.
pub(crate) fn pair(
    owner: &Owner,
    directory: &Path,
    host: &str,
    port: i32,
    code: &str,
) -> Result<(), Sentence> {
    let digits: String = code.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 6 {
        return Err(sentence!("The pairing code has six digits."));
    }
    let guid = athena_adb::pair(address(host, port)?, &digits, &key(directory)?).map_err(
        |error| match error {
            PairError::WrongCode => sentence!(
                "The code was wrong, or the pairing dialog closed. Open it again and type the new code."
            ),
            other => Sentence::quoted(other),
        },
    )?;
    owner
        .settings()
        .set(PAIRED, if guid.is_empty() { "yes" } else { &guid })?;
    speak_for_callers(owner);
    owner.permissions().touch();
    Ok(())
}

/// Devices the person allowed reach this phone's ADB through this app's paired key, once there is one (see
/// [`athena_adb::speak_for`]): they need no pairing of their own. Before pairing their bytes go to `adbd` as they are.
pub(crate) fn speak_for_callers(owner: &Owner) {
    let key = if paired(owner) {
        key(owner.home()).ok().map(std::sync::Arc::new)
    } else {
        None
    };
    owner.set_adb_key(key);
}

/// Whether this app has paired with the phone's `adbd`, as far as it knows. A start whose privileged service attached marks it
/// again ([`mark_paired`]), so a lost mark never asks the person to pair a phone that still trusts this app's key.
pub(crate) fn paired(owner: &Owner) -> bool {
    owner
        .settings()
        .get(PAIRED)
        .is_some_and(|value| !value.is_empty())
}

/// The privileged service started over wireless debugging attached to this app (`Starter.java`, after `ManagerLink` checked its
/// uid): the phone's `adbd` admitted this app's key, so it is paired whatever this app remembered. A listener's answer alone is
/// not that proof: whatever listens on this phone may speak TLS.
pub(crate) fn mark_paired(owner: &Owner) -> Result<(), Sentence> {
    if paired(owner) {
        return Ok(());
    }
    owner.settings().set(PAIRED, "yes")?;
    speak_for_callers(owner);
    owner.permissions().touch();
    Ok(())
}

/// Connect to `adbd` at `host:port` and run `command` with the shell's rights. What it printed. A refused key never forgets the
/// pairing: whichever listener answered is not proof that this phone's `adbd` stopped trusting the key.
pub(crate) fn run(
    directory: &Path,
    host: &str,
    port: i32,
    command: &str,
) -> Result<String, Sentence> {
    let key = key(directory)?;
    let mut connection =
        AdbConnection::connect(address(host, port)?, &key, Duration::from_secs(60))
            .map_err(Sentence::quoted)?;
    let output = connection.shell(command).map_err(Sentence::quoted)?;
    Ok(String::from_utf8_lossy(&output).into_owned())
}

#[cfg(test)]
mod tests {
    use super::only;

    #[test]
    fn a_session_is_carried_only_to_the_one_listener_that_answers_as_adbd() {
        assert_eq!(only(&[]), None);
        assert_eq!(only(&[41_000]), Some(41_000));
        assert_eq!(only(&[41_000, 42_000]), None);
    }
}
