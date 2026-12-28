//! One page of an extension, in a process of its own. It hears what happened from the window, has the extension do
//! something about it, and hands on what that says. It opens nothing, and reads nothing of what it hands on.
mod sandbox;
// They speak over a Unix socket.
#[cfg(all(test, unix))]
mod tests;

use athena_plugin_api::wire::{self, CALL, DONE, LOAD, Limits, Message, STOPPED, receive};
use sandbox::{End, Sandbox};
use std::io::{self, Read, Write};

/// Serves the window until it closes its side, or until the extension has to be stopped, which is told last.
///
/// # Errors
/// When the window goes in the middle of something, or says what has no meaning.
pub fn serve(from: impl Read + 'static, to: impl Write + 'static) -> io::Result<()> {
    let mut window = Window {
        from: Box::new(from),
        to: Box::new(to),
    };
    let Some(first) = window.receive()? else {
        return Ok(());
    };
    if first.kind != LOAD {
        return Err(out_of_turn());
    }
    let limits: Limits = serde_json::from_slice(&first.text)?;
    let ended = match Sandbox::load(first.bytes, limits, window) {
        Ok(mut sandbox) => {
            let why = run(&mut sandbox);
            window = sandbox.into_window();
            why
        }
        Err((why, back)) => {
            window = back;
            why
        }
    };
    match ended {
        End::Closed => Ok(()),
        End::Stopped(why) => window.send(STOPPED, &serde_json::to_vec(&why)?, &[]),
        End::Link(error) => Err(error),
    }
}

/// Has the extension do what the window says, one thing after another. Returns why there is nothing more.
fn run(sandbox: &mut Sandbox) -> End {
    let mut next = || {
        sandbox.window().send(DONE, &[], &[])?;
        match sandbox.window().receive()? {
            None => Err(End::Closed),
            Some(message) if message.kind == CALL => sandbox.call(message.text),
            Some(_) => Err(out_of_turn().into()),
        }
    };
    loop {
        if let Err(why) = next() {
            return why;
        }
    }
}

/// The window said something that has no meaning now.
fn out_of_turn() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "a message out of its turn")
}

/// The two ways to the window.
struct Window {
    from: Box<dyn Read>,
    to: Box<dyn Write>,
}

impl Window {
    fn receive(&mut self) -> io::Result<Option<Message>> {
        receive(&mut self.from)
    }

    fn send(&mut self, kind: u8, text: &[u8], bytes: &[u8]) -> io::Result<()> {
        wire::send(&mut self.to, kind, text, bytes)
    }
}
