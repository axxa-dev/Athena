//! What the window and the process of an extension send each other, over that process's standard input and output.
//!
//! The window [loads](LOAD) the extension and [tells](CALL) it one thing at a time; the process says when it is
//! [done](DONE). In between it may [ask](ASK) for something, and wait for the [answer](ANSWER), and [show](SHOW) something.
//! So the window always knows whether something is owed to it, and one that stays silent then can be ended.
//!
//! A message is its kind, a byte; the length of its text and of its bytes, a little-endian `u32` each; and then the two.
//! The process hands on the text of an extension as it is, without reading it.
use athena_api::{says, sentence};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

/// To the process, and first: [`Limits`], and the extension.
pub const LOAD: u8 = 1;
/// To the process: a [`Call`](crate::Call).
pub const CALL: u8 = 2;
/// To the process: an [`Answer`](crate::Answer) and its bytes.
pub const ANSWER: u8 = 3;
/// From the process: an [`Ask`](crate::Ask) and its bytes.
pub const ASK: u8 = 4;
/// From the process: a [`Screen`](crate::Screen) and its bytes.
pub const SHOW: u8 = 5;
/// From the process: it is done with what it was told, or it is loaded.
pub const DONE: u8 = 6;
/// From the process, and last: [`Stopped`].
pub const STOPPED: u8 = 7;

/// The most text of one message.
pub const MOST_TEXT: usize = 4 * 1024 * 1024;
/// The most bytes of one message.
pub const MOST_BYTES: usize = 32 * 1024 * 1024;

/// What an extension may use.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Limits {
    /// Bytes of memory.
    pub memory: u32,
    /// Work on one thing it is told: about one for each instruction.
    pub work: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory: 128 << 20,
            work: 10_000_000_000,
        }
    }
}

/// Why an extension had to be stopped.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Stopped {
    /// It is nothing that can be run.
    Unfit(String),
    /// It used up [`Limits::work`].
    Work,
    /// It wanted more than [`Limits::memory`].
    Memory,
    /// It failed: its last words, or what was seen of it.
    Failed(String),
}

says!(Stopped {
    Self::Unfit(why) => sentence!("It cannot be run: {reason}", reason = why),
    Self::Work => sentence!("It worked too long on one thing."),
    Self::Memory => sentence!("It wanted more memory than an extension may have."),
    Self::Failed(why) => sentence!("It failed: {reason}", reason = why),
});

/// One message.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Message {
    /// What it is.
    pub kind: u8,
    /// JSON.
    pub text: Vec<u8>,
    /// What goes beside it.
    pub bytes: Vec<u8>,
}

/// Sends a message, and waits until it is on its way.
///
/// # Errors
/// When the other side is gone, or when the message is larger than one may be.
pub fn send(to: &mut impl Write, kind: u8, text: &[u8], bytes: &[u8]) -> io::Result<()> {
    if text.len() > MOST_TEXT || bytes.len() > MOST_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a message larger than one may be",
        ));
    }
    let mut head = [0; 9];
    head[0] = kind;
    head[1..5].copy_from_slice(&(text.len() as u32).to_le_bytes());
    head[5..].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    // In one piece where it is short, which almost every one is: the other side is woken once.
    let first = [&head, text].concat();
    to.write_all(&first)?;
    to.write_all(bytes)?;
    to.flush()
}

/// Waits for a message. `None` when the other side is gone, between two of them.
///
/// # Errors
/// When the other side goes in the middle of one, or when it is larger than one may be.
pub fn receive(from: &mut impl Read) -> io::Result<Option<Message>> {
    let mut head = [0; 9];
    let first = loop {
        match from.read(&mut head) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            read => break read?,
        }
    };
    if first == 0 {
        return Ok(None);
    }
    from.read_exact(&mut head[first..])?;
    let [kind, text @ .., _, _, _, _] = head;
    let [.., a, b, c, d] = head;
    let (text, bytes) = (
        u32::from_le_bytes(text) as usize,
        u32::from_le_bytes([a, b, c, d]) as usize,
    );
    if text > MOST_TEXT || bytes > MOST_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a message larger than one may be",
        ));
    }
    let mut message = Message {
        kind,
        text: vec![0; text],
        bytes: vec![0; bytes],
    };
    from.read_exact(&mut message.text)?;
    from.read_exact(&mut message.bytes)?;
    Ok(Some(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_arrives_as_it_was_sent_and_the_end_is_told_from_a_break() {
        let mut wire = Vec::new();
        send(&mut wire, SHOW, b"{}", &[0, 255, 7]).unwrap();
        send(&mut wire, DONE, &[], &[]).unwrap();
        let mut from = wire.as_slice();
        let shown = Message {
            kind: SHOW,
            text: b"{}".into(),
            bytes: vec![0, 255, 7],
        };
        assert_eq!(receive(&mut from).unwrap(), Some(shown));
        assert_eq!(
            receive(&mut from).unwrap(),
            Some(Message {
                kind: DONE,
                ..Default::default()
            })
        );
        assert_eq!(receive(&mut from).unwrap(), None);
        for end in 1..14 {
            assert!(receive(&mut &wire[..end]).is_err(), "{end}");
        }
    }

    #[test]
    fn a_message_that_says_it_is_huge_is_refused_before_there_is_room_made_for_it() {
        let mut head = [0xff; 9];
        assert!(receive(&mut head.as_slice()).is_err());
        head[1..5].copy_from_slice(&2u32.to_le_bytes());
        assert!(receive(&mut head.as_slice()).is_err());
        assert!(send(&mut io::sink(), CALL, &vec![0; MOST_TEXT + 1], &[]).is_err());
    }
}
