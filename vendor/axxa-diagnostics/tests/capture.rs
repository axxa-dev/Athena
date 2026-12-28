//! The helper with real crashes: this test starts itself again as the program that is watched, which then does what it is
//! told.
#![cfg(all(target_os = "linux", feature = "helper"))]
use incidents::{Capture, Folder, Kind, Report, Status, Unavailable};
use std::{
    os::unix::process::ExitStatusExt,
    process::{Command, ExitStatus},
    sync::mpsc,
    time::Duration,
};

const ROLE: &str = "AXXA_DIAG_TEST_ROLE";
const DATA: &str = "AXXA_DIAG_TEST_DATA";
/// In the environment, in the memory of the program and on its stack, and never in a report.
const SECRET: &str = "a-key-nobody-may-see-7f3a9c";

#[allow(unconditional_recursion)]
fn deeper(depth: u64) -> u64 {
    let pad = std::hint::black_box([depth; 64]);
    deeper(depth.wrapping_add(pad[(depth % 64) as usize])).wrapping_add(1)
}

fn watched(role: &str) {
    let data = std::env::var(DATA).unwrap();
    let (told, changes) = mpsc::channel();
    let folder = Folder::of(data.as_ref());
    let tell = move |status| {
        let _ = told.send(status);
    };
    let capture = Capture::new(env!("CARGO_BIN_EXE_axxa-diag").into(), "watched", folder, tell);
    capture.set(true);
    let next = || changes.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!((next(), next()), (Status::Starting, Status::Watching));
    capture.note("Devices opened");
    let mut on_the_stack = [0u8; SECRET.len()];
    on_the_stack.copy_from_slice(std::env::var("A_KEY").unwrap().as_bytes());
    std::hint::black_box(&mut on_the_stack);
    for n in 0..3 {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(5 + n));
            }
        });
    }
    std::thread::sleep(Duration::from_millis(100));
    match role {
        "abort" => std::process::abort(),
        // From outside: no instruction of the program brings the signal back.
        "killed" => {
            Command::new("kill").args(["-ABRT", &std::process::id().to_string()]).status().unwrap();
            std::thread::sleep(Duration::from_secs(20));
        }
        "overflow" => {
            let _ = std::thread::Builder::new().name("deep".into()).spawn(|| deeper(1)).unwrap().join();
        }
        "off" => {
            capture.set(false);
            assert_eq!(next(), Status::Off);
            std::process::abort();
        }
        "hang" => {
            assert!(capture.dump());
            let folder = Folder::of(data.as_ref());
            // The text comes last. The program goes on beside it, and is watched as before.
            while !folder.reports().unwrap().iter().any(|report| report.text) {
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(capture.status(), Status::Watching);
        }
        "alone" => {
            Command::new("pkill").args(["-KILL", "-P", &std::process::id().to_string(), "axxa-diag"]).status().unwrap();
            assert_eq!(next(), Status::Unavailable(Unavailable::Ended));
            assert!(!capture.dump());
            capture.set(true);
            assert_eq!((next(), next()), (Status::Starting, Status::Watching), "it is there again when it is wanted");
        }
        _ => {}
    }
    std::hint::black_box(&on_the_stack);
}

#[test]
fn the_program_that_is_watched() {
    if let Ok(role) = std::env::var(ROLE) {
        watched(&role);
    }
}

fn run(role: &str) -> (ExitStatus, Vec<Report>, Folder, tempfile::TempDir) {
    let data = tempfile::tempdir().unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_program_that_is_watched", "--nocapture", "--test-threads", "1"])
        .env(ROLE, role)
        .env(DATA, data.path())
        .env("A_KEY", SECRET)
        .status()
        .unwrap();
    let folder = Folder::of(data.path());
    (status, folder.reports().unwrap(), folder, data)
}

/// The dump and the text of the one report there is.
fn one(reports: &[Report], folder: &Folder, kind: Kind) -> (Vec<u8>, String) {
    let [report] = reports else { panic!("{reports:?}") };
    assert_eq!((report.kind, report.program.as_str(), report.dump, report.text), (kind, "watched", true, true));
    let dump = std::fs::read(folder.path().join(format!("{}.dmp", report.name))).unwrap();
    assert_eq!(&dump[..4], b"MDMP");
    let text = folder.read(&report.name).unwrap();
    assert!(text.contains("Devices opened") && text.contains("The minidump is beside this file"), "{text}");
    for held in [&dump[..], text.as_bytes()] {
        assert!(!held.windows(SECRET.len()).any(|part| part == SECRET.as_bytes()), "a key is in a report");
    }
    // Where its files are is the person's. Which file the program is stays, for whoever looks for the functions in it.
    let program = std::env::current_exe().unwrap();
    let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    let holds = |what: &[u8]| dump.windows(what.len()).any(|part| part == what);
    let place = program.parent().unwrap().to_str().unwrap();
    assert!(!holds(place.as_bytes()) && !holds(&wide(place)), "a folder is in a report");
    assert!(holds(&wide(program.file_name().unwrap().to_str().unwrap())));
    (dump, text)
}

/// The signal a minidump says ended the program.
fn signal(dump: &[u8]) -> u32 {
    let word = |at: usize| u32::from_le_bytes(dump[at..at + 4].try_into().unwrap());
    let list = word(12) as usize;
    let stream = (0..word(8) as usize).map(|n| list + n * 12).find(|entry| word(*entry) == 6).unwrap();
    word(word(stream + 8) as usize + 8)
}

#[test]
fn a_crash_is_kept_and_ends_the_program_as_it_would_have() {
    // A stack that overflows is caught by Rust itself, which then aborts.
    for role in ["abort", "killed", "overflow"] {
        let (status, reports, folder, _data) = run(role);
        assert_eq!(status.signal(), Some(6), "{role}: {status:?}");
        let (dump, text) = one(&reports, &folder, Kind::Crash);
        assert_eq!(signal(&dump), 6, "{role}");
        assert!(text.contains("signal: SIGABRT"), "{text}");
        if role == "overflow" {
            assert!(text.contains("thread: deep"), "{text}");
        }
    }
}

#[test]
fn a_program_that_does_not_answer_is_kept_as_it_is_and_goes_on() {
    let (status, reports, folder, _data) = run("hang");
    assert!(status.success(), "{status:?}");
    let (_, text) = one(&reports, &folder, Kind::Hang);
    assert!(text.starts_with("No answer"), "{text}");
}

#[test]
fn nothing_is_kept_of_a_program_that_ends_or_that_nobody_watches() {
    let (status, reports, ..) = run("nothing");
    assert!(status.success(), "{status:?}");
    assert_eq!(reports, []);
    let (status, reports, ..) = run("off");
    assert_eq!((status.signal(), reports), (Some(6), Vec::new()));
}

#[test]
fn a_helper_that_ends_is_said_to_be_gone() {
    let (status, reports, ..) = run("alone");
    assert!(status.success(), "{status:?}");
    assert_eq!(reports, []);
}
