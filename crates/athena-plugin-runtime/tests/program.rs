//! The program itself, as the window starts it.
#![cfg(target_os = "linux")]
use athena_plugin_api::wire::{CALL, DONE, LOAD, Limits, SHOW, receive, send};
use std::{
    fs::read_to_string,
    process::{Command, Stdio},
};

/// Takes 64 MB more, writes in the last of it, and shows `{}` and that byte.
const GROWS: &str = r#"(module
    (import "athena" "show" (func $show (param i32 i32 i32 i32)))
    (memory (export "memory") 1)
    (data (i32.const 0) "{}")
    (func (export "athena_call") (param i32)
        (drop (memory.grow (i32.const 1024)))
        (i32.store8 (i32.const 67108864) (i32.const 7))
        (call $show (i32.const 0) (i32.const 2) (i32.const 67108864) (i32.const 1))))"#;

#[test]
fn it_does_its_work_shut_in() {
    let mut program = Command::new(env!("CARGO_BIN_EXE_athena-wasm-host"))
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = program.stdin.take().unwrap();
    let mut from = program.stdout.take().unwrap();
    let limits = serde_json::to_vec(&Limits::default()).unwrap();
    send(&mut to, LOAD, &limits, &wat::parse_str(GROWS).unwrap()).unwrap();
    assert_eq!(receive(&mut from).unwrap().unwrap().kind, DONE);

    let status = read_to_string(format!("/proc/{}/status", program.id())).unwrap();
    let says = |line: &str| status.lines().any(|one| one == line);
    assert!(says("Seccomp:\t2") && says("NoNewPrivs:\t1"), "{status}");

    send(&mut to, CALL, b"\"back\"", &[]).unwrap();
    let shown = receive(&mut from).unwrap().unwrap();
    assert_eq!((shown.kind, shown.bytes), (SHOW, vec![7]));
    assert_eq!(receive(&mut from).unwrap().unwrap().kind, DONE);
    drop(to);
    assert!(program.wait().unwrap().success());
}
