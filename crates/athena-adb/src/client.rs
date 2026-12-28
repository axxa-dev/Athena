//! An ADB client for one thing: running a shell command on the phone's own `adbd`, the way `adb shell` does, so that this app can
//! start its privileged process without a computer.
//!
//! The connection follows `adb/protocol.txt`: `CNXN`, then either `STLS` (wireless debugging, Android 11 and later: the rest of
//! the connection is TLS, and `adbd` admits a paired key only) or `AUTH` (a plain TCP port: a signed token, or the public key
//! offered for the person to accept on the phone).
use crate::{key::AdbKey, tls};
use athena_api::{says, sentence};
use rustls::{ClientConnection, StreamOwned, pki_types::ServerName};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

pub(crate) const CNXN: u32 = 0x4e58_4e43;
pub(crate) const AUTH: u32 = 0x4854_5541;
const OPEN: u32 = 0x4e45_504f;
const OKAY: u32 = 0x5941_4b4f;
const CLSE: u32 = 0x4553_4c43;
const WRTE: u32 = 0x4554_5257;
pub(crate) const STLS: u32 = 0x534c_5453;
const VERSION: u32 = 0x0100_0000;
pub(crate) const STLS_VERSION: u32 = 0x0100_0000;
const MAX_DATA: u32 = 256 * 1024;
pub(crate) const AUTH_TOKEN: u32 = 1;
pub(crate) const AUTH_SIGNATURE: u32 = 2;
const AUTH_PUBLIC_KEY: u32 = 3;
/// What a message may carry at most, whatever the other side says.
pub(crate) const LARGEST: u32 = 1024 * 1024;

#[derive(Debug)]
pub enum AdbError {
    Io(std::io::Error),
    Unavailable,
    NotPaired(rustls::Error),
    NotAccepted,
    Refused,
    NotSpokenFor,
    Protocol(&'static str),
}
says!(AdbError {
    Self::Io(error) => sentence!("the phone's ADB could not be reached: {reason}", reason = error),
    Self::Unavailable => sentence!("Phone reachable, but ADB did not respond. Check Wireless debugging on that phone."),
    Self::NotPaired(error) => sentence!(
        "the phone's ADB refused this app's key; pair again in Wireless debugging: {reason}",
        reason = error.to_string(),
    ),
    Self::NotAccepted => sentence!("the phone's ADB did not accept this app (the request on the phone was refused or not answered)"),
    Self::Refused => sentence!("the phone's ADB refused to run the command"),
    Self::NotSpokenFor => sentence!("the phone asked for an ADB key of this device's own: Athena there does not speak ADB for it yet (update Athena on \
         that phone, and pair it with its own Wireless debugging)"),
    Self::Protocol(what) => sentence!("the phone's ADB answered something unexpected: {what}", what = *what),
});
impl From<std::io::Error> for AdbError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

trait Channel: Read + Write + Send {}
impl<T: Read + Write + Send> Channel for T {}

struct Message {
    command: u32,
    arg0: u32,
    data: Vec<u8>,
}

/// A connection to `adbd`, authorized.
pub struct AdbConnection {
    channel: Box<dyn Channel>,
    tls: bool,
}

impl AdbConnection {
    /// Connect to `adbd` at `address` as the holder of `key`. On a plain TCP port a key the phone does not know yet is offered
    /// for the person to accept, and the call waits up to `accept_within` for that.
    pub fn connect(
        address: SocketAddr,
        key: &AdbKey,
        accept_within: Duration,
    ) -> Result<Self, AdbError> {
        let socket = TcpStream::connect_timeout(&address, Duration::from_secs(5))?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(Duration::from_secs(15)))?;
        let mut plain = socket.try_clone()?;
        write(&mut plain, CNXN, VERSION, MAX_DATA, b"host::\0")?;
        let mut message = read(&mut plain)?;
        let mut connection = match message.command {
            STLS => {
                write(&mut plain, STLS, STLS_VERSION, 0, &[])?;
                let config = tls::client(key).map_err(AdbError::NotPaired)?;
                let session =
                    ClientConnection::new(config, ServerName::IpAddress(address.ip().into()))
                        .map_err(AdbError::NotPaired)?;
                let mut stream = StreamOwned::new(session, socket);
                while stream.conn.is_handshaking() {
                    stream.conn.complete_io(&mut stream.sock).map_err(|error| {
                        match error.kind() {
                            std::io::ErrorKind::InvalidData => {
                                AdbError::NotPaired(rustls::Error::General(error.to_string()))
                            }
                            _ => AdbError::Io(error),
                        }
                    })?;
                }
                let mut connection = Self {
                    channel: Box::new(stream),
                    tls: true,
                };
                message = read(&mut connection.channel).map_err(|error| match error {
                    // A key adbd does not know ends the session right after the handshake.
                    AdbError::Io(io) => AdbError::NotPaired(rustls::Error::General(io.to_string())),
                    other => other,
                })?;
                connection
            }
            AUTH => {
                if message.arg0 != AUTH_TOKEN {
                    return Err(AdbError::Protocol("an AUTH that is not a token"));
                }
                let signature = key
                    .sign_token(&message.data)
                    .map_err(|_| AdbError::Protocol("the token could not be signed"))?;
                write(&mut plain, AUTH, AUTH_SIGNATURE, 0, &signature)?;
                message = read(&mut plain)?;
                if message.command == AUTH {
                    // Not known: offer the key, and give the person time to answer the dialog on the phone.
                    write(&mut plain, AUTH, AUTH_PUBLIC_KEY, 0, &key.adb_public())?;
                    socket.set_read_timeout(Some(accept_within))?;
                    message = read(&mut plain).map_err(|_| AdbError::NotAccepted)?;
                    socket.set_read_timeout(Some(Duration::from_secs(15)))?;
                }
                Self {
                    channel: Box::new(plain),
                    tls: false,
                }
            }
            _ => Self {
                channel: Box::new(plain),
                tls: false,
            },
        };
        if message.command != CNXN {
            return Err(AdbError::NotAccepted);
        }
        connection.channel.flush()?;
        Ok(connection)
    }

    /// Whether the connection is TLS (wireless debugging) rather than a plain TCP port.
    pub fn is_tls(&self) -> bool {
        self.tls
    }

    /// Run `command` with `sh` on the phone, as the shell user, and give what it printed. A command that leaves a process
    /// running in the background returns when its shell does.
    pub fn shell(&mut self, command: &str) -> Result<Vec<u8>, AdbError> {
        const LOCAL: u32 = 1;
        let mut service = format!("shell:{command}").into_bytes();
        service.push(0);
        write(&mut self.channel, OPEN, LOCAL, 0, &service)?;
        let mut output = Vec::new();
        loop {
            let message = read(&mut self.channel)?;
            match message.command {
                OKAY => {}
                WRTE => {
                    output.extend_from_slice(&message.data);
                    write(&mut self.channel, OKAY, LOCAL, message.arg0, &[])?;
                }
                CLSE if output.is_empty() && message.arg0 == 0 => return Err(AdbError::Refused),
                CLSE => {
                    write(&mut self.channel, CLSE, LOCAL, message.arg0, &[])?;
                    return Ok(output);
                }
                _ => {
                    return Err(AdbError::Protocol(
                        "a message that is not part of a shell stream",
                    ));
                }
            }
        }
    }
}

/// Whether a wireless-debugging `adbd` listens at `address`: it answers the first `CNXN` with `STLS`. Nothing is authenticated or
/// run, and the connection ends after that answer. Every failure, slow answer included, is `false`.
pub fn offers_tls(address: SocketAddr, within: Duration) -> bool {
    let probe = || -> Result<bool, AdbError> {
        let mut socket = TcpStream::connect_timeout(&address, within)?;
        socket.set_read_timeout(Some(within))?;
        socket.set_write_timeout(Some(within))?;
        write(&mut socket, CNXN, VERSION, MAX_DATA, b"host::\0")?;
        Ok(read(&mut socket)?.command == STLS)
    };
    probe().unwrap_or(false)
}

fn write(
    channel: &mut impl Write,
    command: u32,
    arg0: u32,
    arg1: u32,
    data: &[u8],
) -> Result<(), AdbError> {
    let length =
        u32::try_from(data.len()).map_err(|_| AdbError::Protocol("a message too large to send"))?;
    let checksum = data
        .iter()
        .fold(0u32, |sum, byte| sum.wrapping_add(u32::from(*byte)));
    let mut bytes = Vec::with_capacity(24 + data.len());
    for word in [command, arg0, arg1, length, checksum, command ^ 0xffff_ffff] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(data);
    channel.write_all(&bytes)?;
    channel.flush()?;
    Ok(())
}

fn read(channel: &mut impl Read) -> Result<Message, AdbError> {
    let mut header = [0u8; 24];
    channel.read_exact(&mut header)?;
    let word = |i: usize| {
        u32::from_le_bytes([
            header[i * 4],
            header[i * 4 + 1],
            header[i * 4 + 2],
            header[i * 4 + 3],
        ])
    };
    let (command, arg0, length, magic) = (word(0), word(1), word(3), word(5));
    if magic != command ^ 0xffff_ffff {
        return Err(AdbError::Protocol(
            "a message whose magic does not match its command",
        ));
    }
    if length > LARGEST {
        return Err(AdbError::Protocol("a message larger than any adbd sends"));
    }
    let mut data = vec![0u8; length as usize];
    channel.read_exact(&mut data)?;
    Ok(Message {
        command,
        arg0,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_written_and_read_back_as_it_was_and_a_bad_magic_is_refused() {
        let mut wire = Vec::new();
        write(&mut wire, OPEN, 1, 0, b"shell:id\0").unwrap();
        assert_eq!(wire.len(), 24 + 9);
        let message = read(&mut wire.as_slice()).unwrap();
        assert_eq!((message.command, message.arg0), (OPEN, 1));
        assert_eq!(message.data, b"shell:id\0");
        wire[20] ^= 1;
        assert!(matches!(
            read(&mut wire.as_slice()),
            Err(AdbError::Protocol(_))
        ));
    }

    fn answering(command: u32) -> SocketAddr {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            read(&mut socket).unwrap();
            write(&mut socket, command, STLS_VERSION, 0, &[]).unwrap();
        });
        address
    }

    #[test]
    fn only_a_listener_that_answers_stls_is_wireless_debugging() {
        let within = Duration::from_secs(2);
        assert!(offers_tls(answering(STLS), within));
        assert!(!offers_tls(answering(AUTH), within));
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = closed.local_addr().unwrap();
        drop(closed);
        assert!(!offers_tls(address, within));
    }
}
