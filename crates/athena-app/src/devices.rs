//! The devices this one knows, for another program of the same person: `athena devices --json`. What is said here once is
//! said the same way for good, and more may be added beside it.
use crate::{
    desk::{Desk, LinkState, Presence},
    look,
    paths::{UnixStream, socket},
    phones::{Phone, Phones},
};
use athena_api::{Sentence, ServiceName, sentence};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Write},
    path::Path,
    time::Duration,
};

/// The version of what is said. Another one means something else by the same names.
const VERSION: u32 = 1;
/// How long the service may take to answer.
const TIME: Duration = Duration::from_secs(10);

/// All of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Devices {
    pub version: u32,
    pub devices: Vec<Device>,
}

/// One of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// What it is known by, whatever it is called: any command takes it for the name.
    pub key: String,
    pub name: String,
    pub kind: Kind,
    /// Both people agreed to it: it lets this one in, and is let in here.
    pub paired: bool,
    pub state: State,
    /// `athena connect` gives a terminal on it.
    pub terminal: bool,
    /// The services of other programs it offers this one, as it last said.
    #[serde(default)]
    pub services: Vec<ServiceName>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Phone,
    Computer,
    /// It did not answer yet.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Here,
    /// It is reached, and it says that it sleeps.
    Asleep,
    /// It was looked for and not reached.
    Away,
    /// Nobody looked: it is not paired, or the service does not run.
    Unknown,
}

/// What a service is asked over its socket.
#[derive(Clone, Copy, Serialize)]
enum Call {
    Devices,
    Watch,
}

impl Device {
    fn of(phone: Phone, state: State) -> Self {
        let kind = match (phone.is_computer(), phone.offers.is_empty()) {
            (true, _) => Kind::Computer,
            (false, true) => Kind::Unknown,
            (false, false) => Kind::Phone,
        };
        Self {
            kind,
            paired: phone.paired,
            state,
            terminal: phone.paired && kind == Kind::Computer,
            services: (phone.offers.iter())
                .filter_map(|offer| ServiceName::from_offered(offer))
                .collect(),
            key: phone.key,
            name: phone.name,
        }
    }
}

impl Devices {
    fn new(devices: impl Iterator<Item = Device>) -> Self {
        Self {
            version: VERSION,
            devices: devices.collect(),
        }
    }

    /// As the service knows them, which looks after them.
    pub fn of(desk: &Desk) -> Self {
        Self::new(desk.phones().into_iter().map(|view| {
            // A way that was opened stays open while its device is away, and works again when that is back.
            let state = match (view.presence, &view.state) {
                (Some(Presence::Online), _) | (None, LinkState::Open { .. }) => State::Here,
                (Some(Presence::Sleeping), _) => State::Asleep,
                (Some(Presence::Offline), _) => State::Away,
                (None, _) => State::Unknown,
            };
            Device::of(view.phone, state)
        }))
    }

    /// As the service of the folder `home` says, or without one what is kept there.
    pub fn read(home: &Path) -> Self {
        asked(home).unwrap_or_else(|_| {
            let kept = Phones::new(home).list().into_iter();
            Self::new(kept.map(|phone| Device::of(phone, State::Unknown)))
        })
    }

    /// Tells them now and whenever something of them is different, until `tell` wants no more. It ends with the service.
    pub fn follow(home: &Path, mut tell: impl FnMut(&Self) -> bool) -> Result<(), Sentence> {
        let ended = |error: io::Error| match error.kind() {
            io::ErrorKind::UnexpectedEof => sentence!("Athena's background service ended."),
            _ => sentence!(
                "Athena's background service does not answer: {reason}",
                reason = error
            ),
        };
        let mut line = connect(home).map_err(ended)?;
        line.write_all(&look::written(&Call::Watch).map_err(ended)?)
            .map_err(ended)?;
        // It speaks when something is different, however long that takes.
        line.set_read_timeout(None).map_err(ended)?;
        let mut last = None;
        loop {
            look::read::<serde_json::Value>(&mut line).map_err(ended)?;
            let now = asked(home).map_err(ended)?;
            if last.as_ref() != Some(&now) {
                if !tell(&now) {
                    return Ok(());
                }
                last = Some(now);
            }
        }
    }
}

fn connect(home: &Path) -> io::Result<UnixStream> {
    let stream = UnixStream::connect(socket(home))?;
    stream.set_read_timeout(Some(TIME))?;
    stream.set_write_timeout(Some(TIME))?;
    Ok(stream)
}

fn asked(home: &Path) -> io::Result<Devices> {
    let mut stream = connect(home)?;
    stream.write_all(&look::written(&Call::Devices)?)?;
    look::read::<Result<Devices, Sentence>>(&mut stream)?
        .map_err(|why| io::Error::other(why.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_another_program_reads_stays_as_it_is() {
        let home = tempfile::tempdir().unwrap();
        let kept = serde_json::json!([
            {"key": "k1", "code": "", "name": "Lab", "paired": true, "offers": ["shell", "service:notes"]},
            {"key": "k2", "code": "", "name": "NX", "paired": true, "offers": ["adb_tunnel"]},
            {"key": "k3", "code": "", "name": "New"},
        ]);
        std::fs::write(home.path().join("phones.json"), kept.to_string()).unwrap();
        assert_eq!(
            serde_json::to_value(Devices::read(home.path())).unwrap(),
            serde_json::json!({"version": 1, "devices": [
                {"key": "k1", "name": "Lab", "kind": "computer", "paired": true, "state": "unknown", "terminal": true, "services": ["notes"]},
                {"key": "k2", "name": "NX", "kind": "phone", "paired": true, "state": "unknown", "terminal": false, "services": []},
                {"key": "k3", "name": "New", "kind": "unknown", "paired": false, "state": "unknown", "terminal": false, "services": []},
            ]})
        );
        // Nobody would ever say that something is different.
        assert!(Devices::follow(home.path(), |_| true).is_err());
    }
}
