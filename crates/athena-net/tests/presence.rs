//! Whether a paired device is there and awake, between two real endpoints in one process: what a follower hears, that only a
//! paired device hears anything, and that the devices that follow leave room for the work.
use athena_api::Capability;
use athena_core::Principal;
use athena_net::{
    Host, Permissions, Reach, SecretKey, bind, control,
    host::MAX_CONNECTIONS,
    peer_key,
    presence::{self, PresenceError},
};
use std::time::Duration;
use tokio::sync::mpsc;

struct Rig {
    host: Host,
    caller: athena_net::Endpoint,
    address: athena_net::EndpointAddr,
    principal: Principal,
    permissions: Permissions,
}

async fn rig(paired: bool) -> Rig {
    let permissions = Permissions::in_memory();
    let phone = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let caller = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let principal = Principal::peer(peer_key(caller.id()));
    if paired {
        permissions
            .pair(principal.clone(), Capability::AdbTunnel)
            .unwrap();
    }
    let address = phone.addr();
    Rig {
        host: Host::start(phone, permissions.clone(), None),
        caller,
        address,
        principal,
        permissions,
    }
}

/// Follow the rig's host in the background: each word heard, then how it ended.
fn follow(
    rig: &Rig,
) -> (
    mpsc::UnboundedReceiver<bool>,
    tokio::task::JoinHandle<PresenceError>,
) {
    let (words, heard) = mpsc::unbounded_channel();
    let (caller, address) = (rig.caller.clone(), rig.address.clone());
    let task = tokio::spawn(async move {
        presence::follow(&caller, address, move |asleep| {
            let _ = words.send(asleep);
        })
        .await
    });
    (heard, task)
}

async fn next(heard: &mut mpsc::UnboundedReceiver<bool>) -> Option<bool> {
    tokio::time::timeout(Duration::from_secs(10), heard.recv())
        .await
        .ok()
        .flatten()
}

/// A host stopped as it is greeted, and there again a moment later, as when it is updated.
#[tokio::test]
async fn a_greeting_cut_short_by_a_restart_is_said_again() {
    let host = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let caller = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let permissions = Permissions::in_memory();
    permissions
        .pair(Principal::peer(peer_key(caller.id())), Capability::Shell)
        .unwrap();
    let cut = |endpoint: athena_net::Endpoint| async move {
        let connection = endpoint.accept().await.unwrap().await.unwrap();
        connection.close(0u32.into(), b"");
        endpoint
    };
    let address = host.addr();
    let starting = tokio::spawn(async move {
        let host = cut(host).await;
        Host::start(host, permissions, None)
    });
    let welcome = control::hello(&caller, address, None).await.unwrap();
    assert_eq!(welcome.known(), [Capability::Shell]);
    drop(starting.await.unwrap());
    // Cut both times, it is said to be lost: not that this version does not understand it.
    let host = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let address = host.addr();
    let gone = tokio::spawn(async move { cut(cut(host).await).await });
    let error = control::hello(&caller, address, None).await.unwrap_err();
    assert!(matches!(error, control::ControlError::Lost), "{error}");
    gone.await.unwrap();
}

#[tokio::test]
async fn a_paired_device_hears_awake_then_asleep_and_leaves_the_sleeper_alone() {
    let rig = rig(true).await;
    let (mut heard, task) = follow(&rig);
    assert_eq!(next(&mut heard).await, Some(false));
    rig.host.set_asleep(true);
    assert_eq!(next(&mut heard).await, Some(true));
    // It hangs up by itself, and says why: asleep is not gone.
    let ended = tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ended, PresenceError::Asleep);

    // Asked while it sleeps, it says so again at once; asked after it woke, it is awake.
    let (mut heard, task) = follow(&rig);
    assert_eq!(next(&mut heard).await, Some(true));
    assert_eq!(task.await.unwrap(), PresenceError::Asleep);
    rig.host.set_asleep(false);
    let (mut heard, _task) = follow(&rig);
    assert_eq!(next(&mut heard).await, Some(false));
}

/// A caller that stays on a sleeping device (an older one) hears no beat, which would wake the device each time, and is
/// told when it wakes.
#[tokio::test]
async fn a_sleeping_device_says_so_once_and_wakes_whoever_stayed() {
    let rig = rig(true).await;
    rig.host.set_asleep(true);
    let connection = rig
        .caller
        .connect(rig.address.clone(), athena_api::ALPN_PRESENCE)
        .await
        .unwrap();
    let mut words = connection.accept_uni().await.unwrap();
    let mut word = [0u8; 1];
    words.read_exact(&mut word).await.unwrap();
    assert_eq!(word[0], athena_api::presence::ASLEEP);
    let beat = athena_api::presence::BEAT + Duration::from_secs(2);
    assert!(
        tokio::time::timeout(beat, words.read_exact(&mut word))
            .await
            .is_err(),
        "a sleeping device said something more"
    );
    rig.host.set_asleep(false);
    tokio::time::timeout(Duration::from_secs(10), words.read_exact(&mut word))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(word[0], athena_api::presence::AWAKE);
}

#[tokio::test]
async fn a_device_that_is_not_paired_hears_nothing() {
    let rig = rig(false).await;
    let (mut heard, task) = follow(&rig);
    let ended = tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ended, PresenceError::Refused);
    assert_eq!(heard.try_recv().ok(), None);
}

#[tokio::test]
async fn a_follower_whose_pairing_ends_is_let_go() {
    let rig = rig(true).await;
    let (mut heard, task) = follow(&rig);
    assert_eq!(next(&mut heard).await, Some(false));
    rig.permissions
        .revoke(&rig.principal, Capability::AdbTunnel)
        .unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ended, PresenceError::Refused);
}

#[tokio::test]
async fn a_host_that_stops_is_gone_for_its_followers() {
    let rig = rig(true).await;
    let (mut heard, task) = follow(&rig);
    assert_eq!(next(&mut heard).await, Some(false));
    rig.host.close().await;
    let ended = tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ended, PresenceError::Lost);
}

#[tokio::test]
async fn followers_leave_room_for_the_work() {
    let rig = rig(true).await;
    let mut followers = Vec::new();
    for _ in 0..MAX_CONNECTIONS + 2 {
        let (mut heard, task) = follow(&rig);
        assert_eq!(next(&mut heard).await, Some(false));
        followers.push((heard, task));
    }
    let welcome = tokio::time::timeout(
        Duration::from_secs(20),
        control::hello(&rig.caller, rig.address.clone(), None),
    )
    .await
    .unwrap();
    assert!(welcome.is_ok(), "{welcome:?}");
}
