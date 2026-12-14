//! This device speaking ADB for a caller it already admitted: the caller's `adb` is met as an `adbd` that needs no key, and
//! everything it says goes to this device's own `adbd` over a connection made with this app's paired key.
//!
//! Only the greeting is spoken here. The caller's `CNXN` (its protocol version, the largest message it takes, and its banner
//! with the features it speaks) is given to `adbd` as this side's own, and `adbd`'s answer (its version, largest message and
//! banner) to the caller; after that both sides speak the same protocol to each other, and the bytes are copied as they are.
//! Who may get here is decided before: a caller reaches this only through a tunnel stream that its grant admitted, and never
//! through a socket on this device (any app on it could open that).
use crate::{
    AdbError, AdbKey,
    client::{AUTH, AUTH_SIGNATURE, AUTH_TOKEN, CNXN, LARGEST, STLS, STLS_VERSION},
    tls,
    wire::{Message, read, write},
};
use rustls::pki_types::ServerName;
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
};

/// How long the caller and `adbd` each have for one step of the greeting.
const STEP: Duration = Duration::from_secs(15);
/// What `adbd` still says after the caller left is given this long to arrive.
const DRAIN: Duration = Duration::from_secs(2);

/// Speak for `caller` to the `adbd` at `adbd` (this device's own, on loopback), as the holder of `key`, until either side
/// ends.
pub async fn speak_for<C>(mut caller: C, adbd: SocketAddr, key: Arc<AdbKey>) -> Result<(), AdbError>
where
    C: AsyncRead + AsyncWrite + Unpin,
{
    let hello = step(read(&mut caller)).await?;
    if hello.command != CNXN {
        return Err(AdbError::Protocol("the caller did not begin with CNXN"));
    }
    let socket = step(async { TcpStream::connect(adbd).await.map_err(AdbError::Io) }).await?;
    socket.set_nodelay(true)?;
    let mut plain = socket;
    write(
        &mut plain,
        CNXN,
        hello.arg0,
        hello.arg1.min(LARGEST),
        &hello.data,
    )
    .await?;
    let answer = step(read(&mut plain)).await?;
    match answer.command {
        STLS => {
            write(&mut plain, STLS, STLS_VERSION, 0, &[]).await?;
            let config = tls::client(&key).map_err(AdbError::NotPaired)?;
            let connector = tokio_rustls::TlsConnector::from(config);
            let name = ServerName::IpAddress(adbd.ip().into());
            let mut secure = step(async {
                connector
                    .connect(name, plain)
                    .await
                    .map_err(|error| AdbError::NotPaired(rustls::Error::General(error.to_string())))
            })
            .await?;
            // A key adbd does not know ends the session right after the handshake.
            let welcome = step(read(&mut secure)).await.map_err(|error| match error {
                AdbError::Io(io) => AdbError::NotPaired(rustls::Error::General(io.to_string())),
                other => other,
            })?;
            relay(caller, secure, welcome).await
        }
        AUTH => {
            if answer.arg0 != AUTH_TOKEN {
                return Err(AdbError::Protocol("an AUTH that is not a token"));
            }
            let signature = key
                .sign_token(&answer.data)
                .map_err(|_| AdbError::Protocol("the token could not be signed"))?;
            write(&mut plain, AUTH, AUTH_SIGNATURE, 0, &signature).await?;
            let welcome = step(read(&mut plain)).await?;
            // A key this device's adbd does not trust is not offered: that would ask this device's person about this app,
            // for a caller somewhere else.
            relay(caller, plain, welcome).await
        }
        _ => relay(caller, plain, answer).await,
    }
}

/// Give the caller `adbd`'s `welcome`, then copy both ways. The whole session ends as soon as either side ends: waiting for
/// both would keep a connection to `adbd` open for a caller that left.
async fn relay<C, D>(mut caller: C, adbd: D, welcome: Message) -> Result<(), AdbError>
where
    C: AsyncRead + AsyncWrite + Unpin,
    D: AsyncRead + AsyncWrite + Unpin,
{
    if welcome.command != CNXN {
        return Err(AdbError::NotAccepted);
    }
    write(&mut caller, CNXN, welcome.arg0, welcome.arg1, &welcome.data).await?;
    let (mut caller_read, mut caller_write) = tokio::io::split(caller);
    let (mut adbd_read, mut adbd_write) = tokio::io::split(adbd);
    let upstream = async {
        tokio::io::copy(&mut caller_read, &mut adbd_write).await?;
        adbd_write.shutdown().await
    };
    let downstream = async {
        tokio::io::copy(&mut adbd_read, &mut caller_write).await?;
        caller_write.shutdown().await
    };
    tokio::pin!(upstream, downstream);
    let result = tokio::select! {
        result = &mut upstream => {
            let _ = tokio::time::timeout(DRAIN, &mut downstream).await;
            result
        }
        result = &mut downstream => result,
    };
    result.map_err(AdbError::Io)
}

async fn step<T>(work: impl Future<Output = Result<T, AdbError>>) -> Result<T, AdbError> {
    tokio::time::timeout(STEP, work)
        .await
        .map_err(|_| AdbError::Protocol("no answer in time during the greeting"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    const OPEN: u32 = 0x4e45_504f;
    const WRTE: u32 = 0x4554_5257;

    /// An `adbd` on a plain port that needs no key: it answers `CNXN` with its own, then echoes every message back.
    async fn plain_adbd() -> (SocketAddr, tokio::task::JoinHandle<Message>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let hello = read(&mut socket).await.unwrap();
            write(
                &mut socket,
                CNXN,
                0x0100_0001,
                4096,
                b"device::ro.product.model=Test;features=shell_v2\0",
            )
            .await
            .unwrap();
            let next = read(&mut socket).await.unwrap();
            write(&mut socket, WRTE, 7, next.arg0, b"echo")
                .await
                .unwrap();
            hello
        });
        (at, task)
    }

    #[tokio::test]
    async fn the_greeting_is_carried_both_ways_and_then_the_bytes_go_through() {
        let (adbd, seen) = plain_adbd().await;
        let key = Arc::new(
            AdbKey::load_or_create(tempfile::tempdir().unwrap().path(), "Athena").unwrap(),
        );
        let (mut caller, ours) = tokio::io::duplex(64 * 1024);
        let speaker = tokio::spawn(speak_for(ours, adbd, key));

        write(
            &mut caller,
            CNXN,
            0x0100_0000,
            1024 * 1024,
            b"host::features=shell_v2,cmd\0",
        )
        .await
        .unwrap();
        let welcome = read(&mut caller).await.unwrap();
        assert_eq!(welcome.command, CNXN);
        assert_eq!(
            (welcome.arg0, welcome.arg1),
            (0x0100_0001, 4096),
            "adbd's version and size reach the caller"
        );
        assert_eq!(
            welcome.data,
            b"device::ro.product.model=Test;features=shell_v2\0"
        );

        write(&mut caller, OPEN, 3, 0, b"shell:id\0").await.unwrap();
        let echoed = read(&mut caller).await.unwrap();
        assert_eq!((echoed.command, echoed.arg0, echoed.arg1), (WRTE, 7, 3));
        assert_eq!(echoed.data, b"echo");

        let hello = seen.await.unwrap();
        assert_eq!(hello.command, CNXN);
        assert_eq!(
            (hello.arg0, hello.arg1),
            (0x0100_0000, LARGEST),
            "the caller's version, its size capped"
        );
        assert_eq!(
            hello.data, b"host::features=shell_v2,cmd\0",
            "adbd sees the caller's features"
        );
        drop(caller);
        let _ = speaker.await;
    }

    #[tokio::test]
    async fn a_caller_that_does_not_greet_is_refused_before_adbd_is_dialled() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adbd = listener.local_addr().unwrap();
        let key = Arc::new(
            AdbKey::load_or_create(tempfile::tempdir().unwrap().path(), "Athena").unwrap(),
        );
        let (mut caller, ours) = tokio::io::duplex(1024);
        write(&mut caller, OPEN, 1, 0, b"shell:id\0").await.unwrap();
        let result = speak_for(ours, adbd, key).await;
        assert!(matches!(result, Err(AdbError::Protocol(_))));
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err(),
            "nothing reached adbd"
        );
    }
}
