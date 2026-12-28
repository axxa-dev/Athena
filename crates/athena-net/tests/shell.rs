//! Commands on a computer between two real endpoints in one process: what runs, what the caller is told, and that only a
//! paired device runs anything.
#![cfg(all(unix, feature = "shell"))]
use athena_api::Capability;
use athena_api::{Sentence, sentence};
use athena_core::{Lifetime, Principal};
use athena_net::{
    Host, Permissions, Reach, SecretKey, bind, peer_key,
    shell::{self, Keys},
    tunnel::Direct,
};
use std::time::Duration;

struct Rig {
    _computer: Host,
    caller: Direct,
    principal: Principal,
    permissions: Permissions,
}

async fn rig(paired: bool) -> Rig {
    let permissions = Permissions::in_memory();
    let computer = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let phone = bind(SecretKey::generate(), Reach::Lan).await.unwrap();
    let principal = Principal::peer(peer_key(phone.id()));
    if paired {
        permissions
            .pair(principal.clone(), Capability::Shell)
            .unwrap();
    }
    let address = computer.addr();
    Rig {
        _computer: Host::start_shell(computer, permissions.clone()),
        caller: Direct::shell(phone, address),
        principal,
        permissions,
    }
}

/// Run `command` on the rig's computer: what it printed and how it ended.
async fn run(rig: &Rig, command: &str) -> Result<(String, Option<i32>), Sentence> {
    let (tx, rx) = rig.caller.open_bi().await?;
    let mut printed = Vec::new();
    let code = tokio::time::timeout(
        Duration::from_secs(20),
        shell::run(
            tx,
            rx,
            command,
            |bytes| printed.extend_from_slice(bytes),
            std::future::pending(),
        ),
    )
    .await
    .map_err(|_| sentence!("no answer in time"))??;
    Ok((String::from_utf8_lossy(&printed).into_owned(), code))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_gets_its_words_as_they_are_and_no_shell_reads_them() {
    let rig = rig(true).await;
    let said = async |words: &[&str]| {
        let (tx, rx) = rig.caller.open_bi().await?;
        let words = words.iter().map(|&word| word.to_owned()).collect();
        let mut printed = Vec::new();
        let output = |bytes: &[u8]| printed.extend_from_slice(bytes);
        let code = shell::run_program(tx, rx, words, output, std::future::pending()).await?;
        Ok::<_, Sentence>((String::from_utf8_lossy(&printed).into_owned(), code))
    };
    let odd = ["printf", "%s|", "a b", "$HOME", "'; id; '", "", "`id`"];
    assert_eq!(
        said(&odd).await.unwrap(),
        ("a b|$HOME|'; id; '||`id`|".into(), Some(0))
    );
    assert_eq!(said(&["false"]).await.unwrap().1, Some(1));
    let missing = said(&["no-such-program-here"]).await.unwrap_err();
    assert!(
        missing.to_string().contains("could not run it"),
        "{missing}"
    );
}

/// Run `command` with `pieces` on its input; `whole` says whether the end of it is told or the sender just stops.
async fn feed(
    rig: &Rig,
    command: &str,
    pieces: Vec<Vec<u8>>,
    whole: bool,
) -> Result<(Vec<u8>, Option<i32>), Sentence> {
    let (tx, rx) = rig.caller.open_bi().await?;
    let (sender, input) = tokio::sync::mpsc::channel(pieces.len() + 1);
    for piece in pieces {
        sender.try_send(Ok(piece)).unwrap();
    }
    if whole {
        sender.try_send(Ok(Vec::new())).unwrap();
    }
    drop(sender);
    let mut printed = Vec::new();
    let code = tokio::time::timeout(
        Duration::from_secs(20),
        shell::run_with_input(
            tx,
            rx,
            command,
            Some(input),
            |bytes| printed.extend_from_slice(bytes),
            std::future::pending(),
        ),
    )
    .await
    .map_err(|_| sentence!("no answer in time"))??;
    Ok((printed, code))
}

#[tokio::test]
async fn input_reaches_the_command_whole_and_then_ends() {
    let rig = rig(true).await;
    // Binary, and several records' worth.
    let sent: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let (printed, code) = feed(&rig, "cat", vec![sent.clone()], true).await.unwrap();
    assert_eq!(code, Some(0));
    assert_eq!(printed, sent);
    // A command that stops reading early still ends as it says.
    let (printed, code) = feed(&rig, "head -c 3", vec![sent], true).await.unwrap();
    assert_eq!((printed.len(), code), (3, Some(0)));
    // With no input asked, the command reads nothing, as before.
    assert_eq!(
        run(&rig, "wc -c").await.unwrap().0.trim(),
        "0",
        "input appeared from nowhere"
    );
}

#[tokio::test]
async fn input_that_is_cut_off_ends_the_command_instead_of_passing_for_all_of_it() {
    let rig = rig(true).await;
    let folder = tempfile::tempdir().unwrap();
    let marker = folder.path().join("finished");
    let command = format!("cat > /dev/null; touch '{}'", marker.display());
    let result = feed(&rig, &command, vec![b"half".to_vec()], false).await;
    assert!(result.is_err(), "{result:?}");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(!marker.exists(), "the command took a part for the whole");
}

#[tokio::test]
async fn a_paired_device_runs_a_command_and_learns_how_it_ended() {
    let rig = rig(true).await;
    let (printed, code) = run(&rig, "echo out; echo err >&2; exit 3").await.unwrap();
    assert!(
        printed.contains("out\n") && printed.contains("err\n"),
        "{printed:?}"
    );
    assert_eq!(code, Some(3));
    // The connection is kept: the next command takes another stream.
    assert_eq!(
        run(&rig, "printf %s \"$((6*7))\"").await.unwrap(),
        ("42".to_owned(), Some(0))
    );
}

#[tokio::test]
async fn a_device_that_is_not_paired_runs_nothing() {
    let rig = rig(false).await;
    let folder = tempfile::tempdir().unwrap();
    let marker = folder.path().join("ran");
    let result = run(&rig, &format!("touch {}", marker.display())).await;
    assert!(result.is_err(), "{result:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!marker.exists(), "a command ran for a device nobody paired");
}

#[tokio::test]
async fn a_phone_grant_does_not_open_a_computer() {
    let rig = rig(false).await;
    rig.permissions
        .grant(
            rig.principal.clone(),
            Capability::AdbTunnel,
            Lifetime::Always,
        )
        .unwrap();
    let result = run(&rig, "true").await;
    assert!(result.is_err(), "{result:?}");
}

#[tokio::test]
async fn stopping_a_command_ends_it_and_what_it_started() {
    let rig = rig(true).await;
    let folder = tempfile::tempdir().unwrap();
    let marker = folder.path().join("late");
    let (tx, rx) = rig.caller.open_bi().await.unwrap();
    // A child of the command that would leave a mark after the stop, unless its whole group is ended.
    let command = format!("(sleep 2; touch {}) & sleep 30", marker.display());
    let code = shell::run(
        tx,
        rx,
        &command,
        |_| {},
        tokio::time::sleep(Duration::from_millis(700)),
    )
    .await
    .unwrap();
    assert_eq!(code, None);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(
        !marker.exists(),
        "what the command started kept running after the stop"
    );
}

#[tokio::test]
async fn unpairing_ends_the_running_command() {
    let rig = rig(true).await;
    let (tx, rx) = rig.caller.open_bi().await.unwrap();
    let permissions = rig.permissions.clone();
    let principal = rig.principal.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(700)).await;
        permissions.revoke_principal(&principal).unwrap();
    });
    let ended = tokio::time::timeout(
        Duration::from_secs(10),
        shell::run(tx, rx, "sleep 30", |_| {}, std::future::pending()),
    )
    .await
    .expect("the command outlived the pairing");
    assert!(
        ended.is_err(),
        "a cut command read as one that ended: {ended:?}"
    );
}

/// Run `command` on a terminal of the rig's computer, 30 rows by 100 columns, sending `keys` as they are given: what
/// the terminal showed and how it ended. `hang_up` ends the caller's side once the keys are sent.
async fn on_terminal(
    rig: &Rig,
    command: &str,
    keys: Vec<Keys>,
    hang_up: bool,
) -> Result<(String, Option<i32>), Sentence> {
    let (tx, rx) = rig.caller.open_bi().await?;
    let (typing, typed) = tokio::sync::mpsc::channel(8);
    let mut shown = Vec::new();
    let session = shell::terminal(tx, rx, command, "vt100", (30, 100), typed, |bytes| {
        shown.extend_from_slice(bytes)
    });
    let person = async {
        for keys in keys {
            typing.send(keys).await.unwrap();
        }
        if hang_up {
            // Long enough for the command to have started.
            tokio::time::sleep(Duration::from_millis(700)).await;
            drop(typing);
        } else {
            let _typing = typing;
            std::future::pending::<()>().await;
        }
        std::future::pending::<()>().await
    };
    let code = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::select! {
            code = session => code,
            () = person => unreachable!(),
        }
    })
    .await
    .map_err(|_| sentence!("no answer in time"))??;
    Ok((String::from_utf8_lossy(&shown).into_owned(), code))
}

#[tokio::test]
async fn managed_shell_keeps_state_and_receives_background_output_between_commands() {
    use athena_api::shell::managed::{Phase, Session};
    let rig = rig(true).await;
    let (tx, rx) = rig.caller.open_bi().await.unwrap();
    let (input, keys) = tokio::sync::mpsc::channel(8);
    let mut session = Session::default();
    let start = session.start();
    let mut shown = String::new();
    let mut step = 0;
    let run = shell::terminal(tx, rx, &start, "xterm-256color", (25, 80), keys, |bytes| {
        let status = session.receive(bytes, |part| shown.push_str(&String::from_utf8_lossy(part)));
        if step == 2 && shown.contains("reading") {
            input.try_send(Keys::Typed(b"17\r".to_vec())).unwrap();
            step = 3;
        }
        if session.phase() != Phase::Idle {
            return;
        }
        let command = match step {
            0 => {
                assert!(shown.is_empty());
                "v=47; cd /; echo err >&2; (sleep 0.3; echo ABCD) &"
            }
            1 if shown.contains("ABCD") => {
                assert!(shown.lines().eq(["err", "ABCD"]));
                input
                    .try_send(Keys::Resized {
                        rows: 23,
                        columns: 82,
                    })
                    .unwrap();
                "echo reading; read -r n; echo $((v+n)); pwd; stty size; false"
            }
            3 if status == Some(1) => {
                assert!(shown.lines().any(|line| line == "64"));
                assert!(shown.lines().any(|line| line == "/"));
                assert!(shown.contains("23 82"));
                "exec >/dev/null </dev/null"
            }
            4 if status == Some(0) => "echo redirected >&2",
            5 if status == Some(0) => {
                assert!(shown.contains("redirected"));
                "wc -c >&2"
            }
            6 if status == Some(0) => {
                assert!(shown.lines().any(|line| line.trim() == "6"));
                ":"
            }
            7 if status == Some(0) => "echo still-alive >&2",
            8 if status == Some(0) => {
                assert!(shown.contains("still-alive"));
                "exit 7"
            }
            _ => return,
        };
        session
            .execute_with_stdin(
                command,
                matches!(step, 5 | 6).then_some("AP8eJCgp"),
                |frame| {
                    input
                        .try_send(Keys::Typed(frame))
                        .map_err(athena_api::Sentence::quoted)
                },
            )
            .unwrap();
        step += 1;
    });
    let result = tokio::time::timeout(Duration::from_secs(15), run)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((result, step), (Some(7), 9));
}

#[tokio::test]
async fn a_terminal_is_one_of_the_callers_kind_and_size() {
    let rig = rig(true).await;
    let (shown, code) = on_terminal(
        &rig,
        "test -t 0 && test -t 1 && test -t 2 && echo is-a-terminal; echo kind=$TERM; stty size; exit 4",
        Vec::new(),
        false,
    )
    .await
    .unwrap();
    assert!(shown.contains("is-a-terminal"), "{shown:?}");
    assert!(shown.contains("kind=vt100"), "{shown:?}");
    assert!(shown.contains("30 100"), "{shown:?}");
    assert_eq!(code, Some(4));
}

#[tokio::test]
async fn what_is_typed_reaches_the_terminal_and_a_new_size_does_too() {
    let rig = rig(true).await;
    let (shown, code) = on_terminal(
        &rig,
        "read line; echo \"got:$line\"; stty size",
        vec![
            Keys::Resized {
                rows: 41,
                columns: 123,
            },
            Keys::Typed(b"hello there\n".to_vec()),
        ],
        false,
    )
    .await
    .unwrap();
    assert!(shown.contains("got:hello there"), "{shown:?}");
    assert!(shown.contains("41 123"), "{shown:?}");
    assert_eq!(code, Some(0));
}

#[tokio::test]
async fn hanging_up_ends_what_runs_on_the_terminal() {
    let rig = rig(true).await;
    let folder = tempfile::tempdir().unwrap();
    let mark = folder.path().join("pid");
    let command = format!("echo $$ > {}; exec sleep 600", mark.display());
    let (_, code) = on_terminal(&rig, &command, Vec::new(), true).await.unwrap();
    assert_eq!(code, None);
    let pid = std::fs::read_to_string(&mark).unwrap();
    let alive = || std::path::Path::new(&format!("/proc/{}", pid.trim())).exists();
    for _ in 0..40 {
        if !alive() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the command still runs after its terminal was hung up");
}

#[tokio::test]
async fn a_device_that_is_not_paired_gets_no_terminal() {
    let rig = rig(false).await;
    assert!(
        on_terminal(&rig, "echo in", Vec::new(), false)
            .await
            .is_err()
    );
}
