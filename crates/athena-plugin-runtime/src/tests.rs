use super::*;
use athena_plugin_api::wire::{ANSWER, ASK, SHOW, Stopped, send};
use std::{
    os::unix::net::UnixStream,
    thread::{JoinHandle, spawn},
};

/// The window's side of one that is served.
struct Served {
    line: UnixStream,
    process: JoinHandle<io::Result<()>>,
}

impl Served {
    fn load(text: &str, limits: Limits) -> Self {
        Self::of(&wat::parse_str(text).unwrap(), limits)
    }

    fn of(module: &[u8], limits: Limits) -> Self {
        let (mut line, there) = UnixStream::pair().unwrap();
        let process = spawn(move || serve(there.try_clone().unwrap(), there));
        send(
            &mut line,
            LOAD,
            &serde_json::to_vec(&limits).unwrap(),
            module,
        )
        .unwrap();
        Self { line, process }
    }

    fn tell(&mut self, text: &str) {
        send(&mut self.line, CALL, text.as_bytes(), &[]).unwrap();
    }

    fn hear(&mut self) -> Message {
        receive(&mut self.line).unwrap().unwrap()
    }

    fn done(&mut self) {
        assert_eq!(self.hear().kind, DONE);
    }

    /// Why it was stopped. Nothing follows, and the process ends well.
    fn stopped(mut self) -> Stopped {
        let last = self.hear();
        assert_eq!(last.kind, STOPPED);
        assert_eq!(receive(&mut self.line).unwrap(), None);
        self.process.join().unwrap().unwrap();
        serde_json::from_slice(&last.text).unwrap()
    }
}

/// An extension whose function does this, with all there is to import.
fn that(does: &str) -> String {
    format!(
        r#"(module
            (import "athena" "input" (func $input (param i32)))
            (import "athena" "ask" (func $ask (param i32 i32 i32 i32) (result i64)))
            (import "athena" "answer" (func $answer (param i32 i32)))
            (import "athena" "show" (func $show (param i32 i32 i32 i32)))
            (import "athena" "say" (func $say (param i32 i32)))
            (memory (export "memory") 2)
            (data (i32.const 0) "last words")
            (func (export "athena_call") (param $length i32) (local $lengths i64) {does}))"#
    )
}

#[test]
fn it_shows_what_it_was_answered_and_ends_with_the_window() {
    // Asks with what it was told and three bytes of it, then shows the answer with its bytes.
    let echo = that(
        "(call $input (i32.const 100))
         (local.set $lengths (call $ask (i32.const 100) (local.get $length) (i32.const 100) (i32.const 3)))
         (call $answer (i32.const 1000) (i32.const 2000))
         (call $show (i32.const 1000) (i32.wrap_i64 (i64.shr_u (local.get $lengths) (i64.const 32)))
            (i32.const 2000) (i32.wrap_i64 (local.get $lengths)))",
    );
    let mut served = Served::load(&echo, Limits::default());
    served.done();
    for _ in 0..2 {
        served.tell("\"back\"");
        let asked = served.hear();
        assert_eq!(
            (asked.kind, asked.text.as_slice(), asked.bytes.as_slice()),
            (ASK, &b"\"back\""[..], &b"\"ba"[..])
        );
        send(&mut served.line, ANSWER, b"\"written\"", &[1, 2]).unwrap();
        let shown = served.hear();
        assert_eq!(
            (shown.kind, shown.text.as_slice(), shown.bytes.as_slice()),
            (SHOW, &b"\"written\""[..], &[1, 2][..])
        );
        served.done();
    }
    drop(served.line);
    served.process.join().unwrap().unwrap();
}

#[test]
fn it_ends_when_the_window_goes_while_it_waits_for_an_answer() {
    let asks = that("(drop (call $ask (i32.const 0) (i32.const 1) (i32.const 0) (i32.const 0)))");
    let mut served = Served::load(&asks, Limits::default());
    served.done();
    served.tell("{}");
    assert_eq!(served.hear().kind, ASK);
    drop(served.line);
    served.process.join().unwrap().unwrap();
}

#[test]
fn one_that_does_not_end_or_wants_too_much_is_stopped_and_says_which() {
    let few = Limits {
        memory: 256 * 1024,
        work: 10_000_000,
    };
    let told = |does: &str| {
        let mut served = Served::load(&that(does), few);
        served.done();
        served.tell("{}");
        served.stopped()
    };
    assert_eq!(told("(loop (br 0))"), Stopped::Work);
    assert_eq!(
        told("(drop (memory.grow (i32.const 100))) unreachable"),
        Stopped::Memory
    );
    let shows_for_ever =
        "(loop (drop (call $ask (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0))) (br 0))";
    // The window is never asked more than the work allows for.
    let mut served = Served::load(&that(shows_for_ever), few);
    served.done();
    served.tell("{}");
    let mut asked = 0;
    let last = loop {
        let message = served.hear();
        if message.kind != ASK {
            break message;
        }
        asked += 1;
        send(&mut served.line, ANSWER, b"{}", &[]).unwrap();
    };
    assert_eq!((last.kind, asked), (STOPPED, 9));
}

#[test]
fn one_that_fails_has_the_last_word() {
    let mut served = Served::load(
        &that("(call $say (i32.const 0) (i32.const 10)) unreachable"),
        Limits::default(),
    );
    served.done();
    served.tell("{}");
    assert_eq!(served.stopped(), Stopped::Failed("last words".into()));
}

#[test]
fn nothing_outside_its_memory_is_read_or_written() {
    for does in [
        "(call $input (i32.const -1))",
        "(call $input (i32.const 131071))",
        "(call $show (i32.const 131000) (i32.const 1000) (i32.const 0) (i32.const 0))",
        "(call $show (i32.const 0) (i32.const 1) (i32.const -8) (i32.const 16))",
        "(drop (call $ask (i32.const 0) (i32.const -1) (i32.const 0) (i32.const 0)))",
        "(call $say (i32.const 131071) (i32.const 2))",
    ] {
        let mut served = Served::load(&that(does), Limits::default());
        served.done();
        served.tell("{}");
        assert!(matches!(served.stopped(), Stopped::Failed(_)), "{does}");
    }
}

#[test]
fn a_module_that_wants_anything_else_is_not_started() {
    let refused = |module: &[u8]| match Served::of(module, Limits::default()).stopped() {
        Stopped::Unfit(why) => why,
        other => panic!("{other:?}"),
    };
    let text = |text: &str| refused(&wat::parse_str(text).unwrap());
    let files = r#"(module (import "wasi_snapshot_preview1" "path_open" (func)))"#;
    assert!(text(files).contains("`path_open` of `wasi_snapshot_preview1`"));
    assert!(text(r#"(module (import "athena" "shell" (func)))"#).contains("`shell`"));
    assert!(text("(module)").contains("`memory`"));
    assert!(text(r#"(module (memory (export "memory") 1))"#).contains("`athena_call`"));
    assert!(
        text(r#"(module (memory (export "memory") 1) (func (export "athena_call")))"#)
            .contains("`athena_call`")
    );
    // Not even in the form that is meant for people, which the interpreter would read.
    assert!(refused(that("").as_bytes()).contains("not WebAssembly"));
    assert!(!refused(b"\0asm\x01\0\0\0\x01").is_empty());
}

#[test]
fn what_runs_as_it_starts_is_held_as_well() {
    let few = Limits {
        work: 1_000_000,
        ..Limits::default()
    };
    let endless = r#"(module (memory (export "memory") 1) (func $f (loop (br 0))) (start $f) (func (export "athena_call") (param i32)))"#;
    assert_eq!(Served::load(endless, few).stopped(), Stopped::Work);
}
