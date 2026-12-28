//! Alone in its process, whose limits it changes.
#![cfg(target_os = "linux")]
use std::{
    fs::read_to_string,
    process::{Command, id},
};

/// The two limits for the file of a process's memory: what holds now, and how far it may be raised.
fn limits(process: u32) -> [String; 2] {
    let all = read_to_string(format!("/proc/{process}/limits")).unwrap();
    let line = all.lines().find_map(|line| line.strip_prefix("Max core file size")).unwrap();
    let mut words = line.split_whitespace().map(str::to_owned);
    [words.next().unwrap(), words.next().unwrap()]
}

#[test]
fn a_program_leaves_no_core_and_what_is_a_persons_is_started_as_before() {
    // Not nothing already, whatever the system says to begin with.
    let mut shell = Command::new("sh");
    shell.args(["-c", "ulimit -S -c 1024 2>/dev/null; exec \"$0\" --exact inside --ignored --nocapture"]);
    let done = shell.arg(std::env::current_exe().unwrap()).status().unwrap();
    assert!(done.success());
}

#[test]
#[ignore = "run by the test above"]
fn inside() {
    let before = limits(id());
    incidents::leave_no_core().unwrap();
    // Asked for again it does not forget what was there first.
    incidents::leave_no_core().unwrap();
    assert_eq!(limits(id()), ["1".to_owned(), before[1].clone()]);
    let start = || Command::new("sleep").arg("30").spawn().unwrap();
    let mut children = [start(), incidents::as_before(start), start()];
    let theirs = children.each_ref().map(|child| limits(child.id()));
    for child in &mut children {
        child.kill().unwrap();
        child.wait().unwrap();
    }
    assert_eq!(theirs[0][0], "1");
    assert_eq!(theirs[1], before);
    assert_eq!(theirs[2][0], "1");
    assert_eq!(limits(id())[0], "1");
}
