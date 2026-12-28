//! Commands on a computer ([`ALPN_SHELL`](crate::protocol::ALPN_SHELL)), one stream per command.
//!
//! ```text
//!   caller                                   computer
//!   Run { command }  (a frame)      ─▶
//!                                   ◀─      OUTPUT bytes … (as the command prints them, its output and error together)
//!                                   ◀─      EXIT code     (how it ended), then the stream ends
//! ```
//!
//! What comes back is records, not frames: a kind byte, a big-endian `u32` length, and that many bytes. The caller ends a
//! command by stopping the stream; the computer then ends the command and everything it started.
//!
//! With [`Run::terminal`] the stream is a terminal, as `ssh host` gives: the computer runs the command (none: the person's
//! own shell) on a terminal of its own, and the caller keeps its side of the stream open and sends records too.
//!
//! ```text
//!   caller                                   computer
//!   Run { command, terminal }       ─▶
//!   INPUT bytes … (what is typed)   ─▶
//!   RESIZE rows columns             ─▶      (whenever the caller's window changes size)
//!                                   ◀─      OUTPUT bytes … (what the terminal shows)
//!                                   ◀─      EXIT code, then the stream ends
//! ```
//!
//! The caller ends its side to hang up; the computer hangs the terminal up then, as it does when the caller goes away.
//!
//! With [`Run::input`] the caller's input is carried to the command, as `ssh` carries it: INPUT records, then one empty
//! INPUT record for its end. A stream that ends without it was cut off, and the computer ends the command rather than
//! let it take part of the input for all of it. A computer whose Athena is from before refuses the frame.
use serde::{Deserialize, Serialize};
pub mod managed;

/// The longest command, in bytes.
pub const MAX_COMMAND: usize = 16 * 1024;
/// The most bytes one record carries.
pub const MAX_RECORD: usize = 64 * 1024;

/// What the command printed, to its output or its error.
pub const OUTPUT: u8 = 1;
/// How the command ended: a big-endian `i32`, its exit code, or 128 and the signal that ended it.
pub const EXIT: u8 = 3;
/// The command could not be started: UTF-8 saying why. The stream ends after it.
pub const FAILED: u8 = 4;

/// From the caller, on a terminal: what the person typed.
/// From the caller: what the person typed on a terminal, or bytes for a command's input (empty: its input ended).
pub const INPUT: u8 = 1;
/// From the caller, on a terminal: its size now, as two big-endian `u16`, rows then columns.
pub const RESIZE: u8 = 2;
/// The longest name of a terminal type (`TERM`), in bytes.
pub const MAX_TERM: usize = 64;

/// Local input events, encoded by the terminal transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keys {
    Typed(Vec<u8>),
    Resized { rows: u16, columns: u16 },
}

/// The one frame a caller sends on a stream: the command, run with the computer's shell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    /// Empty when there are [`Run::words`].
    #[serde(default)]
    pub command: String,
    /// A program and what it is given, each as it is, with no shell between: nobody has to know which shell the computer
    /// has to say it right. A computer whose Athena is from before them refuses the frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
    /// Run it on a terminal of this kind and size; with no command, the person's own shell, as when they sign in. A
    /// computer whose Athena is from before terminals refuses the frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<Terminal>,
    /// The command reads what the caller sends; otherwise it has nothing on its input.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub input: bool,
}

/// The caller's terminal: what kind it is (`TERM`) and how large.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terminal {
    pub term: String,
    pub rows: u16,
    pub columns: u16,
}

impl Run {
    /// One command, with nothing on its input.
    pub fn command(command: &str) -> Run {
        Run {
            command: command.to_owned(),
            words: Vec::new(),
            terminal: None,
            input: false,
        }
    }

    /// One program with its words, the first of which is its name, and nothing on its input.
    pub fn program(words: Vec<String>) -> Run {
        Run {
            words,
            ..Run::command("")
        }
    }

    /// This command if it is one the computer runs: at most [`MAX_COMMAND`] bytes and no NUL, which no system takes; not
    /// empty, unless it is a terminal, where none is the person's own shell. It is a line or it is words, not both. A
    /// terminal's kind is a short plain name and its size is not nothing.
    pub fn checked(self) -> Option<Run> {
        let words = match self.words.first() {
            None => true,
            Some(program) => {
                !program.is_empty() && self.command.is_empty() && self.terminal.is_none()
            }
        };
        let terminal = match &self.terminal {
            None => !self.words.is_empty() || !self.command.trim().is_empty(),
            Some(terminal) => {
                !terminal.term.is_empty()
                    && terminal.term.len() <= MAX_TERM
                    && terminal
                        .term
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
                    && terminal.rows > 0
                    && terminal.columns > 0
            }
        };
        let texts = || self.words.iter().chain([&self.command]);
        let length: usize = texts().map(String::len).sum();
        (words && terminal && length <= MAX_COMMAND && !texts().any(|text| text.contains('\0')))
            .then_some(self)
    }
}

/// A [`RESIZE`] record's body.
pub fn size(rows: u16, columns: u16) -> [u8; 4] {
    let (rows, columns) = (rows.to_be_bytes(), columns.to_be_bytes());
    [rows[0], rows[1], columns[0], columns[1]]
}

/// The rows and columns a [`RESIZE`] record's body carries, when it is one and neither is nothing.
pub fn parse_size(body: &[u8]) -> Option<(u16, u16)> {
    let body: [u8; 4] = body.try_into().ok()?;
    let (rows, columns) = (
        u16::from_be_bytes([body[0], body[1]]),
        u16::from_be_bytes([body[2], body[3]]),
    );
    (rows > 0 && columns > 0).then_some((rows, columns))
}

/// The header of a record of `kind` carrying `length` bytes.
pub fn header(kind: u8, length: usize) -> [u8; 5] {
    let mut header = [kind, 0, 0, 0, 0];
    header[1..].copy_from_slice(&(length as u32).to_be_bytes());
    header
}

/// The kind and length a header announces, when the length is one a caller reads.
pub fn parse_header(header: [u8; 5]) -> Option<(u8, usize)> {
    let length = u32::from_be_bytes([header[1], header[2], header[3], header[4]]) as usize;
    (length <= MAX_RECORD).then_some((header[0], length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_round_trips_and_an_oversized_one_is_refused() {
        assert_eq!(parse_header(header(OUTPUT, 12)), Some((OUTPUT, 12)));
        assert_eq!(parse_header(header(EXIT, 4)), Some((EXIT, 4)));
        assert_eq!(parse_header(header(OUTPUT, MAX_RECORD + 1)), None);
    }

    #[test]
    fn only_a_real_command_is_run() {
        let run = |command: &str| Run::command(command).checked();
        assert!(run("ls -la ~").is_some());
        assert!(run("").is_none());
        assert!(run("  \n").is_none());
        assert!(run("echo a\0b").is_none());
        assert!(run(&"x".repeat(MAX_COMMAND + 1)).is_none());
    }

    #[test]
    fn a_terminal_needs_no_command_but_a_plain_kind_and_a_size() {
        let on = |command: &str, term: &str, rows, columns| {
            Run {
                terminal: Some(Terminal {
                    term: term.to_owned(),
                    rows,
                    columns,
                }),
                ..Run::command(command)
            }
            .checked()
        };
        assert!(on("", "xterm-256color", 24, 80).is_some());
        assert!(on("htop", "screen.xterm-256color", 50, 200).is_some());
        assert!(on("", "", 24, 80).is_none());
        assert!(on("", "xterm\n", 24, 80).is_none());
        assert!(on("", "x; rm -rf ~", 24, 80).is_none());
        assert!(on("", &"x".repeat(MAX_TERM + 1), 24, 80).is_none());
        assert!(on("", "xterm", 0, 80).is_none());
        assert!(on("a\0b", "xterm", 24, 80).is_none());
    }

    #[test]
    fn words_are_run_as_they_are_and_never_beside_a_line_or_on_a_terminal() {
        let words = |words: &[&str]| Run::program(words.iter().map(|&word| word.into()).collect());
        let frame = crate::frame::encode(&words(&["df", "a b"])).unwrap();
        assert_eq!(&frame[4..], br#"{"command":"","words":["df","a b"]}"#);
        assert!(words(&["df", ""]).checked().is_some());
        assert!(words(&[]).checked().is_none());
        assert!(words(&["", "a"]).checked().is_none());
        assert!(words(&["df", "a\0"]).checked().is_none());
        assert!(words(&["df", &"a".repeat(MAX_COMMAND)]).checked().is_none());
        let both = Run {
            command: "id".into(),
            ..words(&["df"])
        };
        assert!(both.checked().is_none());
        let terminal = Terminal {
            term: "xterm".into(),
            rows: 24,
            columns: 80,
        };
        assert!(
            Run {
                terminal: Some(terminal),
                ..words(&["df"])
            }
            .checked()
            .is_none()
        );
    }

    #[test]
    fn a_command_from_before_terminals_reads_the_same_and_says_nothing_of_one() {
        let frame = crate::frame::encode(&Run::command("uname -a")).unwrap();
        assert_eq!(&frame[4..], br#"{"command":"uname -a"}"#);
        assert_eq!(
            crate::frame::decode::<Run>(br#"{"command":"uname -a"}"#).unwrap(),
            Run::command("uname -a")
        );
    }

    #[test]
    fn a_size_round_trips_and_nothing_is_not_a_size() {
        assert_eq!(parse_size(&size(24, 80)), Some((24, 80)));
        assert_eq!(parse_size(&size(0, 80)), None);
        assert_eq!(parse_size(&[0, 24, 0]), None);
    }
}
