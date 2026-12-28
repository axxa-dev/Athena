//! The host with no window, as the program that a person or systemd starts.
#![cfg(unix)]
use athena_api::Capability;
use athena_app::{
    network::{Choices, Mode},
    settings::Settings,
};
use athena_core::Principal;
use athena_net::{Permissions, Reach, SecretKey, bind, peer_key};
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, BufReader};

/// What a system sends to a service that it stops: whoever is connected hears at once that the computer left, and does not
/// wait for the silence that makes a connection lost.
#[tokio::test]
async fn a_host_that_the_system_stops_says_goodbye() {
    let home = tempfile::tempdir().unwrap();
    let here = Choices {
        mode: Mode::Lan,
        ..Choices::default()
    };
    here.save(&Settings::open(home.path()).unwrap()).unwrap();
    let caller = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    Permissions::open(home.path())
        .unwrap()
        .pair(Principal::peer(peer_key(caller.id())), Capability::Shell)
        .unwrap();
    let mut host = tokio::process::Command::new(env!("CARGO_BIN_EXE_athena"))
        .arg("--home")
        .arg(home.path())
        .args(["serve", "--shell"])
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut said = BufReader::new(host.stdout.take().unwrap()).lines();
    let code = loop {
        let line = said.next_line().await.unwrap().expect("a connect code");
        if let Some(code) = line.strip_prefix("connect") {
            break code.trim().to_owned();
        }
    };
    let (_, address) = athena_app::parse_connect_code(&code).unwrap();
    let connection = caller
        .connect(address, athena_api::ALPN_PRESENCE)
        .await
        .unwrap();
    connection.accept_uni().await.unwrap();

    let pid = rustix::process::Pid::from_raw(host.id().unwrap() as i32).unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
    let left = tokio::time::timeout(Duration::from_secs(5), connection.closed())
        .await
        .expect("a goodbye");
    assert!(left.to_string().contains("closed by peer"), "{left}");
    assert!(host.wait().await.unwrap().success());
}
