//! Reaching one phone's ADB from this device: ask the phone (saying who this device is), wait while its person decides, then
//! open a way to its ADB. A computer opens a local port that leads to it and connects its own `adb` there ([`open`]); a phone,
//! which has no `adb` and where a local port could be used by any other app, keeps the way in this process and speaks ADB
//! itself ([`open_direct`]). The command line and the windows go through these; each says what happens in its own way
//! through the steps it is given.
#[cfg(feature = "desktop")]
use crate::adb;
use crate::{parse_connect_code, phones::Phones};
use athena_api::{Capability, Card};
#[cfg(feature = "desktop")]
use athena_net::tunnel::{self, Forward};
use athena_net::{
    Endpoint, EndpointAddr, control, control::ControlError, permissions::now, tunnel::Direct,
};
use std::net::SocketAddr;

/// What opening says when the phone does not know this device: it was never paired, or either side unpaired since.
pub const NOT_PAIRED: &str = "the device does not know this one: pair with it again";

/// Where opening is, for the person watching.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The phone is being asked.
    Asking,
    /// The phone allowed ADB; a local port leads to it now.
    Tunnel(SocketAddr),
    /// `adb` is being connected to the port.
    Adb,
}

/// The way to a phone's ADB that this device holds.
pub enum Way {
    /// A local port, with this computer's `adb` connected to it (or left for the caller to connect).
    #[cfg(feature = "desktop")]
    Forward(Forward),
    /// Streams opened in this process, one per command.
    Direct(Direct),
    /// A computer's commands, one stream each ([`athena_net::shell`]): a computer has no ADB.
    Shell(Direct),
}

/// A phone's ADB on this device: the way there, the serial `adb` knows it by (empty for a direct way, which `adb` never
/// sees), and what the phone said about itself.
pub struct Opened {
    pub way: Way,
    pub serial: String,
    pub card: Option<Card>,
}

impl Opened {
    /// Close the way: `adb` is disconnected and the port closed, or the direct connection ended.
    pub async fn close(self) {
        match self.way {
            #[cfg(feature = "desktop")]
            Way::Forward(forward) => {
                adb::disconnect(&self.serial).await;
                forward.stop().await;
            }
            Way::Direct(direct) | Way::Shell(direct) => direct.close().await,
        }
    }

    /// How much was carried so far: the same number again means nothing used it in between.
    pub fn carried(&self) -> u64 {
        match &self.way {
            #[cfg(feature = "desktop")]
            Way::Forward(forward) => forward.carried(),
            Way::Direct(direct) | Way::Shell(direct) => direct.carried(),
        }
    }

    /// The computer's commands, when the device opened is a computer.
    pub fn shell(&self) -> Option<&Direct> {
        match &self.way {
            Way::Shell(direct) => Some(direct),
            _ => None,
        }
    }

    /// The direct way, when that is the way.
    pub fn direct(&self) -> Option<&Direct> {
        match &self.way {
            Way::Direct(direct) => Some(direct),
            #[cfg(feature = "desktop")]
            Way::Forward(_) => None,
            Way::Shell(_) => None,
        }
    }
}

/// What the device asked offers this one: a phone's ADB or a computer's commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offered {
    Adb,
    Shell,
}

/// Ask the device `key` (one of `phones`) what it lets this one do, saying `card` about this device. Where it is dialled,
/// what it said about itself, and what it offers. A device this one is not paired with refuses; nobody is asked there.
async fn knock(
    endpoint: &Endpoint,
    phones: &Phones,
    key: &str,
    card: Option<Card>,
    step: &impl Fn(Step),
) -> Result<(EndpointAddr, Option<Card>, Offered), String> {
    let phone = phones.find(key)?;
    let (_, address) = parse_connect_code(&phone.code)?;
    step(Step::Asking);
    let welcome = match control::hello(endpoint, address.clone(), card).await {
        Ok(welcome) => welcome,
        Err(ControlError::Refused) => return Err(NOT_PAIRED.into()),
        Err(ControlError::Unreachable(_)) => {
            let at = phone.code.split_once('@').map_or("its key", |(_, at)| at);
            return Err(format!(
                "the device did not answer at {at}: is the host on in Athena there?"
            ));
        }
        Err(error) => return Err(error.to_string()),
    };
    let _ = phones.answered(&phone.key, welcome.card.as_ref(), now());
    let _ = phones.offered(&phone.key, &welcome.offered);
    let known = welcome.known();
    let offered = if known.contains(&Capability::AdbTunnel) {
        Offered::Adb
    } else if known.contains(&Capability::Shell) {
        Offered::Shell
    } else {
        return Err("the device offered this one neither ADB nor its commands".into());
    };
    Ok((address, welcome.card, offered))
}

/// A computer opened: its commands, run over streams of this process; there is no port and no `adb`.
fn computer(endpoint: &Endpoint, address: EndpointAddr, card: Option<Card>) -> Opened {
    Opened {
        way: Way::Shell(Direct::shell(endpoint.clone(), address)),
        serial: String::new(),
        card,
    }
}

/// Open the phone `key` (one of `phones`) for `adb`, saying `card` about this computer, telling `step` how it goes.
/// `connect_adb: false` stops after the port is open, for a caller that runs `adb connect` itself.
#[cfg(feature = "desktop")]
pub async fn open(
    endpoint: &Endpoint,
    phones: &Phones,
    key: &str,
    card: Option<Card>,
    port: u16,
    connect_adb: bool,
    step: impl Fn(Step),
) -> Result<Opened, String> {
    let (address, card, offered) = knock(endpoint, phones, key, card, &step).await?;
    if offered == Offered::Shell {
        return Ok(computer(endpoint, address, card));
    }
    let forward = tunnel::listen(
        endpoint.clone(),
        address,
        SocketAddr::from(([127, 0, 0, 1], port)),
    )
    .await
    .map_err(|e| e.to_string())?;
    let serial = forward.local().to_string();
    step(Step::Tunnel(forward.local()));
    if connect_adb {
        step(Step::Adb);
        if let Err(error) = adb::connect(&serial).await {
            forward.stop().await;
            return Err(error);
        }
    }
    Ok(Opened {
        way: Way::Forward(forward),
        serial,
        card,
    })
}

/// Open the phone `key` (one of `phones`) for this process to speak ADB to, saying `card` about this device, telling `step`
/// how it goes. Verify adbd, not just the peer's control channel, before reporting an open link.
pub async fn open_direct(
    endpoint: &Endpoint,
    phones: &Phones,
    key: &str,
    card: Option<Card>,
    step: impl Fn(Step),
) -> Result<Opened, String> {
    let (address, card, offered) = knock(endpoint, phones, key, card, &step).await?;
    if offered == Offered::Shell {
        return Ok(computer(endpoint, address, card));
    }
    step(Step::Adb);
    let direct = Direct::new(endpoint.clone(), address);
    athena_adb::exec::check_ready(direct.open().await?)
        .await
        .map_err(|e| e.to_string())?;
    Ok(Opened {
        way: Way::Direct(direct),
        serial: String::new(),
        card,
    })
}
