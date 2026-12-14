//! Starting the privileged process from the phone itself, the way Shizuku and Stellar do: this app pairs with the phone's own
//! `adbd` once (wireless debugging), and from then on connects to it and runs the start command as the shell user. The Java side
//! finds the ports (the system's network-service discovery) and asks the person for the pairing code; what is done with them is
//! here.
use athena_adb::{AdbConnection, AdbError, AdbKey, PairError};
use athena_app::owner::Owner;
use std::{
    net::{IpAddr, SocketAddr},
    path::Path,
    time::Duration,
};

/// What the phone's list of paired devices shows for this app.
const KEY_NAME: &str = "Athena";
/// The setting that remembers a pairing: the phone's GUID.
const PAIRED: &str = "adb_paired";

fn address(host: &str, port: i32) -> Result<SocketAddr, String> {
    let ip: IpAddr = host
        .parse()
        .map_err(|_| format!("{host} is not an address"))?;
    let port = u16::try_from(port).map_err(|_| format!("{port} is not a port"))?;
    Ok(SocketAddr::new(ip, port))
}

fn key(directory: &Path) -> Result<AdbKey, String> {
    AdbKey::load_or_create(directory, KEY_NAME).map_err(|error| error.to_string())
}

/// Pair with the pairing dialog at `host:port` using `code`. Remembered on success.
pub(crate) fn pair(
    owner: &Owner,
    directory: &Path,
    host: &str,
    port: i32,
    code: &str,
) -> Result<(), String> {
    let digits: String = code.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 6 {
        return Err("The pairing code has six digits.".to_owned());
    }
    let guid = athena_adb::pair(address(host, port)?, &digits, &key(directory)?).map_err(|error| match error {
        PairError::WrongCode => "The code was wrong, or the pairing dialog closed. Open it again and type the new code.".to_owned(),
        other => other.to_string(),
    })?;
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

/// Whether this app has paired with the phone's `adbd`, as far as it knows (the person can remove the pairing on the phone; the
/// next connection finds that out and forgets it).
pub(crate) fn paired(owner: &Owner) -> bool {
    owner
        .settings()
        .get(PAIRED)
        .is_some_and(|value| !value.is_empty())
}

/// Connect to `adbd` at `host:port` and run `command` with the shell's rights. What it printed.
pub(crate) fn run(
    owner: &Owner,
    directory: &Path,
    host: &str,
    port: i32,
    command: &str,
) -> Result<String, String> {
    let key = key(directory)?;
    let mut connection =
        AdbConnection::connect(address(host, port)?, &key, Duration::from_secs(60)).map_err(
            |error| {
                if matches!(error, AdbError::NotPaired(_)) {
                    // Removed on the phone, or never there: the next start asks for pairing again.
                    let _ = owner.settings().set(PAIRED, "");
                    speak_for_callers(owner);
                    owner.permissions().touch();
                }
                error.to_string()
            },
        )?;
    let output = connection
        .shell(command)
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&output).into_owned())
}
