//! A named service of another device, for a program that runs here (`athena connect DEVICE NAME --stdio`). While a service of
//! Athena's runs on this computer the stream goes out from its endpoint, for the reason in [`crate::shell_link`].
use crate::{parse_connect_code, phones::Phones};
use athena_api::{Sentence, ServiceName};
use athena_net::{
    Endpoint,
    service::{self, RecvStream, SendStream, ServiceError},
    tunnel::Direct,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, Weak},
};

/// What a service of Athena's is asked over its socket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub service_stream: Wanted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wanted {
    /// A complete key, never a name.
    pub device: String,
    pub service: ServiceName,
}

/// Why there is no stream. A program tells these apart by the exit code (`docs/cli.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The device was not reached.
    Away,
    /// It has no such service for this one.
    NotAllowed,
    /// The program behind it does not run there.
    NotRunning,
    Other,
}

/// The same, with the words for a person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub why: Why,
    pub words: String,
}

impl From<ServiceError> for Refusal {
    fn from(error: ServiceError) -> Self {
        Self {
            why: match error {
                ServiceError::Unreachable(_) => Why::Away,
                ServiceError::Refused | ServiceError::Revoked => Why::NotAllowed,
                ServiceError::NotRunning => Why::NotRunning,
                ServiceError::Busy => Why::Other,
            },
            words: error.to_string(),
        }
    }
}
impl From<Sentence> for Refusal {
    fn from(words: Sentence) -> Self {
        Self {
            why: Why::Other,
            words: words.to_string(),
        }
    }
}

/// The connections that streams are on now, one for each device. One ends with its last stream.
#[derive(Clone, Default)]
pub struct Links {
    open: Arc<Mutex<HashMap<String, Weak<Direct>>>>,
}

/// A stream, with the connection it is on.
pub struct Stream {
    pub tx: SendStream,
    pub rx: RecvStream,
    _on: Arc<Direct>,
}

impl Links {
    /// Opens the wanted service of a kept device from `endpoint`.
    pub async fn open(
        &self,
        home: &Path,
        endpoint: &Endpoint,
        wanted: &Wanted,
    ) -> Result<Stream, Refusal> {
        let phone = Phones::new(home).get(&wanted.device)?;
        let (_, address) = parse_connect_code(&phone.code)?;
        let device = {
            let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            open.retain(|_, device| device.strong_count() > 0);
            match open.get(&wanted.device).and_then(Weak::upgrade) {
                Some(device) => device,
                None => {
                    let device = Arc::new(Direct::services(endpoint.clone(), address));
                    open.insert(wanted.device.clone(), Arc::downgrade(&device));
                    device
                }
            }
        };
        let (tx, rx) = service::open(&device, wanted.service.clone()).await?;
        Ok(Stream {
            tx,
            rx,
            _on: device,
        })
    }
}

#[cfg(unix)]
pub use unix::{attach, serve};

#[cfg(unix)]
mod unix {
    use super::{Refusal, Request, Stream, Wanted};
    use crate::paths::{serve_socket, socket};
    use athena_api::{Sentence, frame, sentence};
    use std::{io::ErrorKind, path::Path, time::Duration};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt, copy},
        net::UnixStream,
        time::timeout,
    };

    /// The stream through the service of Athena's that runs here; `None` when none runs, or one that knows of no services.
    pub async fn attach(home: &Path, wanted: &Wanted) -> Result<Option<UnixStream>, Refusal> {
        for path in [socket(home), serve_socket(home)] {
            if let Some(stream) = attach_at(&path, wanted).await? {
                return Ok(Some(stream));
            }
        }
        Ok(None)
    }

    async fn attach_at(path: &Path, wanted: &Wanted) -> Result<Option<UnixStream>, Refusal> {
        let mut line = match UnixStream::connect(path).await {
            Ok(line) => line,
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
                return Ok(None);
            }
            Err(e) => return Err(broken(e)),
        };
        if line.peer_cred().map_err(broken)?.uid() != rustix::process::geteuid().as_raw() {
            return Err(sentence!("the local service belongs to another user").into());
        }
        let asked = frame::encode(&Request {
            service_stream: wanted.clone(),
        })
        .map_err(Sentence::from)?;
        // Longer than the service itself waits for the device.
        let answer = timeout(Duration::from_secs(70), async {
            line.write_all(&asked).await?;
            let mut head = [0; 4];
            // One from before services closes on a call it does not know.
            if line.read(&mut head[..1]).await? == 0 {
                return Ok(None);
            }
            line.read_exact(&mut head[1..]).await?;
            let length = frame::body_len(head).map_err(|_| ErrorKind::InvalidData)?;
            let mut body = vec![0; length];
            line.read_exact(&mut body).await?;
            std::io::Result::Ok(Some(body))
        })
        .await
        .map_err(|_| Refusal::from(sentence!("the local service did not answer in time")))?;
        let Some(body) = answer.map_err(broken)? else {
            return Ok(None);
        };
        frame::decode::<Result<(), Refusal>>(&body).map_err(Sentence::from)??;
        Ok(Some(line))
    }

    fn broken(error: std::io::Error) -> Refusal {
        sentence!("cannot reach the local service: {reason}", reason = error).into()
    }

    /// Answers the program at the other end of `local`, whose account was checked, and carries the stream until either side is
    /// done with it.
    pub async fn serve(mut local: UnixStream, opened: Result<Stream, Refusal>) {
        let (answer, stream) = match opened {
            Ok(stream) => (Ok(()), Some(stream)),
            Err(refusal) => (Err(refusal), None),
        };
        let Ok(bytes) = frame::encode::<Result<(), Refusal>>(&answer) else {
            return;
        };
        if local.write_all(&bytes).await.is_err() {
            return;
        }
        let Some(mut stream) = stream else { return };
        let (mut from, mut to) = local.split();
        let up = async {
            // The end of what is written here is the end of this side only: the program there may still answer.
            if copy(&mut from, &mut stream.tx).await.is_ok() && stream.tx.finish().is_ok() {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            // The other side ended, or was cut: nothing more comes.
            _ = copy(&mut stream.rx, &mut to) => {}
            () = up => {}
        }
    }
}
