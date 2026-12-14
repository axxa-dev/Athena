//! ADB messages on an async stream, as `adb/protocol.txt` lays them out: six little-endian words (command, two arguments,
//! the length and checksum of the data, and the command's complement), then the data.
use crate::{AdbError, client::LARGEST};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(crate) struct Message {
    pub(crate) command: u32,
    pub(crate) arg0: u32,
    pub(crate) arg1: u32,
    pub(crate) data: Vec<u8>,
}

pub(crate) async fn write(
    channel: &mut (impl AsyncWrite + Unpin),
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
    channel.write_all(&bytes).await?;
    channel.flush().await?;
    Ok(())
}

pub(crate) async fn read(channel: &mut (impl AsyncRead + Unpin)) -> Result<Message, AdbError> {
    let mut header = [0u8; 24];
    channel.read_exact(&mut header).await?;
    let word = |i: usize| {
        u32::from_le_bytes([
            header[i * 4],
            header[i * 4 + 1],
            header[i * 4 + 2],
            header[i * 4 + 3],
        ])
    };
    let (command, arg0, arg1, length, magic) = (word(0), word(1), word(2), word(3), word(5));
    if magic != command ^ 0xffff_ffff {
        return Err(AdbError::Protocol(
            "a message whose magic does not match its command",
        ));
    }
    if length > LARGEST {
        return Err(AdbError::Protocol("a message larger than any adbd sends"));
    }
    let mut data = vec![0u8; length as usize];
    channel.read_exact(&mut data).await?;
    Ok(Message {
        command,
        arg0,
        arg1,
        data,
    })
}
