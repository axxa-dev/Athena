//! Opt-in hardware check: ANDROID_SERIAL is an already authorized forwarded
//! ADB transport for the test phone. The shell's output is never logged.
use athena_api::shell::Keys;
use std::{net::SocketAddr, process::Command, time::Duration};
use tokio::{net::TcpStream, sync::mpsc, time::timeout};

#[tokio::test]
#[ignore = "requires the authorized NX test phone and its existing ADB tunnel"]
async fn real_adbd_pty_keeps_shell_state_across_resize() {
    let target = std::env::var("ANDROID_SERIAL").expect("set the test tunnel");
    let address: SocketAddr = target
        .parse()
        .expect("supply a local forwarded ADB transport");
    assert!(address.ip().is_loopback());
    let expected = std::env::var("EXPECT_SERIAL").expect("supply the test device identity");
    assert!(!expected.is_empty() && expected != "unknown");
    let property = |name: &str| {
        let output = Command::new("adb")
            .args(["-s", &target, "shell", "getprop", name])
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    assert!(property("ro.product.model").starts_with("NX"));
    assert!(property("ro.serialno") == expected);
    timeout(Duration::from_secs(15), async {
        athena_adb::exec::check_ready(TcpStream::connect(address).await.unwrap())
            .await
            .unwrap();
        // No login shell, prompt, injected command or echo. The first output
        // must come from the requested program before any stdin is sent.
        let (input, keys) = mpsc::channel(8);
        let mut output = String::new();
        let mut replied = false;
        let code = athena_adb::exec::terminal(
            TcpStream::connect(address).await.unwrap(),
            "stty -echo; printf 'ready\\n'; read -r n; echo $((n+93)); exit 4",
            (24, 80),
            keys,
            |bytes| {
                output.push_str(&String::from_utf8_lossy(bytes));
                if !replied && output.contains("ready") {
                    input.try_send(Keys::Typed(b"421\r".to_vec())).unwrap();
                    replied = true;
                }
            },
        )
        .await
        .unwrap();
        assert!(replied);
        assert!(output.lines().eq(["ready", "514"]));
        assert_eq!(code, Some(4));

        use athena_api::shell::managed::{Phase, Session};
        let mut session = Session::default();
        let start = session.start();
        let (input, keys) = mpsc::channel(8);
        let mut shown = String::new();
        let mut step = 0;
        let code = athena_adb::exec::terminal(
            TcpStream::connect(address).await.unwrap(),
            &start,
            (26, 83),
            keys,
            |bytes| {
                let status =
                    session.receive(bytes, |part| shown.push_str(&String::from_utf8_lossy(part)));
                if session.phase() != Phase::Idle {
                    return;
                }
                let command = match step {
                    0 => {
                        assert!(shown.is_empty());
                        "v=413; echo stdout; echo stderr >&2; (sleep 0.3; echo ABCD) &"
                    }
                    1 if shown.contains("ABCD") => {
                        assert!(shown.lines().eq(["stdout", "stderr", "ABCD"]));
                        "echo $((v+208)); false"
                    }
                    2 if status == Some(1) => {
                        assert!(shown.contains("621"));
                        "echo $$; tty"
                    }
                    3 if status == Some(0) => {
                        // The independent writer targets only the PTY created by this
                        // test, never a device selected by name or a pre-existing tty.
                        let mut lines = shown.lines().rev();
                        let pts = lines.next().unwrap().strip_prefix("/dev/pts/").unwrap().parse::<u32>().unwrap();
                        let pid = lines.next().unwrap().parse::<u32>().unwrap();
                        let write = format!(
                            "test \"$(readlink /proc/{pid}/fd/1)\" = /dev/pts/{pts} && printf 'ABCD-from-second-terminal\\n' > /proc/{pid}/fd/1"
                        );
                        let result = Command::new("adb").args(["-s", &target, "shell", "-tt", &write]).output().unwrap();
                        assert!(result.status.success(), "second terminal did not confirm the test PTY");
                        step = 4;
                        return;
                    }
                    4 if shown.contains("ABCD-from-second-terminal") => {
                        assert_eq!(shown.matches("ABCD-from-second-terminal").count(), 1);
                        "exit 9"
                    }
                    _ => return,
                };
                session
                    .execute(command, |frame| {
                        input
                            .try_send(Keys::Typed(frame))
                            .map_err(athena_api::Sentence::quoted)
                    })
                    .unwrap();
                step += 1;
            },
        )
        .await
        .unwrap();
        assert_eq!((code, step), (Some(9), 5));

        let stream = TcpStream::connect(address).await.unwrap();
        let (input, keys) = mpsc::channel(8);
        let mut output = String::new();
        let mut step = 0;
        let result = athena_adb::exec::terminal(stream, "", (26, 83), keys, |bytes| {
            output.push_str(&String::from_utf8_lossy(bytes));
            // Wait for each result, not a sleep or the command's echo.
            if step == 0 && !output.trim().is_empty() {
                input
                    .try_send(Keys::Typed(b"v=413; stty size\r".to_vec()))
                    .unwrap();
                step = 1;
            }
            if step == 1 && output.contains("26 83") {
                input
                    .try_send(Keys::Resized {
                        rows: 18,
                        columns: 53,
                    })
                    .unwrap();
                input
                    .try_send(Keys::Typed(b"stty size; echo $((v + 208))\r".to_vec()))
                    .unwrap();
                step = 2;
            }
            if step == 2 && output.contains("18 53") && output.contains("621") {
                input.try_send(Keys::Typed(b"exit 7\r".to_vec())).unwrap();
                step = 3;
            }
        })
        .await
        .unwrap();
        assert_eq!(step, 3);
        assert_eq!(result, Some(7));
    })
    .await
    .expect("test PTY did not complete");
}
