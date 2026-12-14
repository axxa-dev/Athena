//! Pairing against the real `adb` client, whose SPAKE2 is BoringSSL's: if `adb pair` succeeds with this crate's pairing server,
//! the exchange this crate's client runs with a phone's `adbd` is the same one. Needs `adb` on the PATH, so it is ignored by
//! default: `ATHENA_REAL_ADB=1 cargo test -p athena-adb --test real_adb -- --ignored`.
//!
//! The `adb` used here runs its own server on a port of its own, with a home folder of its own, so nothing of the adb the person
//! uses (its keys, its known hosts, its connected phones) is read or changed; that server is stopped at the end.
use athena_adb::{AdbKey, pair::serve_one};
use std::{net::TcpListener, process::Command};

const ADB_SERVER_PORT: &str = "15137";

fn adb(home: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new("adb")
        .args(args)
        .env("HOME", home)
        .env("ANDROID_ADB_SERVER_PORT", ADB_SERVER_PORT)
        .env("ADB_MDNS_AUTO_CONNECT", "0")
        // The server's own log goes into the same private folder, read back when the test fails.
        .env("TMPDIR", home)
        .env("ADB_TRACE", "all")
        .output()
        .expect("adb runs")
}

#[test]
#[ignore = "needs the adb client; set ATHENA_REAL_ADB=1 and pass --ignored"]
fn the_real_adb_client_pairs_with_this_crates_pairing_exchange() {
    if std::env::var("ATHENA_REAL_ADB").as_deref() != Ok("1") {
        return;
    }
    let keys = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let key = AdbKey::load_or_create(keys.path(), "Athena test").unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server =
        std::thread::spawn(move || serve_one(&listener, "246810", &key, "athena-test-guid"));
    let paired = adb(home.path(), &["pair", &address.to_string(), "246810"]);
    let given = server.join().unwrap();
    let said = String::from_utf8_lossy(&paired.stdout).into_owned()
        + &String::from_utf8_lossy(&paired.stderr);

    // A wrong code, in a second run, must fail on both sides.
    let key = AdbKey::load_or_create(keys.path(), "Athena test").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server =
        std::thread::spawn(move || serve_one(&listener, "246810", &key, "athena-test-guid"));
    let refused = adb(home.path(), &["pair", &address.to_string(), "135791"]);
    let refused_on_our_side = server.join().unwrap();
    let refused_said = String::from_utf8_lossy(&refused.stdout).into_owned()
        + &String::from_utf8_lossy(&refused.stderr);
    adb(home.path(), &["kill-server"]);

    let given = given.unwrap_or_else(|error| panic!("our side failed: {error}; adb said: {said}"));
    let server_log = std::fs::read_dir(home.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("adb."))
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .collect::<String>();
    let tail: String = server_log
        .lines()
        .filter(|line| {
            line.contains("pair")
                || line.contains("PAIR")
                || line.contains("tls")
                || line.contains("TLS")
        })
        .take(80)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        said.contains("Successfully paired"),
        "adb said: {said}\nserver log:\n{tail}"
    );
    assert!(said.contains("athena-test-guid"), "adb said: {said}");
    // What adb gave us is its public key in adbd's format: base64, a space, a name.
    let text = String::from_utf8_lossy(&given[1..]);
    assert!(
        text.trim_end_matches('\0').contains(' '),
        "peer info: {text:?}"
    );
    assert!(refused_on_our_side.is_err(), "a wrong code was accepted");
    assert!(
        !refused_said.contains("Successfully paired"),
        "adb said: {refused_said}"
    );
}
