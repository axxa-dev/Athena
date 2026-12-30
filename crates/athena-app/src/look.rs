//! What is kept in the state folder is read by a service that stays, and changed by other programs of the same person too: the
//! command line works with a service or without one. Whoever changed something has the service look again and waits until it
//! has. So a device that is let in no more is out when the command ends, and nobody looks at the files again and again.
use crate::{
    extensions,
    paths::{UnixStream, serve_socket, socket},
    phones, profile, settings,
};
use athena_api::{Sentence, frame, sentence};
use athena_net::{identity, permissions};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    path::Path,
    time::{Duration, SystemTime},
};

/// How long a service may take: it may have to stop its host and start it again.
const TIME: Duration = Duration::from_secs(30);

/// What a service is asked over its socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    Look,
}

/// What it answers when it has.
pub type Looked = Result<(), Sentence>;

/// When each of the files that a service or its window reads was written, and how long it is.
pub fn kept(home: &Path) -> [Option<(SystemTime, u64)>; 8] {
    [
        permissions::FILE,
        permissions::SERVICES_FILE,
        identity::FILE,
        phones::FILE,
        settings::FILE,
        profile::NAME_FILE,
        profile::PICTURE_FILE,
        extensions::RIGHTS_FILE,
    ]
    .map(|name| {
        let about = std::fs::metadata(home.join(name)).ok()?;
        Some((about.modified().ok()?, about.len()))
    })
}

/// Has the services of the folder `home` look again, and waits until they have. One that starts later reads it all anyway.
pub fn again(home: &Path) -> Looked {
    for path in [socket(home), serve_socket(home)] {
        let Ok(stream) = UnixStream::connect(path) else {
            continue;
        };
        match ask(stream) {
            Ok(looked) => looked?,
            // It ended meanwhile, or is one from before this was asked, which looks by itself.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {}
            Err(error) => {
                return Err(sentence!(
                    "the running service did not answer: {reason}",
                    reason = error
                ));
            }
        }
    }
    Ok(())
}

fn ask(mut stream: UnixStream) -> io::Result<Looked> {
    stream.set_read_timeout(Some(TIME))?;
    stream.set_write_timeout(Some(TIME))?;
    stream.write_all(&written(&Look::Look)?)?;
    read(&mut stream)
}

pub(crate) fn written(value: &impl Serialize) -> io::Result<Vec<u8>> {
    frame::encode(value).map_err(|error| io::Error::other(error.to_string()))
}

pub(crate) fn read<T: serde::de::DeserializeOwned>(stream: &mut impl Read) -> io::Result<T> {
    let wrong = |error: frame::FrameError| io::Error::other(error.to_string());
    let mut head = [0; 4];
    stream.read_exact(&mut head)?;
    let mut body = vec![0; frame::body_len(head).map_err(wrong)?];
    stream.read_exact(&mut body)?;
    frame::decode(&body).map_err(wrong)
}

/// Looks again with `look` whenever a program of this person asks, for a host that lends nothing else over a socket. Until
/// this program ends.
#[cfg(any(windows, test))]
pub fn when_asked(home: &Path, look: impl Fn() -> Looked + Send + 'static) -> io::Result<()> {
    let path = serve_socket(home);
    if UnixStream::connect(&path).is_ok() {
        return Ok(());
    }
    let _ = std::fs::remove_file(&path);
    let listener = crate::paths::UnixListener::bind(&path)?;
    std::thread::Builder::new()
        .name("athena-look".to_owned())
        .spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(TIME));
                if let Ok(Look::Look) = read(&mut stream)
                    && let Ok(answer) = written(&look())
                {
                    let _ = stream.write_all(&answer);
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::UnixListener;
    use athena_api::Capability;
    use athena_core::{Lifetime, PeerKey, Principal};
    use athena_net::Permissions;

    #[test]
    fn what_a_command_changed_counts_in_the_service_when_the_command_ends() {
        let home = tempfile::tempdir().unwrap();
        let open = || Permissions::open(home.path()).unwrap();
        let (service, command) = (open(), open());
        let served = service.clone();
        when_asked(home.path(), move || {
            served.reload().map_err(Sentence::quoted)
        })
        .unwrap();
        let device = Principal::peer(PeerKey::from_bytes([7; 32]));
        let allowed = || service.check(&device, Capability::Shell).is_allowed();
        let before = kept(home.path());
        command
            .grant(device.clone(), Capability::Shell, Lifetime::Always)
            .unwrap();
        assert!(kept(home.path()) != before && !allowed());
        again(home.path()).unwrap();
        assert!(allowed());
        command.revoke_principal(&device).unwrap();
        again(home.path()).unwrap();
        assert!(!allowed());
        // What it could not read is told to whoever asked.
        std::fs::write(home.path().join(permissions::FILE), "no table").unwrap();
        assert!(again(home.path()).is_err());
    }

    #[test]
    fn without_a_service_there_is_nobody_to_ask() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(again(home.path()), Ok(()));
        // Left by one that was killed.
        drop(UnixListener::bind(socket(home.path())).unwrap());
        assert_eq!(again(home.path()), Ok(()));
    }

    #[test]
    fn a_service_that_ends_instead_of_answering_reads_it_all_when_it_starts() {
        let home = tempfile::tempdir().unwrap();
        let listener = UnixListener::bind(socket(home.path())).unwrap();
        let ends = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            assert_eq!(read::<Look>(&mut stream).unwrap(), Look::Look);
        });
        assert_eq!(again(home.path()), Ok(()));
        ends.join().unwrap();
    }
}
