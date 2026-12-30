//! One local socket for one command or terminal. The daemon owns the connection, not the
//! command: the caller speaks the same shell protocol as it would on a direct QUIC stream.
//!
//! Whatever runs on this device goes out from the host's endpoint while there is one. A relay knows one connection for one
//! key: a second endpoint of the same device takes the relay from the first, and the host is not reached until it ends.
pub use crate::paths::{serve_socket, socket};
#[cfg(unix)]
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// A complete peer key, never the currently selected device or a display name.
    pub shell_stream: String,
}

#[cfg(unix)]
pub use unix::{attach, lend, reach, serve};

#[cfg(unix)]
mod unix {
    use super::{Path, Request, serve_socket, socket};
    use crate::look::{Look, Looked};
    use crate::service_link::{self, Links};
    use crate::{phones::Phones, profile::Profile};
    use athena_api::frame;
    use athena_api::{Sentence, sentence};
    use athena_net::tunnel::Direct;
    use athena_net::{Endpoint, control, permissions::now};
    use std::{io::ErrorKind, time::Duration};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
    };

    /// None means no service, a pre-stream service, or one that cannot give this device's shell. Never
    /// replay an operation: only a key is exchanged before the handoff is acknowledged.
    pub async fn attach(home: &Path, key: &str) -> Result<Option<UnixStream>, Sentence> {
        for path in [socket(home), serve_socket(home)] {
            if let Some(stream) = attach_at(&path, key).await? {
                return Ok(Some(stream));
            }
        }
        Ok(None)
    }

    async fn attach_at(path: &Path, key: &str) -> Result<Option<UnixStream>, Sentence> {
        // As long as the service may take to greet a device and then connect to its shell.
        tokio::time::timeout(Duration::from_secs(70), async {
            let mut socket = match UnixStream::connect(path).await {
                Ok(socket) => socket,
                Err(e)
                    if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) =>
                {
                    return Ok(None);
                }
                Err(e) => {
                    return Err(sentence!(
                        "cannot reach the local service: {reason}",
                        reason = e
                    ));
                }
            };
            if socket.peer_cred().map_err(Sentence::quoted)?.uid()
                != rustix::process::geteuid().as_raw()
            {
                return Err(sentence!("the local service belongs to another user"));
            }
            let request = Request {
                shell_stream: key.to_owned(),
            };
            let bytes = frame::encode(&request)?;
            socket.write_all(&bytes).await.map_err(Sentence::quoted)?;
            let mut head = [0; 4];
            // Old services close on an unknown call, before writing any part of an answer.
            if socket
                .read(&mut head[..1])
                .await
                .map_err(Sentence::quoted)?
                == 0
            {
                return Ok(None);
            }
            socket
                .read_exact(&mut head[1..])
                .await
                .map_err(Sentence::quoted)?;
            let mut body = vec![0; frame::body_len(head)?];
            socket
                .read_exact(&mut body)
                .await
                .map_err(Sentence::quoted)?;
            let ready = frame::decode::<Result<bool, String>>(&body)?.map_err(Sentence::quoted)?;
            Ok(ready.then_some(socket))
        })
        .await
        .map_err(|_| sentence!("the local service did not answer in time"))?
    }

    /// The shell of the kept device `key` from `endpoint`; `None` when it has none to give (a phone).
    pub async fn reach(
        home: &Path,
        endpoint: &Endpoint,
        key: &str,
    ) -> Result<Option<Direct>, Sentence> {
        let phones = Phones::new(home);
        let phone = phones.get(key)?;
        let (_, address) = crate::parse_connect_code(&phone.code)?;
        if !phone.is_computer() {
            // Not asked yet, or a phone when it last was.
            let welcome = control::hello(endpoint, address.clone(), Profile::load(home).card())
                .await
                .map_err(Sentence::quoted)?;
            phones.answered(&phone.key, welcome.card.as_ref(), now())?;
            phones.offered(&phone.key, &welcome.offered)?;
            if !phones.get(&phone.key)?.is_computer() {
                return Ok(None);
            }
        }
        Ok(Some(Direct::shell(endpoint.clone(), address)))
    }

    /// What is asked over the socket of a host with no window.
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Asked {
        Look(Look),
        Shell(Request),
        Service(service_link::Request),
    }

    /// Lend `endpoint`, a host's with no window, to the commands this person runs beside it, and `look` again at what is kept
    /// when one of them changed it, until dropped.
    pub async fn lend(
        home: std::path::PathBuf,
        endpoint: Endpoint,
        look: impl Fn() -> Looked + Send + Sync + 'static,
    ) -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let path = serve_socket(&home);
        if UnixStream::connect(&path).await.is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&path);
        let listener = tokio::net::UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        let mine = rustix::process::geteuid().as_raw();
        // What was changed before anybody could ask.
        let _ = look();
        let look = std::sync::Arc::new(look);
        let links = Links::default();
        loop {
            let (mut socket, _) = listener.accept().await?;
            if !socket.peer_cred().is_ok_and(|peer| peer.uid() == mine) {
                continue;
            }
            let (home, endpoint, look) = (home.clone(), endpoint.clone(), look.clone());
            let links = links.clone();
            tokio::spawn(async move {
                let asked = tokio::time::timeout(Duration::from_secs(5), async {
                    let mut head = [0; 4];
                    socket.read_exact(&mut head).await.ok()?;
                    let mut body = vec![0; frame::body_len(head).ok()?];
                    socket.read_exact(&mut body).await.ok()?;
                    frame::decode::<Asked>(&body).ok()
                });
                match asked.await {
                    Ok(Some(Asked::Shell(request))) => {
                        let shell = reach(&home, &endpoint, &request.shell_stream).await;
                        serve(socket, shell).await;
                    }
                    Ok(Some(Asked::Service(request))) => {
                        let wanted = request.service_stream;
                        let opened = links.open(&home, &endpoint, &wanted).await;
                        service_link::serve(socket, opened).await;
                    }
                    Ok(Some(Asked::Look(Look::Look))) => {
                        if let Ok(answer) = frame::encode(&look()) {
                            let _ = socket.write_all(&answer).await;
                        }
                    }
                    _ => {}
                }
            });
        }
    }

    /// Called only after the daemon has checked the local caller's credentials.
    pub async fn serve(mut socket: UnixStream, shell: Result<Option<Direct>, Sentence>) {
        let streams = match shell {
            Ok(Some(shell)) => shell.open_bi().await.map(Some),
            Ok(None) => Ok(None),
            Err(words) => Err(words),
        };
        // A command of another version may ask: it hears the English words.
        let reply = streams
            .as_ref()
            .map(Option::is_some)
            .map_err(Sentence::to_string);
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

    /// `athena serve` lends its own endpoint: the device asked sees the host's key and one endpoint, also when it was never
    /// asked before. What the device says is said here too.
    #[tokio::test]
    async fn a_host_without_a_window_lends_its_endpoint() {
        let home = tempfile::tempdir().unwrap();
        let mine = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
        let there = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
        let permissions = Permissions::in_memory();
        let me = Principal::peer(peer_key(mine.id()));
        permissions.pair(me.clone(), Capability::Shell).unwrap();
        let addrs: Vec<_> = there.addr().ip_addrs().copied().collect();
        let code = crate::connect_code(&peer_key(there.id()), &addrs);
        let phones = crate::phones::Phones::new(home.path());
        let key = phones.add(&code).unwrap();
        let _host = Host::start_shell(there, permissions.clone());
        let looks = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let look = {
            let looks = looks.clone();
            move || {
                looks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Ok(())
            }
        };
        let lending = tokio::spawn(lend(home.path().to_owned(), mine, look));
        while !serve_socket(home.path()).exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // Once by itself, for what was changed before it could be asked, and then whenever a command says so.
        let folder = home.path().to_owned();
        let told = tokio::task::spawn_blocking(move || crate::look::again(&folder));
        assert_eq!(told.await.unwrap(), Ok(()));
        assert_eq!(looks.load(std::sync::atomic::Ordering::Relaxed), 2);
        for _ in 0..2 {
            let socket = attach(home.path(), &key).await.unwrap().unwrap();
            let (read, write) = tokio::io::split(socket);
            let mut shown = Vec::new();
            let output = |b: &[u8]| shown.extend_from_slice(b);
            let ended = shell::run(write, read, "printf lent", output, std::future::pending());
            assert_eq!(ended.await.unwrap(), Some(0));
            assert_eq!(shown, b"lent");
        }
        // Input goes through the lent socket too, and its end is not read as the caller leaving.
        {
            let socket = attach(home.path(), &key).await.unwrap().unwrap();
            let (read, write) = tokio::io::split(socket);
            let (pieces, input) = tokio::sync::mpsc::channel(2);
            pieces.try_send(Ok(b"relayed".to_vec())).unwrap();
            pieces.try_send(Ok(Vec::new())).unwrap();
            let mut shown = Vec::new();
            let output = |b: &[u8]| shown.extend_from_slice(b);
            let command = "sleep 1; cat";
            let stop = std::future::pending();
            let ended = shell::run_with_input(write, read, command, Some(input), output, stop);
            assert_eq!(ended.await.unwrap(), Some(0));
            assert_eq!(shown, b"relayed");
        }
        assert!(phones.find(&key).unwrap().paired);
        permissions.revoke_principal(&me).unwrap();
        // Refused as it is reached or as it is asked to run: never run.
        if let Ok(socket) = attach(home.path(), &key).await {
            let (read, write) = tokio::io::split(socket.unwrap());
            let mut shown = Vec::new();
            let output = |b: &[u8]| shown.extend_from_slice(b);
            let ended = shell::run(write, read, "printf no", output, std::future::pending());
            assert_ne!(ended.await, Ok(Some(0)));
            assert!(shown.is_empty());
        }
        lending.abort();
    }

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
                        serve(
                            socket,
                            Ok((req.shell_stream == key).then(|| shared.clone())),
                        )
                        .await;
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
