//! Running a command on a device whose Athena speaks ADB for this one ([`crate::speak_for`]), over a stream this process
//! holds: what a phone uses to control another phone, where no `adb` program exists and no port may be left open.
//!
//! Each command has a connection of its own, as `adb shell` has: the greeting, one `shell` service, and its end. When the
//! device speaks shell protocol 2 (`shell_v2`), what the command printed comes in packets that also carry its exit code;
//! otherwise the bytes are the output and the code is not known.
use crate::{
    AdbError,
    client::{AUTH, CNXN, STLS},
    wire::{read, write},
};
use athena_api::shell::Keys;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};

const OPEN: u32 = 0x4e45_504f;
const OKAY: u32 = 0x5941_4b4f;
const CLSE: u32 = 0x4553_4c43;
const WRTE: u32 = 0x4554_5257;
/// The protocol version that leaves checksums out, as `adb` itself sends.
const VERSION: u32 = 0x0100_0001;
const MAX_DATA: u32 = 256 * 1024;
/// This side's id for its one stream.
const LOCAL: u32 = 1;
/// How long the device has to answer the greeting.
const GREETING: Duration = Duration::from_secs(15);

/// The packets of shell protocol 2: what the command wrote to its output and error, and its exit code.
const STDIN: u8 = 0;
const STDOUT: u8 = 1;
const STDERR: u8 = 2;
const EXIT: u8 = 3;
const WINDOW_SIZE: u8 = 5;

/// Where a command wrote something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrote {
    Output,
    /// Only a device that speaks shell protocol 2 tells it apart.
    Error,
}

/// Run `command` with `sh` on the device behind `stream`, giving what it prints to `output` as it comes (its output and error
/// together, in the order they arrive). Ends when the command ends, with its exit code when the device tells it, or when
/// `stop` is ready: the command is then closed and its code is not known.
pub async fn exec<S>(
    stream: S,
    command: &str,
    mut output: impl FnMut(&[u8]),
    stop: impl Future<Output = ()>,
) -> Result<Option<i32>, AdbError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    exec_apart(stream, command, |_, bytes| output(bytes), stop).await
}

/// [`exec`], saying of each piece where the command wrote it.
pub async fn exec_apart<S>(
    mut stream: S,
    command: &str,
    mut output: impl FnMut(Wrote, &[u8]),
    stop: impl Future<Output = ()>,
) -> Result<Option<i32>, AdbError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (v2, _) = greet(&mut stream).await?;
    let mut service = if v2 {
        format!("shell,v2,raw:{command}")
    } else {
        format!("shell:{command}")
    }
    .into_bytes();
    service.push(0);
    write(&mut stream, OPEN, LOCAL, 0, &service).await?;

    let mut remote = 0;
    let mut packets = Packets::default();
    let mut code = None;
    tokio::pin!(stop);
    loop {
        let message = tokio::select! {
            message = read(&mut stream) => message?,
            () = &mut stop => {
                if remote != 0 {
                    let _ = write(&mut stream, CLSE, LOCAL, remote, &[]).await;
                }
                return Ok(None);
            }
        };
        match message.command {
            OKAY => remote = message.arg0,
            WRTE => {
                remote = message.arg0;
                if v2 {
                    packets.take(&message.data, &mut output, &mut code);
                } else {
                    output(Wrote::Output, &message.data);
                }
                write(&mut stream, OKAY, LOCAL, remote, &[]).await?;
            }
            CLSE if remote == 0 => return Err(AdbError::Refused),
            CLSE => {
                let _ = write(&mut stream, CLSE, LOCAL, message.arg0, &[]).await;
                return Ok(code);
            }
            _ => {
                return Err(AdbError::Protocol(
                    "a message that is not part of a shell stream",
                ));
            }
        }
    }
}

/// Verify that the far end is actually serving ADB. A successful control
/// connection only establishes who the peer is, not whether adbd is running.
/// No service or shell is opened by this handshake.
pub async fn check_ready<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S) -> Result<(), AdbError> {
    greet(&mut stream).await.map(|_| ())
}

async fn greet<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S) -> Result<(bool, u32), AdbError> {
    write(
        stream,
        CNXN,
        VERSION,
        MAX_DATA,
        b"host::features=shell_v2\0",
    )
    .await?;
    let welcome = tokio::time::timeout(GREETING, read(stream))
        .await
        .map_err(|_| AdbError::Unavailable)?
        .map_err(|error| match error {
            AdbError::Io(ref e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
                ) =>
            {
                AdbError::Unavailable
            }
            other => other,
        })?;
    match welcome.command {
        CNXN => {}
        STLS | AUTH => return Err(AdbError::NotSpokenFor),
        _ => {
            return Err(AdbError::Protocol(
                "an answer to the greeting that is not CNXN",
            ));
        }
    }
    Ok((speaks_shell_v2(&welcome.data), welcome.arg1))
}

/// Launch a command in its own PTY, or request adbd's default shell with an empty command.
/// One ADB WRTE may be in flight per direction; the acknowledgements are independent.
pub async fn terminal<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    command: &str,
    (rows, columns): (u16, u16),
    mut keys: tokio::sync::mpsc::Receiver<Keys>,
    mut output: impl FnMut(&[u8]),
) -> Result<Option<i32>, AdbError> {
    if (!command.is_empty() && command.trim().is_empty())
        || command.contains('\0')
        || command.len() > athena_api::shell::MAX_COMMAND
    {
        return Err(AdbError::Protocol("invalid ADB terminal command"));
    }
    let (v2, max) = greet(&mut stream).await?;
    if !v2 || max < 64 {
        return Err(AdbError::Protocol("interactive ADB requires shell_v2"));
    }
    if keys.is_closed() {
        return Ok(None);
    }
    let service = format!("shell,v2,TERM=xterm-256color,pty:{command}\0");
    if service.len() > max as usize {
        return Err(AdbError::Protocol(
            "command exceeds the device's ADB packet size",
        ));
    }
    write(&mut stream, OPEN, LOCAL, 0, service.as_bytes()).await?;
    let open = tokio::time::timeout(GREETING, read(&mut stream))
        .await
        .map_err(|_| AdbError::Protocol("ADB terminal did not open in time"))??;
    if open.command != OKAY || open.arg0 == 0 || open.arg1 != LOCAL {
        return Err(AdbError::Refused);
    }
    let remote = open.arg0;
    let (mut rx, mut tx) = tokio::io::split(stream);
    let mut packets = Packets::default();
    let mut code = None;
    let mut ready = true;
    let mut pending = Some(Keys::Resized { rows, columns });
    let mut offset = 0;
    let limit = (max.min(64 * 1024) as usize) - 5;
    let mut frame = Vec::new();
    let acknowledgement = tokio::time::sleep(GREETING);
    tokio::pin!(acknowledgement);
    loop {
        // Keep this future alive while handling input: an incoming ADB header
        // may already be partially consumed when the user types or rotates.
        let incoming = read(&mut rx);
        tokio::pin!(incoming);
        let message = loop {
            if keys.is_closed() {
                let _ = write(&mut tx, CLSE, LOCAL, remote, &[]).await;
                return Ok(None);
            }
            if ready && let Some(key) = pending.take() {
                frame.clear();
                frame.resize(5, 0);
                match key {
                    Keys::Resized { rows, columns } => {
                        frame[0] = WINDOW_SIZE;
                        frame.extend_from_slice(
                            format!("{}x{},0x0\0", rows.max(1), columns.max(1)).as_bytes(),
                        );
                    }
                    Keys::Typed(bytes) => {
                        if bytes.is_empty() {
                            continue;
                        }
                        frame[0] = STDIN;
                        let end = (offset + limit).min(bytes.len());
                        frame.extend_from_slice(&bytes[offset..end]);
                        if end < bytes.len() {
                            offset = end;
                            pending = Some(Keys::Typed(bytes));
                        } else {
                            offset = 0;
                        }
                    }
                }
                let len = (frame.len() - 5) as u32;
                frame[1..5].copy_from_slice(&len.to_le_bytes());
                write(&mut tx, WRTE, LOCAL, remote, &frame).await?;
                acknowledgement
                    .as_mut()
                    .reset(tokio::time::Instant::now() + GREETING);
                ready = false;
            }
            tokio::select! {
                result=&mut incoming=>break result?,
                ()=&mut acknowledgement,if !ready=>return Err(AdbError::Protocol("ADB terminal write was not acknowledged")),
                key=keys.recv(),if pending.is_none()=>pending=key,
            }
        };
        if message.arg1 != LOCAL || message.arg0 != remote {
            return Err(AdbError::Protocol("wrong ADB terminal stream"));
        }
        match message.command {
            OKAY => ready = true,
            WRTE => {
                packets.take(
                    &message.data,
                    &mut |_, bytes: &[u8]| output(bytes),
                    &mut code,
                );
                if packets.pending.len() > crate::client::LARGEST as usize {
                    return Err(AdbError::Protocol("oversized ADB terminal packet"));
                }
                write(&mut tx, OKAY, LOCAL, remote, &[]).await?;
            }
            CLSE => {
                let _ = write(&mut tx, CLSE, LOCAL, remote, &[]).await;
                return Ok(code);
            }
            _ => return Err(AdbError::Protocol("unexpected ADB terminal message")),
        }
    }
}

/// Whether the banner of a device (`device::…;features=a,b,c`) lists shell protocol 2.
fn speaks_shell_v2(banner: &[u8]) -> bool {
    let banner = String::from_utf8_lossy(banner);
    banner
        .trim_end_matches('\0')
        .split(';')
        .filter_map(|part| part.split_once("features="))
        .any(|(_, list)| list.split(',').any(|feature| feature == "shell_v2"))
}

/// Shell protocol 2 packets, which do not keep to the boundaries of ADB messages: an id byte, a little-endian length, then
/// that many bytes.
#[derive(Default)]
struct Packets {
    pending: Vec<u8>,
}

impl Packets {
    fn take(&mut self, data: &[u8], output: &mut impl FnMut(Wrote, &[u8]), code: &mut Option<i32>) {
        self.pending.extend_from_slice(data);
        let mut at = 0;
        while self.pending.len() - at >= 5 {
            let length = u32::from_le_bytes([
                self.pending[at + 1],
                self.pending[at + 2],
                self.pending[at + 3],
                self.pending[at + 4],
            ]) as usize;
            if self.pending.len() - at - 5 < length {
                break;
            }
            let body = &self.pending[at + 5..at + 5 + length];
            match self.pending[at] {
                STDOUT => output(Wrote::Output, body),
                STDERR => output(Wrote::Error, body),
                EXIT => *code = body.first().map(|byte| i32::from(*byte)),
                _ => {}
            }
            at += 5 + length;
        }
        self.pending.drain(..at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(id: u8, body: &[u8]) -> Vec<u8> {
        let mut bytes = vec![id];
        bytes.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(body);
        bytes
    }

    #[tokio::test]
    async fn control_only_peer_does_not_count_as_an_adb_connection() {
        let (client, mut peer) = tokio::io::duplex(128);
        let remote = async move {
            let hello = read(&mut peer).await.unwrap();
            assert_eq!(hello.command, CNXN);
            drop(peer);
        };
        let (result, ()) = tokio::join!(check_ready(client), remote);
        assert!(matches!(result, Err(AdbError::Unavailable)));
    }

    #[tokio::test]
    async fn probing_an_adb_peer_never_starts_a_shell() {
        use tokio::io::AsyncReadExt;
        let (client, mut peer) = tokio::io::duplex(128);
        let remote = async move {
            assert_eq!(read(&mut peer).await.unwrap().command, CNXN);
            write(
                &mut peer,
                CNXN,
                VERSION,
                MAX_DATA,
                b"device::features=shell_v2\0",
            )
            .await
            .unwrap();
            assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
        };
        let (result, ()) = tokio::join!(check_ready(client), remote);
        result.unwrap();
    }

    #[test]
    fn packets_split_anywhere_give_the_output_in_order_and_the_code() {
        let mut wire = packet(STDOUT, b"hello ");
        wire.extend(packet(STDERR, b"oops "));
        wire.extend(packet(STDOUT, b"world"));
        wire.extend(packet(EXIT, &[3]));
        for cut in 0..wire.len() {
            let mut packets = Packets::default();
            let (mut printed, mut errors, mut code) = (Vec::new(), Vec::new(), None);
            let mut note = |wrote, bytes: &[u8]| {
                printed.extend_from_slice(bytes);
                if wrote == Wrote::Error {
                    errors.extend_from_slice(bytes);
                }
            };
            packets.take(&wire[..cut], &mut note, &mut code);
            packets.take(&wire[cut..], &mut note, &mut code);
            assert_eq!(printed, b"hello oops world", "cut at {cut}");
            assert_eq!(errors, b"oops ", "cut at {cut}");
            assert_eq!(code, Some(3), "cut at {cut}");
        }
    }

    #[test]
    fn shell_v2_is_read_from_the_features_only() {
        assert!(speaks_shell_v2(
            b"device::ro.product.model=NX;features=cmd,shell_v2,stat_v2\0"
        ));
        assert!(!speaks_shell_v2(
            b"device::ro.product.model=shell_v2;features=cmd\0"
        ));
        assert!(!speaks_shell_v2(b"device::features=shell_v2x\0"));
    }

    /// A device that speaks for this one, on the other end of a pipe: it greets, runs nothing, answers with `reply`.
    async fn device(
        mut end: tokio::io::DuplexStream,
        banner: &'static [u8],
        reply: Vec<Vec<u8>>,
    ) -> Vec<u8> {
        let hello = read(&mut end).await.unwrap();
        assert_eq!(hello.command, CNXN);
        write(&mut end, CNXN, VERSION, MAX_DATA, banner)
            .await
            .unwrap();
        let open = read(&mut end).await.unwrap();
        assert_eq!((open.command, open.arg0), (OPEN, LOCAL));
        write(&mut end, OKAY, 9, LOCAL, &[]).await.unwrap();
        for data in reply {
            write(&mut end, WRTE, 9, LOCAL, &data).await.unwrap();
            let okay = read(&mut end).await.unwrap();
            assert_eq!(okay.command, OKAY);
        }
        write(&mut end, CLSE, 9, LOCAL, &[]).await.unwrap();
        open.data
    }

    #[tokio::test]
    async fn a_command_runs_and_its_output_and_code_come_back() {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let mut wire = packet(STDOUT, b"uid=2000(shell)");
        wire.extend(packet(EXIT, &[0]));
        let half = wire.split_off(7);
        let device = tokio::spawn(device(
            theirs,
            b"device::features=shell_v2\0",
            vec![wire, half],
        ));
        let mut printed = Vec::new();
        let code = exec(
            ours,
            "id",
            |b| printed.extend_from_slice(b),
            std::future::pending(),
        )
        .await
        .unwrap();
        assert_eq!(printed, b"uid=2000(shell)");
        assert_eq!(code, Some(0));
        assert_eq!(device.await.unwrap(), b"shell,v2,raw:id\0");
    }

    #[tokio::test]
    async fn without_shell_v2_the_bytes_are_the_output_and_the_code_is_unknown() {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let device = tokio::spawn(device(
            theirs,
            b"device::features=cmd\0",
            vec![b"plain".to_vec()],
        ));
        let mut printed = Vec::new();
        let code = exec(
            ours,
            "echo plain",
            |b| printed.extend_from_slice(b),
            std::future::pending(),
        )
        .await
        .unwrap();
        assert_eq!((printed.as_slice(), code), (b"plain".as_slice(), None));
        assert_eq!(device.await.unwrap(), b"shell:echo plain\0");
    }

    #[tokio::test]
    async fn a_device_that_asks_for_a_key_is_told_apart() {
        let (ours, mut theirs) = tokio::io::duplex(1024);
        let device = tokio::spawn(async move {
            let _ = read(&mut theirs).await.unwrap();
            write(&mut theirs, STLS, 0x0100_0000, 0, &[]).await.unwrap();
            theirs
        });
        let result = exec(ours, "id", |_| {}, std::future::pending()).await;
        assert!(matches!(result, Err(AdbError::NotSpokenFor)));
        drop(device.await);
    }

    #[tokio::test]
    async fn terminal_keeps_input_and_output_independent_across_partial_packets() {
        use tokio::io::AsyncWriteExt;
        let (ours, mut pipe) = tokio::io::duplex(8192);
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let mut shown = Vec::new();
        let client = terminal(ours, "cat", (24, 80), rx, |bytes| {
            shown.extend_from_slice(bytes)
        });
        let device = async {
            let hello = read(&mut pipe).await.unwrap();
            assert_eq!(hello.command, CNXN);
            write(&mut pipe, CNXN, VERSION, 64, b"device::features=shell_v2\0")
                .await
                .unwrap();
            let open = read(&mut pipe).await.unwrap();
            assert_eq!(open.data, b"shell,v2,TERM=xterm-256color,pty:cat\0");
            write(&mut pipe, OKAY, 9, LOCAL, &[]).await.unwrap();
            let first = read(&mut pipe).await.unwrap();
            assert_eq!(first.data, packet(WINDOW_SIZE, b"24x80,0x0\0"));
            // The peer writes before acknowledging the resize. Its packet must
            // still be acknowledged, not blocked behind a queued input event.
            let prompt = packet(STDOUT, b"$ \x1b[6n");
            write(&mut pipe, WRTE, 9, LOCAL, &prompt[..3])
                .await
                .unwrap();
            assert_eq!(read(&mut pipe).await.unwrap().command, OKAY);
            write(&mut pipe, OKAY, 9, LOCAL, &[]).await.unwrap();
            let mut frame = Vec::new();
            write(&mut frame, WRTE, 9, LOCAL, &prompt[3..])
                .await
                .unwrap();
            pipe.write_all(&frame[..9]).await.unwrap();
            tx.send(Keys::Typed(b"\x1b[1;3R".to_vec())).await.unwrap();
            let reply = read(&mut pipe).await.unwrap();
            assert_eq!(reply.data, packet(STDIN, b"\x1b[1;3R"));
            pipe.write_all(&frame[9..]).await.unwrap();
            assert_eq!(read(&mut pipe).await.unwrap().command, OKAY);
            tx.send(Keys::Typed(vec![b'x'; 86])).await.unwrap();
            tx.send(Keys::Resized {
                rows: 8,
                columns: 53,
            })
            .await
            .unwrap();
            for expected in [
                packet(STDIN, &[b'x'; 59]),
                packet(STDIN, &[b'x'; 27]),
                packet(WINDOW_SIZE, b"8x53,0x0\0"),
            ] {
                write(&mut pipe, OKAY, 9, LOCAL, &[]).await.unwrap();
                let part = read(&mut pipe).await.unwrap();
                assert_eq!((part.command, part.arg0, part.arg1), (WRTE, LOCAL, 9));
                assert_eq!(part.data, expected);
            }
            write(&mut pipe, WRTE, 9, LOCAL, &packet(EXIT, &[7]))
                .await
                .unwrap();
            assert_eq!(read(&mut pipe).await.unwrap().command, OKAY);
            write(&mut pipe, CLSE, 9, LOCAL, &[]).await.unwrap();
            assert_eq!(read(&mut pipe).await.unwrap().command, CLSE);
        };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(client, device)
        })
        .await
        .unwrap();
        assert_eq!(result.unwrap(), Some(7));
        assert_eq!(shown, b"$ \x1b[6n");
    }
    #[tokio::test]
    async fn dropping_the_view_hangs_up_an_idle_adb_shell() {
        let (ours, mut pipe) = tokio::io::duplex(8192);
        let (tx, rx) = tokio::sync::mpsc::channel(2);
        let client = terminal(ours, "cat", (24, 80), rx, |_| panic!("no output expected"));
        let device = async {
            read(&mut pipe).await.unwrap();
            write(
                &mut pipe,
                CNXN,
                VERSION,
                MAX_DATA,
                b"device::features=shell_v2\0",
            )
            .await
            .unwrap();
            read(&mut pipe).await.unwrap();
            write(&mut pipe, OKAY, 3, LOCAL, &[]).await.unwrap();
            assert_eq!(read(&mut pipe).await.unwrap().command, WRTE);
            drop(tx);
            let end = read(&mut pipe).await.unwrap();
            assert_eq!((end.command, end.arg1), (CLSE, 3));
        };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(client, device)
        })
        .await
        .unwrap();
        assert_eq!(result.unwrap(), None);
    }
}
