//! Wireless-debugging pairing (`adb pair`): this app gives the phone's `adbd` its public key, proving it knows the six-digit code
//! the phone shows. After this, `adbd` accepts this app's TLS connections until the person removes it from the list of paired
//! devices.
//!
//! The exchange, as AOSP defines it (`adb/pairing_auth`, `adb/pairing_connection`): TLS 1.3; the password is the code followed by
//! 64 bytes exported from the TLS session; SPAKE2 over that password gives a key; AES-128-GCM under a key derived from it carries
//! each side's "peer info" (this side's public key, the phone's GUID). A wrong code shows as a peer info that cannot be opened.
use crate::{
    key::AdbKey,
    spake2::{Role, Spake2},
    tls,
};
use athena_api::{says, sentence};
use ring::{
    aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    hkdf,
};
use rustls::{ClientConnection, ServerConnection, StreamOwned, pki_types::ServerName};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    time::Duration,
};

const CLIENT_NAME: &[u8] = b"adb pair client\0";
const SERVER_NAME: &[u8] = b"adb pair server\0";
const EXPORT_LABEL: &[u8] = b"adb-label\0";
const EXPORT_SIZE: usize = 64;
const KEY_INFO: &[u8] = b"adb pairing_auth aes-128-gcm key";
const VERSION: u8 = 1;
const SPAKE2_MESSAGE: u8 = 0;
const PEER_INFO: u8 = 1;
const PEER_INFO_SIZE: usize = 8192;
const MAX_PAYLOAD: usize = PEER_INFO_SIZE * 2;
/// What a peer info carries (AOSP `PeerInfoType`): the `adb` side's public key, or `adbd`'s GUID.
const PEER_INFO_PUBLIC_KEY: u8 = 0;
const PEER_INFO_GUID: u8 = 1;

#[derive(Debug)]
pub enum PairError {
    Io(std::io::Error),
    Tls(rustls::Error),
    WrongCode,
    Protocol(&'static str),
}
says!(PairError {
    Self::Io(error) => sentence!("the phone's pairing service could not be reached: {reason}", reason = error),
    Self::Tls(error) => sentence!("the secure connection to the pairing service failed: {reason}", reason = error.to_string()),
    Self::WrongCode => sentence!("the pairing code is wrong, or the pairing dialog was closed"),
    Self::Protocol(what) => sentence!("the pairing service answered something unexpected: {what}", what = *what),
});
impl From<std::io::Error> for PairError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}
impl From<rustls::Error> for PairError {
    fn from(error: rustls::Error) -> Self {
        Self::Tls(error)
    }
}

/// Pair with the pairing service at `address` (the port the phone's pairing dialog advertises) using the `code` it shows. The
/// phone's GUID on success.
pub fn pair(address: SocketAddr, code: &str, key: &AdbKey) -> Result<String, PairError> {
    let socket = TcpStream::connect_timeout(&address, Duration::from_secs(10))?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_secs(30)))?;
    let connection = ClientConnection::new(
        tls::client(key)?,
        ServerName::IpAddress(address.ip().into()),
    )?;
    let mut stream = StreamOwned::new(connection, socket);
    while stream.conn.is_handshaking() {
        stream.conn.complete_io(&mut stream.sock)?;
    }
    let exported = stream
        .conn
        .export_keying_material([0u8; EXPORT_SIZE], EXPORT_LABEL, None)?;
    let spake = Spake2::start(
        Role::First,
        CLIENT_NAME,
        SERVER_NAME,
        &password(code, &exported),
        crate::random_64(),
    );

    write_packet(&mut stream, SPAKE2_MESSAGE, &spake.message())?;
    let theirs = read_packet(&mut stream, SPAKE2_MESSAGE)?;
    let theirs: [u8; 32] = theirs
        .try_into()
        .map_err(|_| PairError::Protocol("a SPAKE2 message of the wrong size"))?;
    let mut cipher = Cipher::new(&spake.finish(&theirs).map_err(|_| PairError::WrongCode)?)?;

    let mut info = vec![0u8; PEER_INFO_SIZE];
    info[0] = PEER_INFO_PUBLIC_KEY;
    let public = key.adb_public();
    let length = public.len().min(PEER_INFO_SIZE - 1);
    info[1..=length].copy_from_slice(&public[..length]);
    write_packet(&mut stream, PEER_INFO, &cipher.seal(info)?)?;
    // A phone that could not open ours (a wrong code) closes the connection instead of answering.
    let theirs = read_packet(&mut stream, PEER_INFO).map_err(|error| match error {
        PairError::Io(_) | PairError::Tls(_) => PairError::WrongCode,
        other => other,
    })?;
    let opened = cipher.open(theirs).ok_or(PairError::WrongCode)?;
    if opened.len() != PEER_INFO_SIZE {
        return Err(PairError::Protocol("a peer info of the wrong size"));
    }
    let guid = &opened[1..];
    let end = guid.iter().position(|b| *b == 0).unwrap_or(guid.len());
    Ok(String::from_utf8_lossy(&guid[..end]).into_owned())
}

/// The other side of [`pair`], as `adbd` plays it: one pairing on `listener` with `code`, answering with `guid`. The peer info the
/// client gave (its public key, NUL padded). Used to prove the exchange against the real `adb` client.
pub fn serve_one(
    listener: &TcpListener,
    code: &str,
    key: &AdbKey,
    guid: &str,
) -> Result<Vec<u8>, PairError> {
    let (socket, _) = listener.accept()?;
    socket.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut stream = StreamOwned::new(ServerConnection::new(tls::server(key)?)?, socket);
    while stream.conn.is_handshaking() {
        stream.conn.complete_io(&mut stream.sock)?;
    }
    let exported = stream
        .conn
        .export_keying_material([0u8; EXPORT_SIZE], EXPORT_LABEL, None)?;
    let spake = Spake2::start(
        Role::Second,
        SERVER_NAME,
        CLIENT_NAME,
        &password(code, &exported),
        crate::random_64(),
    );
    let theirs = read_packet(&mut stream, SPAKE2_MESSAGE)?;
    let theirs: [u8; 32] = theirs
        .try_into()
        .map_err(|_| PairError::Protocol("a SPAKE2 message of the wrong size"))?;
    write_packet(&mut stream, SPAKE2_MESSAGE, &spake.message())?;
    let mut cipher = Cipher::new(&spake.finish(&theirs).map_err(|_| PairError::WrongCode)?)?;
    let client_info = cipher
        .open(read_packet(&mut stream, PEER_INFO)?)
        .ok_or(PairError::WrongCode)?;
    let mut info = vec![0u8; PEER_INFO_SIZE];
    info[0] = PEER_INFO_GUID;
    let length = guid.len().min(PEER_INFO_SIZE - 1);
    info[1..=length].copy_from_slice(&guid.as_bytes()[..length]);
    write_packet(&mut stream, PEER_INFO, &cipher.seal(info)?)?;
    stream.flush()?;
    Ok(client_info)
}

fn password(code: &str, exported: &[u8]) -> Vec<u8> {
    let mut password = code.trim().as_bytes().to_vec();
    password.extend_from_slice(exported);
    password
}

fn write_packet(stream: &mut impl Write, kind: u8, payload: &[u8]) -> Result<(), PairError> {
    let length = u32::try_from(payload.len())
        .map_err(|_| PairError::Protocol("a payload too large to send"))?;
    let mut packet = Vec::with_capacity(6 + payload.len());
    packet.push(VERSION);
    packet.push(kind);
    packet.extend_from_slice(&length.to_be_bytes());
    packet.extend_from_slice(payload);
    stream.write_all(&packet)?;
    stream.flush()?;
    Ok(())
}

fn read_packet(stream: &mut impl Read, kind: u8) -> Result<Vec<u8>, PairError> {
    let mut header = [0u8; 6];
    stream.read_exact(&mut header)?;
    if header[0] != VERSION {
        return Err(PairError::Protocol("a pairing packet of another version"));
    }
    if header[1] != kind {
        return Err(PairError::Protocol(
            "a pairing packet of another kind than expected",
        ));
    }
    let length = u32::from_be_bytes([header[2], header[3], header[4], header[5]]) as usize;
    if length == 0 || length > MAX_PAYLOAD {
        return Err(PairError::Protocol(
            "a pairing packet of an impossible size",
        ));
    }
    let mut payload = vec![0u8; length];
    stream.read_exact(&mut payload)?;
    Ok(payload)
}

/// AES-128-GCM with the key derived from SPAKE2's, and a counter per direction for the nonce (its first eight bytes, little
/// endian, as the C code copies a `uint64_t` into it).
struct Cipher {
    key: LessSafeKey,
    sealed: u64,
    opened: u64,
}

struct KeyLength;

impl hkdf::KeyType for KeyLength {
    fn len(&self) -> usize {
        16
    }
}

impl Cipher {
    fn new(shared: &[u8; 64]) -> Result<Self, PairError> {
        let pseudo_random = hkdf::Salt::new(hkdf::HKDF_SHA256, &[]).extract(shared);
        let mut key = [0u8; 16];
        pseudo_random
            .expand(&[KEY_INFO], KeyLength)
            .and_then(|okm| okm.fill(&mut key))
            .map_err(|_| PairError::Protocol("the pairing key could not be derived"))?;
        let key = UnboundKey::new(&AES_128_GCM, &key)
            .map_err(|_| PairError::Protocol("the pairing key was refused"))?;
        Ok(Self {
            key: LessSafeKey::new(key),
            sealed: 0,
            opened: 0,
        })
    }

    fn nonce(counter: u64) -> Nonce {
        let mut bytes = [0u8; 12];
        bytes[..8].copy_from_slice(&counter.to_le_bytes());
        Nonce::assume_unique_for_key(bytes)
    }

    fn seal(&mut self, mut data: Vec<u8>) -> Result<Vec<u8>, PairError> {
        self.key
            .seal_in_place_append_tag(Self::nonce(self.sealed), Aad::empty(), &mut data)
            .map_err(|_| PairError::Protocol("the peer info could not be sealed"))?;
        self.sealed += 1;
        Ok(data)
    }

    fn open(&mut self, mut data: Vec<u8>) -> Option<Vec<u8>> {
        let length = self
            .key
            .open_in_place(Self::nonce(self.opened), Aad::empty(), &mut data)
            .ok()?
            .len();
        self.opened += 1;
        data.truncate(length);
        Some(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> (tempfile::TempDir, AdbKey) {
        let dir = tempfile::tempdir().unwrap();
        let key = AdbKey::load_or_create(dir.path(), "Athena").unwrap();
        (dir, key)
    }

    #[test]
    fn this_client_pairs_with_this_server_and_a_wrong_code_is_said_to_be_wrong() {
        let (_dir, key) = key();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server_key = key.clone();
        let server =
            std::thread::spawn(move || serve_one(&listener, "482913", &server_key, "phone-guid"));
        assert_eq!(pair(address, "482913", &key).unwrap(), "phone-guid");
        let given = server.join().unwrap().unwrap();
        assert!(given[1..].starts_with(&key.adb_public()));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server_key = key.clone();
        let server =
            std::thread::spawn(move || serve_one(&listener, "482913", &server_key, "phone-guid"));
        assert!(matches!(
            pair(address, "111111", &key),
            Err(PairError::WrongCode)
        ));
        assert!(matches!(server.join().unwrap(), Err(PairError::WrongCode)));
    }
}
