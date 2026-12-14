//! One local socket for one command or terminal. The daemon owns the connection, not the
//! command: the caller speaks the same shell protocol as it would on a direct QUIC stream.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// A complete peer key, never the currently selected device or a display name.
    pub shell_stream: String,
}

pub fn socket(home: &Path) -> PathBuf {
    home.join("daemon.sock")
}

#[cfg(unix)]
pub use unix::{attach, serve};

#[cfg(unix)]
mod unix {
    use super::{Path, Request, socket};
    use athena_api::frame;
    use athena_net::tunnel::Direct;
    use std::{io::ErrorKind, time::Duration};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
    };

    /// None means no service, a pre-stream service, or this device isn't open in it. Never
    /// replay an operation: only a key is exchanged before the handoff is acknowledged.
    pub async fn attach(home: &Path, key: &str) -> Result<Option<UnixStream>, String> {
        tokio::time::timeout(Duration::from_secs(30), async {
            let mut socket = match UnixStream::connect(socket(home)).await {
                Ok(socket) => socket,
                Err(e)
                    if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) =>
                {
                    return Ok(None);
                }
                Err(e) => return Err(format!("cannot reach the local service: {e}")),
            };
            if socket.peer_cred().map_err(|e| e.to_string())?.uid()
                != rustix::process::geteuid().as_raw()
            {
                return Err("the local service belongs to another user".into());
            }
            let request = Request {
                shell_stream: key.to_owned(),
            };
            let bytes = frame::encode(&request).map_err(|e| e.to_string())?;
            socket.write_all(&bytes).await.map_err(|e| e.to_string())?;
            let mut head = [0; 4];
            // Old services close on an unknown call, before writing any part of an answer.
            if socket
                .read(&mut head[..1])
                .await
                .map_err(|e| e.to_string())?
                == 0
            {
                return Ok(None);
            }
            socket
                .read_exact(&mut head[1..])
                .await
                .map_err(|e| e.to_string())?;
            let mut body = vec![0; frame::body_len(head).map_err(|e| e.to_string())?];
            socket
                .read_exact(&mut body)
                .await
                .map_err(|e| e.to_string())?;
            let ready =
                frame::decode::<Result<bool, String>>(&body).map_err(|e| e.to_string())??;
            Ok(ready.then_some(socket))
        })
        .await
        .map_err(|_| "the local service did not answer in time".to_owned())?
    }

    /// Called only after the daemon has checked the local caller's credentials.
    pub async fn serve(mut socket: UnixStream, shell: Option<Direct>) {
        let streams = match shell {
            Some(shell) => shell.open_bi().await.map(Some),
            None => Ok(None),
        };
        let reply = streams.as_ref().map(Option::is_some);
        let Ok(bytes) = frame::encode(&reply) else {
            return;
        };
        if socket.write_all(&bytes).await.is_ok()
            && let Ok(Some((tx, rx))) = streams
        {
            athena_net::shell::relay(socket, tx, rx).await;
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use athena_api::Capability;
    use athena_core::Principal;
    use athena_net::{Host, Permissions, Reach, SecretKey, bind, peer_key, shell, tunnel::Direct};
    use std::time::Duration;
    use tokio::{io::AsyncReadExt, net::UnixListener};

    #[tokio::test]
    async fn one_cli_stream_leaves_other_commands_on_the_shared_connection_alive() {
        tokio::time::timeout(Duration::from_secs(30), async {
            let dir = tempfile::tempdir().unwrap();
            assert!(attach(dir.path(), "unopened").await.unwrap().is_none());
            let listener = UnixListener::bind(socket(dir.path())).unwrap();
            let client = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
            let host = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
            let permissions = Permissions::in_memory();
            permissions
                .pair(Principal::peer(peer_key(client.id())), Capability::Shell)
                .unwrap();
            let key = host.id().to_string();
            let shared = Direct::shell(client, host.addr());
            let _host = Host::start_shell(host, permissions);
            let (tx, rx) = shared.open_bi().await.unwrap();
            let service = tokio::spawn({
                let key = key.clone();
                let shared = shared.clone();
                async move {
                    for _ in 0..2 {
                        let (mut socket, _) = listener.accept().await.unwrap();
                        let mut head = [0; 4];
                        socket.read_exact(&mut head).await.unwrap();
                        let mut body = vec![0; athena_api::frame::body_len(head).unwrap()];
                        socket.read_exact(&mut body).await.unwrap();
                        let req: Request = athena_api::frame::decode(&body).unwrap();
                        serve(socket, (req.shell_stream == key).then(|| shared.clone())).await;
                    }
                }
            });
            assert!(attach(dir.path(), "unopened").await.unwrap().is_none());
            let socket = attach(dir.path(), &key).await.unwrap().unwrap();
            let (read, write) = tokio::io::split(socket);
            let mut shown = Vec::new();
            let code = shell::run(
                write,
                read,
                "printf from-cli; exit 23",
                |b| shown.extend_from_slice(b),
                std::future::pending(),
            )
            .await
            .unwrap();
            assert_eq!((shown.as_slice(), code), (&b"from-cli"[..], Some(23)));
            service.await.unwrap();
            let mut shown = Vec::new();
            let code = shell::run(
                tx,
                rx,
                "printf from-window",
                |b| shown.extend_from_slice(b),
                std::future::pending(),
            )
            .await
            .unwrap();
            assert_eq!((shown.as_slice(), code), (&b"from-window"[..], Some(0)));
        })
        .await
        .expect("the CLI and window must not wait on each other");
    }
}
