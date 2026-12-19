//! One reader, one latest-value slot. No IPC or JSON work on the render thread.
use crate::{paths, wire};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    io,
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use xen::Redraw;

// Only the fields shown by the monitor are deserialised. No device identities,
// commands, terminal output or profile pictures are retained here.
#[derive(Deserialize)]
pub struct Device {
    pub name: String,
    pub paired: bool,
    link: Link,
}

#[derive(Deserialize)]
enum Link {
    Off,
    Opening(serde::de::IgnoredAny),
    Open {},
    Failed(serde::de::IgnoredAny),
}

impl Device {
    pub fn connected(&self) -> bool {
        matches!(self.link, Link::Open {})
    }
    pub fn status(&self) -> &'static str {
        match self.link {
            Link::Open {} => "Connected",
            Link::Opening(_) => "Connecting",
            Link::Failed(_) => "Failed",
            Link::Off if self.paired => "Paired",
            Link::Off => "Not paired",
        }
    }
}

pub struct Snapshot {
    pub devices: Vec<Device>,
    pub connected: Vec<usize>,
    pub summary: String,
    pub hosting: bool,
    pub name: String,
}

type Update = io::Result<Snapshot>;

fn open() -> io::Result<UnixStream> {
    let stream = UnixStream::connect(paths::socket(&paths::state_dir(None)))?;
    if rustix::net::sockopt::socket_peercred(&stream)?.uid != rustix::process::geteuid() {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    Ok(stream)
}

fn get<T: DeserializeOwned>(stream: &mut UnixStream, call: &str) -> io::Result<T> {
    wire::write_frame(stream, &call)?;
    wire::read_frame::<Result<T, String>>(stream)?.map_err(io::Error::other)
}

fn follow(
    mut watch: UnixStream,
    mut data: UnixStream,
    mut publish: impl FnMut(Update),
) -> io::Result<()> {
    wire::write_frame(&mut watch, &"Watch")?;
    watch.set_read_timeout(Some(wire::WATCH_BEAT * 3))?;
    let mut previous = None;
    loop {
        let revision: u64 = wire::read_frame(&mut watch)?;
        if previous == Some(revision) {
            continue;
        } // heartbeat, not a change
        previous = Some(revision);
        let devices: Vec<Device> = get(&mut data, "Phones")?;
        let connected: Vec<usize> = devices
            .iter()
            .enumerate()
            .filter_map(|(i, d)| d.connected().then_some(i))
            .collect();
        publish(Ok(Snapshot {
            summary: format!(
                "{} connected  ·  {} devices",
                connected.len(),
                devices.len()
            ),
            devices,
            connected,
            hosting: get(&mut data, "HostOn")?,
            name: get(&mut data, "ProfileName")?,
        }));
    }
}

pub struct Feed {
    latest: Arc<Mutex<Option<Update>>>,
    sockets: [UnixStream; 2],
    worker: Option<thread::JoinHandle<()>>,
}

impl Feed {
    pub fn start(redraw: Redraw) -> io::Result<Self> {
        let sockets = [open()?, open()?];
        let (watch, data) = (sockets[0].try_clone()?, sockets[1].try_clone()?);
        let latest = Arc::new(Mutex::new(None));
        let slot = Arc::clone(&latest);
        let worker = thread::Builder::new()
            .name("athena-watch".into())
            .spawn(move || {
                let publish = |update| {
                    let was_empty = slot.lock().unwrap().replace(update).is_none();
                    if was_empty {
                        redraw.request();
                    }
                };
                if let Err(error) = follow(watch, data, &publish) {
                    publish(Err(error));
                }
            })?;
        Ok(Self {
            latest,
            sockets,
            worker: Some(worker),
        })
    }
    pub fn take(&self) -> Option<Update> {
        self.latest.lock().unwrap().take()
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        for socket in &self.sockets {
            let _ = socket.shutdown(Shutdown::Both);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn queued_revisions_survive_a_slow_read_but_heartbeats_do_not_reload() {
        let (reader, mut events) = UnixStream::pair().unwrap();
        let (client, mut server) = UnixStream::pair().unwrap();
        let worker = thread::spawn(move || {
            let mut snapshots = Vec::new();
            let result = follow(reader, client, |update| snapshots.push(update.unwrap()));
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
            snapshots
        });
        server
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        events
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        assert_eq!(wire::read_frame::<String>(&mut events).unwrap(), "Watch");
        for revision in [0, 0, 1] {
            wire::write_frame(&mut events, &revision).unwrap();
        }
        events.shutdown(Shutdown::Write).unwrap();
        for link in [json!("Off"), json!({"Open": {"serial": "demo"}})] {
            for (method, value) in [
                (
                    "Phones",
                    json!([{"name":"Test", "paired":true, "link":link}]),
                ),
                ("HostOn", json!(false)),
                ("ProfileName", json!("Auric")),
            ] {
                assert_eq!(wire::read_frame::<String>(&mut server).unwrap(), method);
                wire::write_frame(&mut server, &json!({"Ok":value})).unwrap();
            }
        }
        drop(server);
        let snapshots = worker.join().unwrap();
        assert_eq!(snapshots.len(), 2);
        assert!(snapshots[0].connected.is_empty());
        assert_eq!(snapshots[1].connected, [0]);
    }
}
