//! A named service between two real endpoints in one process: what the program is told, what is carried, and that only a device
//! that is allowed that service reaches it.
#![cfg(unix)]
use athena_api::{Capability, ServiceName, service::Caller};
use athena_core::{Lifetime, Principal, Service, services::Address};
use athena_net::{
    Host, Permissions, Reach, SecretKey, bind, control, peer_key,
    service::{self, ServiceError},
    tunnel::Direct,
};
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, UnixListener},
    time::timeout,
};

const SOON: Duration = Duration::from_secs(20);

struct Rig {
    _host: Host,
    device: Direct,
    principal: Principal,
    permissions: Permissions,
    caller: athena_net::Endpoint,
    address: athena_net::EndpointAddr,
    home: tempfile::TempDir,
}

fn name(text: &str) -> ServiceName {
    text.parse().unwrap()
}

async fn rig() -> Rig {
    let permissions = Permissions::in_memory();
    let computer = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let phone = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let principal = Principal::peer(peer_key(phone.id()));
    permissions
        .pair(principal.clone(), Capability::Shell)
        .unwrap();
    let address = computer.addr();
    Rig {
        _host: Host::start_shell(computer, permissions.clone()),
        device: Direct::services(phone.clone(), address.clone()),
        principal,
        permissions,
        caller: phone,
        address,
        home: tempfile::tempdir().unwrap(),
    }
}

impl Rig {
    /// Registers `called` on a socket of its own, and allows it for `lifetime`.
    fn socket(&self, called: &str, told: bool, lifetime: Option<Lifetime>) -> UnixListener {
        let path = self.home.path().join(called);
        let listener = UnixListener::bind(&path).unwrap();
        let service = Service {
            name: name(called),
            address: Address::Socket { path },
            told,
        };
        self.permissions.register_service(service).unwrap();
        if let Some(lifetime) = lifetime {
            self.allow(called, lifetime);
        }
        listener
    }
    fn allow(&self, called: &str, lifetime: Lifetime) {
        self.permissions
            .allow_service(self.principal.clone(), name(called), lifetime)
            .unwrap();
    }
    async fn refused(&self, called: &str) -> ServiceError {
        timeout(SOON, service::open(&self.device, name(called)))
            .await
            .unwrap()
            .unwrap_err()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_program_is_told_the_proved_key_and_then_has_the_stream_to_itself() {
    let rig = rig().await;
    let listener = rig.socket("notes", true, Some(Lifetime::Always));
    let key = peer_key(rig.caller.id()).to_string();
    let program = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        let caller: Caller = serde_json::from_str(&line).unwrap();
        // Everything the device sends, sent back once it said that it is done.
        let mut all = Vec::new();
        stream.read_to_end(&mut all).await.unwrap();
        stream.write_all(&all).await.unwrap();
        caller
    });
    // Larger than any frame of Athena's own.
    let sent: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let (mut tx, mut rx) = service::open(&rig.device, name("notes")).await.unwrap();
    tx.write_all(&sent).await.unwrap();
    tx.finish().unwrap();
    let back = timeout(SOON, rx.read_to_end(sent.len() + 1))
        .await
        .unwrap()
        .unwrap();
    assert!(back == sent);
    assert_eq!(program.await.unwrap().key, key);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plain_service_on_a_port_gets_the_bytes_alone() {
    let rig = rig().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    rig.permissions
        .register_service(Service {
            name: name("db"),
            address: Address::Port { port },
            told: false,
        })
        .unwrap();
    rig.allow("db", Lifetime::Always);
    let (mut tx, _rx) = service::open(&rig.device, name("db")).await.unwrap();
    tx.write_all(b"hello").await.unwrap();
    let (mut program, _) = listener.accept().await.unwrap();
    let mut first = [0u8; 5];
    timeout(SOON, program.read_exact(&mut first))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&first, b"hello");
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_reaches_no_service_and_what_is_not_allowed_is_not_told_from_what_is_not_there() {
    let rig = rig().await;
    let _secret = rig.socket("secret", true, None);
    assert!(matches!(rig.refused("secret").await, ServiceError::Refused));
    let _open = rig.socket("open", true, Some(Lifetime::Always));
    assert!(matches!(rig.refused("secret").await, ServiceError::Refused));
    assert!(matches!(
        rig.refused("nothing").await,
        ServiceError::Refused
    ));
    let welcome = control::hello(&rig.caller, rig.address.clone(), None)
        .await
        .unwrap();
    assert_eq!(welcome.offered, ["shell", "service:open"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_that_does_not_run_is_told_apart_and_is_reached_once_it_does() {
    let rig = rig().await;
    drop(rig.socket("late", true, Some(Lifetime::Always)));
    assert!(matches!(
        rig.refused("late").await,
        ServiceError::NotRunning
    ));
    let path = rig.home.path().join("late");
    std::fs::remove_file(&path).unwrap();
    let _listener = UnixListener::bind(&path).unwrap();
    assert!(service::open(&rig.device, name("late")).await.is_ok());
}

/// What is read once the right is gone, on a stream that was open.
async fn cut(rx: &mut athena_net::service::RecvStream) -> bool {
    timeout(SOON, rx.read_to_end(1024)).await.unwrap().is_err()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_right_taken_back_ends_its_streams_on_both_sides_and_no_others() {
    let rig = rig().await;
    let (one, two) = (
        rig.socket("one", false, Some(Lifetime::Always)),
        rig.socket("two", false, Some(Lifetime::Always)),
    );
    let (_tx1, mut rx1) = service::open(&rig.device, name("one")).await.unwrap();
    let (mut tx2, _rx2) = service::open(&rig.device, name("two")).await.unwrap();
    let (mut program1, _) = one.accept().await.unwrap();
    let (mut program2, _) = two.accept().await.unwrap();
    rig.permissions
        .deny_service(&rig.principal, &name("one"))
        .unwrap();
    assert!(cut(&mut rx1).await);
    let mut rest = Vec::new();
    timeout(SOON, program1.read_to_end(&mut rest))
        .await
        .unwrap()
        .unwrap();
    tx2.write_all(b"x").await.unwrap();
    assert_eq!(
        timeout(SOON, program2.read_u8()).await.unwrap().unwrap(),
        b'x'
    );
    // Without its pairing a device has no service either.
    rig.permissions.revoke_principal(&rig.principal).unwrap();
    rest.clear();
    timeout(SOON, program2.read_to_end(&mut rest))
        .await
        .unwrap()
        .unwrap();
    assert!(!matches!(
        rig.refused("two").await,
        ServiceError::NotRunning
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_right_with_an_end_ends_an_open_stream_then() {
    let rig = rig().await;
    let soon = Lifetime::from_now(athena_net::permissions::now(), 2);
    let _listener = rig.socket("brief", false, Some(soon));
    let (_tx, mut rx) = service::open(&rig.device, name("brief")).await.unwrap();
    assert!(cut(&mut rx).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_hears_when_the_device_leaves_and_there_is_room_for_so_many_streams() {
    let rig = rig().await;
    let listener = rig.socket("many", false, Some(Lifetime::Always));
    let mut held = Vec::new();
    for _ in 0..service::MAX_STREAMS {
        held.push(service::open(&rig.device, name("many")).await.unwrap());
    }
    assert!(matches!(rig.refused("many").await, ServiceError::Busy));
    let (mut program, _) = listener.accept().await.unwrap();
    rig.device.close().await;
    let mut rest = Vec::new();
    timeout(SOON, program.read_to_end(&mut rest))
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_nobody_reads_holds_up_itself_alone_in_both_directions() {
    let rig = rig().await;
    let (slow, quick) = (
        rig.socket("slow", false, Some(Lifetime::Always)),
        rig.socket("quick", false, Some(Lifetime::Always)),
    );
    let (mut slow_tx, _slow_rx) = service::open(&rig.device, name("slow")).await.unwrap();
    let (mut tx, mut rx) = service::open(&rig.device, name("quick")).await.unwrap();
    let (stalled, _) = slow.accept().await.unwrap();
    let (mut program, _) = quick.accept().await.unwrap();
    let (_kept, mut stalled_tx) = stalled.into_split();
    // Each side sends for as long as it is taken; neither reads.
    let piece = vec![7u8; 1 << 20];
    let there = async { while slow_tx.write_all(&piece).await.is_ok() {} };
    let here = async { while stalled_tx.write_all(&piece).await.is_ok() {} };
    let full = async { tokio::join!(there, here) };
    assert!(
        timeout(Duration::from_secs(3), full).await.is_err(),
        "both must be held up"
    );
    // The other stream carries more than any buffer holds, there and back.
    let much = vec![9u8; 24 << 20];
    let echo = async {
        let (mut from, mut to) = program.split();
        tokio::io::copy(&mut from, &mut to).await.unwrap();
        to.shutdown().await.unwrap();
    };
    let send = async {
        tx.write_all(&much).await.unwrap();
        tx.finish().unwrap();
    };
    let all = async { tokio::join!(echo, send, rx.read_to_end(much.len() + 1)) };
    let (_, _, back) = timeout(SOON, all).await.expect("the other stream waited");
    assert!(back.unwrap() == much);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_is_handed_the_stream_once_it_says_that_it_has_it() {
    let rig = rig().await;
    let app = Principal::app(0, "a.b", athena_core::Cert::from_bytes([1; 32]));
    (rig.permissions)
        .allow_app_service(app.clone(), rig.principal.clone(), name("files"))
        .unwrap();
    // Nobody hands streams to apps, then the app does not run.
    assert!(matches!(
        rig.refused("files").await,
        ServiceError::NotRunning
    ));
    rig.permissions.hand_apps_with(|_, _, _| false);
    assert!(matches!(
        rig.refused("files").await,
        ServiceError::NotRunning
    ));

    let (given, mut streams) = tokio::sync::mpsc::unbounded_channel();
    rig.permissions.hand_apps_with(move |who, called, stream| {
        assert!(who == &app && called == &name("files"));
        given.send(stream).is_ok()
    });
    let program = tokio::spawn(async move {
        let stream = streams.recv().await.unwrap();
        stream.set_nonblocking(true).unwrap();
        let mut stream = BufReader::new(tokio::net::UnixStream::from_std(stream).unwrap());
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        stream.write_all(&[0]).await.unwrap();
        stream.write_all(b"yours").await.unwrap();
        // Kept open: only the right that ends will end it.
        let mut rest = Vec::new();
        let _ = stream.read_to_end(&mut rest).await;
        serde_json::from_str::<Caller>(&line).unwrap()
    });
    let (_tx, mut rx) = service::open(&rig.device, name("files")).await.unwrap();
    let mut first = [0u8; 5];
    timeout(SOON, rx.read_exact(&mut first))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&first, b"yours");
    rig.permissions
        .deny_service(&rig.principal, &name("files"))
        .unwrap();
    assert!(cut(&mut rx).await);
    let key = peer_key(rig.caller.id()).to_string();
    assert_eq!(timeout(SOON, program).await.unwrap().unwrap().key, key);
}
