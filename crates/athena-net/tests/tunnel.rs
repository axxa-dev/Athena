//! The tunnel and the control protocol between two real endpoints in one process, with a stand-in
//! for adbd. These prove the transport, the permission checks and the cleanup. They do not prove
//! compatibility with a real `adbd`; see `real_adb_client_speaks_through_the_tunnel` and
//! `scripts/phone-gate.sh` for that.
use athena_api::{Capability, Card};
use athena_core::{Lifetime, Outcome, Principal};
use athena_net::{
    Endpoint, Host, Permissions, Reach, SecretKey, bind,
    control::{self, ControlError},
    peer_key,
    permissions::now,
    tunnel::{self, AdbTarget, LoopbackTarget},
};
use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const CAP: Capability = Capability::AdbTunnel;

/// A stand-in for adbd: answers every request with its reverse and counts the connections that
/// reached it.
async fn fake_adb() -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let reached = Arc::new(AtomicUsize::new(0));
    let counter = reached.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            counter.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buffer = vec![0_u8; 4096];
                while let Ok(count) = socket.read(&mut buffer).await {
                    if count == 0 {
                        break;
                    }
                    buffer[..count].reverse();
                    if socket.write_all(&buffer[..count]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (address, reached)
}

struct Rig {
    phone: Host,
    phone_addr: iroh::EndpointAddr,
    controller: Endpoint,
    controller_principal: Principal,
    permissions: Permissions,
    reached: Arc<AtomicUsize>,
}

async fn rig(grant: Option<Lifetime>) -> Rig {
    let (adb, reached) = fake_adb().await;
    let permissions = Permissions::in_memory();
    let phone_endpoint = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let controller = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let controller_principal = Principal::peer(peer_key(controller.id()));
    if let Some(lifetime) = grant {
        permissions
            .grant(controller_principal.clone(), CAP, lifetime)
            .unwrap();
    }
    let phone_addr = phone_endpoint.addr();
    let target: Arc<dyn AdbTarget> = Arc::new(LoopbackTarget::new(adb).unwrap());
    let phone = Host::start(phone_endpoint, permissions.clone(), Some(target));
    Rig {
        phone,
        phone_addr,
        controller,
        controller_principal,
        permissions,
        reached,
    }
}

impl Rig {
    async fn forward(&self) -> tunnel::Forward {
        tunnel::listen(
            self.controller.clone(),
            self.phone_addr.clone(),
            "127.0.0.1:0".parse().unwrap(),
        )
        .await
        .unwrap()
    }

    async fn finish(self) {
        self.phone.close().await;
        self.controller.close().await;
    }
}

async fn exchange(address: SocketAddr, message: &[u8]) -> std::io::Result<Vec<u8>> {
    tokio::time::timeout(Duration::from_secs(10), async {
        let mut socket = TcpStream::connect(address).await?;
        socket.write_all(message).await?;
        let mut answer = vec![0_u8; message.len()];
        socket.read_exact(&mut answer).await?;
        Ok(answer)
    })
    .await
    .unwrap_or_else(|_| Err(std::io::Error::other("timed out")))
}

/// Whether `socket` is closed from the other side within `within`.
async fn closes(socket: &mut TcpStream, within: Duration) -> bool {
    let mut byte = [0u8; 1];
    matches!(
        tokio::time::timeout(within, socket.read(&mut byte)).await,
        Ok(Ok(0) | Err(_))
    )
}

#[tokio::test]
async fn a_granted_peer_reaches_adb_and_several_sessions_work_at_once() {
    let rig = rig(Some(Lifetime::Always)).await;
    let forward = rig.forward().await;
    assert_eq!(
        exchange(forward.local(), b"CNXN host::").await.unwrap(),
        b"::tsoh NXNC"
    );
    let (first, second) = tokio::join!(
        exchange(forward.local(), b"abc"),
        exchange(forward.local(), b"xyz123")
    );
    assert_eq!(first.unwrap(), b"cba");
    assert_eq!(second.unwrap(), b"321zyx");
    assert!(rig.reached.load(Ordering::SeqCst) >= 3);
    forward.stop().await;
    rig.finish().await;
}

#[tokio::test]
async fn an_ungranted_peer_never_reaches_adb() {
    let rig = rig(None).await;
    let forward = rig.forward().await;
    assert!(exchange(forward.local(), b"hello").await.is_err());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        rig.reached.load(Ordering::SeqCst),
        0,
        "adb was reached without a grant"
    );
    let denied = rig.permissions.audit();
    assert!(
        denied
            .iter()
            .any(|e| matches!(e.outcome, Outcome::Denied(_)))
    );
    forward.stop().await;
    rig.finish().await;
}

#[tokio::test]
async fn revoking_ends_a_live_session_and_refuses_the_next_one() {
    let rig = rig(Some(Lifetime::Always)).await;
    let forward = rig.forward().await;
    let mut live = TcpStream::connect(forward.local()).await.unwrap();
    live.write_all(b"ping").await.unwrap();
    let mut answer = [0u8; 4];
    live.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"gnip");

    rig.permissions
        .revoke(&rig.controller_principal, CAP)
        .unwrap();

    assert!(
        closes(&mut live, Duration::from_secs(5)).await,
        "a revoked session stayed open"
    );
    assert!(
        exchange(forward.local(), b"again").await.is_err(),
        "a revoked peer got in again"
    );
    let cut = rig
        .permissions
        .audit()
        .iter()
        .any(|e| e.outcome == Outcome::Cut);
    assert!(cut, "the cut was not recorded");
    forward.stop().await;
    rig.finish().await;
}

/// Revokes the caller's grant at the moment the host asks where adbd is, which is after the stream
/// was accepted and before anything is dialled. It makes the race deterministic: a host that does
/// not look again before dialling reaches adbd for a caller that no longer has the right to.
struct RevokesWhenAsked {
    permissions: Permissions,
    principal: Principal,
    inner: LoopbackTarget,
}

impl AdbTarget for RevokesWhenAsked {
    fn address(&self) -> Option<SocketAddr> {
        self.permissions.revoke(&self.principal, CAP).unwrap();
        self.inner.address()
    }
}

#[tokio::test]
async fn a_revoke_after_the_stream_was_accepted_never_reaches_adbd() {
    let (adb, reached) = fake_adb().await;
    let permissions = Permissions::in_memory();
    let phone_endpoint = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let controller = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let principal = Principal::peer(peer_key(controller.id()));
    permissions
        .grant(principal.clone(), CAP, Lifetime::Always)
        .unwrap();
    let addr = phone_endpoint.addr();
    let target = RevokesWhenAsked {
        permissions: permissions.clone(),
        principal,
        inner: LoopbackTarget::new(adb).unwrap(),
    };
    let phone = Host::start(phone_endpoint, permissions, Some(Arc::new(target)));
    let forward = tunnel::listen(controller.clone(), addr, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();

    assert!(exchange(forward.local(), b"never").await.is_err());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        reached.load(Ordering::SeqCst),
        0,
        "adbd was dialled after the grant was revoked"
    );

    forward.stop().await;
    phone.close().await;
    controller.close().await;
}

#[tokio::test]
async fn a_timed_grant_ends_a_live_session_when_its_time_is_over() {
    // The connection is made under a grant with no end, and the short one replaces it once the path is open. Granted
    // for two seconds from the start (which is between one and two, the clock counting whole seconds), it ran out
    // before a busy machine had finished the handshake, and the first answer below was an early end of the stream:
    // the test failed on its own preparation, not on what it tests.
    let rig = rig(Some(Lifetime::Always)).await;
    let forward = rig.forward().await;
    assert_eq!(exchange(forward.local(), b"ab").await.unwrap(), b"ba");
    rig.permissions
        .grant(
            rig.controller_principal.clone(),
            CAP,
            Lifetime::from_now(now(), 2),
        )
        .unwrap();
    let mut live = TcpStream::connect(forward.local()).await.unwrap();
    live.write_all(b"ab").await.unwrap();
    let mut answer = [0u8; 2];
    live.read_exact(&mut answer).await.unwrap();
    assert!(
        closes(&mut live, Duration::from_secs(8)).await,
        "the session outlived its grant"
    );
    forward.stop().await;
    rig.finish().await;
}

#[tokio::test]
async fn a_host_without_an_adb_port_says_so_instead_of_hanging() {
    let permissions = Permissions::in_memory();
    let phone_endpoint = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let controller = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    permissions
        .grant(
            Principal::peer(peer_key(controller.id())),
            CAP,
            Lifetime::Always,
        )
        .unwrap();
    let addr = phone_endpoint.addr();
    let phone = Host::start(phone_endpoint, permissions, None);
    let forward = tunnel::listen(controller.clone(), addr, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    assert!(exchange(forward.local(), b"x").await.is_err());
    forward.stop().await;
    phone.close().await;
    controller.close().await;
}

#[tokio::test]
async fn the_local_port_refuses_to_listen_beyond_loopback() {
    let endpoint = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let other = SecretKey::generate().public();
    let result = tunnel::listen(endpoint.clone(), other, "0.0.0.0:0".parse().unwrap()).await;
    assert!(matches!(result, Err(tunnel::TunnelError::NotLoopback)));
    endpoint.close().await;
}

#[test]
fn the_adb_target_must_be_loopback() {
    assert!(LoopbackTarget::new("10.0.0.5:5555".parse().unwrap()).is_err());
    assert!(LoopbackTarget::new("0.0.0.0:5555".parse().unwrap()).is_err());
    assert!(LoopbackTarget::new("127.0.0.1:5555".parse().unwrap()).is_ok());
    assert!(LoopbackTarget::new("[::1]:5555".parse().unwrap()).is_ok());
}

#[tokio::test]
async fn stopping_a_forward_frees_its_port() {
    let rig = rig(Some(Lifetime::Always)).await;
    let forward = rig.forward().await;
    let local = forward.local();
    assert_eq!(exchange(local, b"hi").await.unwrap(), b"ih");
    forward.stop().await;
    // The port is free again at once, and nothing answers on it any more.
    let again = TcpListener::bind(local).await;
    assert!(again.is_ok(), "the port was still held after stop");
    drop(again);
    rig.finish().await;
}

#[tokio::test]
async fn control_tells_a_granted_peer_what_it_may_do_and_a_stranger_nothing() {
    let rig = rig(Some(Lifetime::Always)).await;
    rig.permissions
        .set_own_card(Some(Card::new("Phone", None).unwrap()));
    let welcome = control::hello(&rig.controller, rig.phone_addr.clone(), None)
        .await
        .unwrap();
    assert_eq!(welcome.known(), vec![CAP]);
    assert_eq!(welcome.card.map(|card| card.name).as_deref(), Some("Phone"));

    // A stranger is refused and learns nothing, not even the host's name.
    let stranger = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let stranger_principal = Principal::peer(peer_key(stranger.id()));
    let pixels = vec![9u8; athena_api::card::PICTURE_BYTES];
    let card = Card::new("Stranger's laptop", Some(&pixels)).unwrap();
    let refused = control::hello(&stranger, rig.phone_addr.clone(), Some(card.clone())).await;
    assert!(
        matches!(refused, Err(ControlError::Refused)),
        "got {refused:?}"
    );
    assert_eq!(rig.permissions.card(&stranger_principal), Some(card));
    // Nothing is left to allow: a stranger has to pair.
    assert!(rig.permissions.requests().is_empty());
    stranger.close().await;
    rig.finish().await;
}

/// A way to `host` that carries what callers send and drops every answer, so that a handshake begun through it never
/// ends: a caller that went away after its first packet. The address to dial, and how many callers have used it.
async fn way_with_no_answers(host: SocketAddr) -> (SocketAddr, Arc<AtomicUsize>) {
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    let callers = Arc::new(AtomicUsize::new(0));
    let counted = callers.clone();
    tokio::spawn(async move {
        let mut seen = std::collections::HashSet::new();
        let mut packet = vec![0_u8; 2048];
        while let Ok((length, from)) = socket.recv_from(&mut packet).await {
            if from == host {
                continue;
            }
            if seen.insert(from) {
                counted.store(seen.len(), Ordering::SeqCst);
            }
            let _ = socket.send_to(&packet[..length], host).await;
        }
    });
    (address, callers)
}

/// A device that was stopped for a while (a phone frozen by its battery manager) finds, when it runs again, the first
/// packets of every caller that gave up meanwhile. None of them ends its handshake. They must not take the room of the
/// callers that are there now: on the phone this was seen on, everything was refused for the better part of a minute
/// after it woke.
#[tokio::test]
async fn callers_that_went_away_mid_handshake_leave_room_for_one_that_is_there() {
    let rig = rig(Some(Lifetime::Always)).await;
    let port = athena_net::listening_port(rig.phone.endpoint()).unwrap();
    let host = SocketAddr::from(([127, 0, 0, 1], port));
    let (way, callers) = way_with_no_answers(host).await;
    let gone = athena_net::EndpointAddr::from(rig.phone.endpoint().id()).with_ip_addr(way);

    // More of them than the host holds handshakes for, so that the oldest give way as well.
    let many = athena_net::host::MAX_HANDSHAKES + 4;
    let mut left = Vec::new();
    for _ in 0..many {
        let caller = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
        let (dialling, to) = (caller.clone(), gone.clone());
        let dial = tokio::spawn(async move {
            let _ = dialling.connect(to, athena_api::ALPN_CONTROL).await;
        });
        left.push((caller, dial));
    }
    tokio::time::timeout(Duration::from_secs(20), async {
        while callers.load(Ordering::SeqCst) < many {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the callers never started");
    // What they sent has reached the host by now.
    tokio::time::sleep(Duration::from_millis(300)).await;

    let welcome = control::hello(&rig.controller, rig.phone_addr.clone(), None).await;
    assert!(
        welcome.is_ok(),
        "a caller that is there was turned away: {welcome:?}"
    );

    for (caller, dial) in left {
        dial.abort();
        caller.close().await;
    }
    rig.finish().await;
}

/// A host that serves as many callers as it allows says so to the next one, which reads it as that: not as a refusal,
/// and not as a fault of the protocol.
#[tokio::test]
async fn a_host_with_no_room_says_so_and_the_caller_reads_it() {
    let rig = rig(Some(Lifetime::Always)).await;
    let mut served = Vec::new();
    for _ in 0..athena_net::host::MAX_CONNECTIONS {
        let connection = rig
            .controller
            .connect(rig.phone_addr.clone(), athena_api::ALPN_ADB)
            .await
            .unwrap();
        // An answer or a reset (more streams than the host carries at once): either says the host serves this
        // connection now, which is when it counts.
        let (mut tx, mut rx) = connection.open_bi().await.unwrap();
        tx.write_all(b"ab").await.unwrap();
        let mut answer = [0u8; 2];
        let _ = rx.read_exact(&mut answer).await;
        served.push(connection);
    }

    let turned_away = control::hello(&rig.controller, rig.phone_addr.clone(), None).await;
    assert!(
        matches!(&turned_away, Err(ControlError::Unreachable(why)) if why.contains("as many")),
        "got {turned_away:?}"
    );

    // Room again once one of them leaves.
    served.pop().unwrap().close(0u32.into(), b"done");
    let mut welcome = control::hello(&rig.controller, rig.phone_addr.clone(), None).await;
    for _ in 0..50 {
        if welcome.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        welcome = control::hello(&rig.controller, rig.phone_addr.clone(), None).await;
    }
    assert!(welcome.is_ok(), "no room after a caller left: {welcome:?}");

    for connection in served {
        connection.close(0u32.into(), b"done");
    }
    rig.finish().await;
}

/// Real `adb` bytes through the tunnel, against a real `adb` server on a private port. This is
/// the adb *server* protocol, not `adbd`'s, and it is not run by default because it starts a
/// process. Run it with `ATHENA_REAL_ADB=1 cargo test -p athena-net -- --ignored real_adb`.
#[tokio::test]
#[ignore = "starts a private adb server; set ATHENA_REAL_ADB=1"]
async fn real_adb_client_speaks_through_the_tunnel() {
    if std::env::var_os("ATHENA_REAL_ADB").is_none() {
        eprintln!("ATHENA_REAL_ADB is not set; nothing was run");
        return;
    }
    let port = {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        probe.local_addr().unwrap().port()
    };
    let adb = |args: Vec<String>| {
        tokio::task::spawn_blocking(move || {
            std::process::Command::new("adb")
                .args(args)
                .output()
                .expect("adb is not on PATH")
        })
    };
    let started = adb(vec!["-P".into(), port.to_string(), "start-server".into()])
        .await
        .unwrap();
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );

    let permissions = Permissions::in_memory();
    let phone_endpoint = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let controller = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    permissions
        .grant(
            Principal::peer(peer_key(controller.id())),
            CAP,
            Lifetime::Always,
        )
        .unwrap();
    let addr = phone_endpoint.addr();
    let target = LoopbackTarget::new(SocketAddr::from(([127, 0, 0, 1], port))).unwrap();
    let phone = Host::start(phone_endpoint, permissions, Some(Arc::new(target)));
    let forward = tunnel::listen(controller.clone(), addr, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();

    let devices = adb(vec![
        "-H".into(),
        "127.0.0.1".into(),
        "-P".into(),
        forward.local().port().to_string(),
        "devices".into(),
    ])
    .await
    .unwrap();
    let text = String::from_utf8_lossy(&devices.stdout).into_owned();

    forward.stop().await;
    phone.close().await;
    controller.close().await;
    let _ = adb(vec!["-P".into(), port.to_string(), "kill-server".into()]).await;
    assert!(
        text.contains("List of devices attached"),
        "adb said: {text} {}",
        String::from_utf8_lossy(&devices.stderr)
    );
}

/// A stand-in for an `adbd` on a plain port that needs no key, speaking just enough of the protocol for one `shell` service:
/// it greets, takes the `OPEN`, prints `printed` as shell protocol 2 with exit code `code`, and closes. What service it was
/// asked for is sent back.
async fn plain_adbd(
    printed: &'static [u8],
    code: u8,
) -> (SocketAddr, tokio::sync::oneshot::Receiver<Vec<u8>>) {
    async fn message(socket: &mut TcpStream) -> (u32, u32, Vec<u8>) {
        let mut header = [0u8; 24];
        socket.read_exact(&mut header).await.unwrap();
        let word = |i: usize| u32::from_le_bytes(header[i * 4..i * 4 + 4].try_into().unwrap());
        let mut data = vec![0u8; word(3) as usize];
        socket.read_exact(&mut data).await.unwrap();
        (word(0), word(1), data)
    }
    async fn send(socket: &mut TcpStream, command: &[u8; 4], arg0: u32, arg1: u32, data: &[u8]) {
        let command = u32::from_le_bytes(*command);
        let mut bytes = Vec::new();
        let length = u32::try_from(data.len()).unwrap();
        for word in [command, arg0, arg1, length, 0, command ^ 0xffff_ffff] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        bytes.extend_from_slice(data);
        socket.write_all(&bytes).await.unwrap();
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (told, asked) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let (command, _, _) = message(&mut socket).await;
        assert_eq!(&command.to_le_bytes(), b"CNXN");
        send(
            &mut socket,
            b"CNXN",
            0x0100_0001,
            256 * 1024,
            b"device::features=shell_v2\0",
        )
        .await;
        let (command, local, service) = message(&mut socket).await;
        assert_eq!(&command.to_le_bytes(), b"OPEN");
        send(&mut socket, b"OKAY", 5, local, &[]).await;
        let mut packets = vec![1u8];
        packets.extend_from_slice(&u32::try_from(printed.len()).unwrap().to_le_bytes());
        packets.extend_from_slice(printed);
        packets.extend_from_slice(&[3, 1, 0, 0, 0, code]);
        send(&mut socket, b"WRTE", 5, local, &packets).await;
        let (command, _, _) = message(&mut socket).await;
        assert_eq!(&command.to_le_bytes(), b"OKAY");
        send(&mut socket, b"CLSE", 5, local, &[]).await;
        let _ = told.send(service);
    });
    (address, asked)
}

/// A phone controlling another: its command goes through a direct stream (no port on the controller), and the phone it
/// reaches speaks ADB for it with its own trusted key, so the controller needs no ADB key of its own.
#[tokio::test]
async fn a_phone_runs_a_command_on_another_that_speaks_adb_for_it() {
    let (adbd, asked) = plain_adbd(b"uid=2000(shell)\n", 0).await;
    let permissions = Permissions::in_memory();
    let phone_endpoint = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let controller = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    permissions
        .grant(
            Principal::peer(peer_key(controller.id())),
            CAP,
            Lifetime::Always,
        )
        .unwrap();
    let target = Arc::new(tunnel::LiveAdbPort::default());
    // The port it was told is gone (the switch was turned off and on), so it looks for the one that listens now.
    static PORT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
    PORT.store(adbd.port(), std::sync::atomic::Ordering::SeqCst);
    // Port 1: closed, and below what the system hands to another test.
    target.set(Some(1));
    target.set_finder(|| Some(PORT.load(std::sync::atomic::Ordering::SeqCst)));
    let keys = tempfile::tempdir().unwrap();
    target.set_key(Some(Arc::new(
        athena_adb::AdbKey::load_or_create(keys.path(), "Athena").unwrap(),
    )));
    let phone_addr = phone_endpoint.addr();
    let phone = Host::start(
        phone_endpoint,
        permissions,
        Some(target as Arc<dyn AdbTarget>),
    );

    let direct = tunnel::Direct::new(controller.clone(), phone_addr);
    let stream = direct.open().await.unwrap();
    let mut printed = Vec::new();
    let code = tokio::time::timeout(
        Duration::from_secs(10),
        athena_adb::exec::exec(
            stream,
            "id",
            |bytes| printed.extend_from_slice(bytes),
            std::future::pending(),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(printed, b"uid=2000(shell)\n");
    assert_eq!(code, Some(0));
    assert_eq!(asked.await.unwrap(), b"shell,v2,raw:id\0");

    direct.close().await;
    phone.close().await;
    controller.close().await;
}
