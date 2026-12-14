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
const STDOUT: u8 = 1;
const STDERR: u8 = 2;
const EXIT: u8 = 3;

/// Run `command` with `sh` on the device behind `stream`, giving what it prints to `output` as it comes (its output and error
/// together, in the order they arrive). Ends when the command ends, with its exit code when the device tells it, or when
/// `stop` is ready: the command is then closed and its code is not known.
pub async fn exec<S>(
    mut stream: S,
    command: &str,
    mut output: impl FnMut(&[u8]),
    stop: impl Future<Output = ()>,
) -> Result<Option<i32>, AdbError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    write(
        &mut stream,
        CNXN,
        VERSION,
        MAX_DATA,
        b"host::features=shell_v2\0",
    )
    .await?;
    let welcome = tokio::time::timeout(GREETING, read(&mut stream))
        .await
        .map_err(|_| AdbError::Protocol("the phone did not answer the greeting in time"))??;
    match welcome.command {
        CNXN => {}
        STLS | AUTH => return Err(AdbError::NotSpokenFor),
        _ => {
            return Err(AdbError::Protocol(
                "an answer to the greeting that is not CNXN",
            ));
        }
    }
    let v2 = speaks_shell_v2(&welcome.data);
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
                    output(&message.data);
                }
                write(&mut stream, OKAY, LOCAL, remote, &[]).await?;
            }
            // Refused before it began: the service does not exist there.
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
    fn take(&mut self, data: &[u8], output: &mut impl FnMut(&[u8]), code: &mut Option<i32>) {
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
                STDOUT | STDERR => output(body),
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

    #[test]
    fn packets_split_anywhere_give_the_output_in_order_and_the_code() {
        let mut wire = packet(STDOUT, b"hello ");
        wire.extend(packet(STDERR, b"oops "));
        wire.extend(packet(STDOUT, b"world"));
        wire.extend(packet(EXIT, &[3]));
        for cut in 0..wire.len() {
            let mut packets = Packets::default();
            let (mut printed, mut code) = (Vec::new(), None);
            packets.take(
                &wire[..cut],
                &mut |b: &[u8]| printed.extend_from_slice(b),
                &mut code,
            );
            packets.take(
                &wire[cut..],
                &mut |b: &[u8]| printed.extend_from_slice(b),
                &mut code,
            );
            assert_eq!(printed, b"hello oops world", "cut at {cut}");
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
}
