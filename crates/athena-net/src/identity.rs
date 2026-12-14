//! A device's key kept in a file of its own: read if it is there, made once if it is not, and never
//! replaced.
//!
//! One device must be one identity for good: a second key under the same name is a second device
//! to everyone who met this one. So the rules are about what can never happen:
//!
//! - A file that is there but is not a key is never replaced. It is an error and the person decides.
//! - Two starts at once end as one device. Each writes a private temporary file, then publishes it
//!   without replacement. Linux and Android use `renameat2(RENAME_NOREPLACE)` (Android forbids hard
//!   links in app storage); other platforms use a hard link.
//!
//! The approach follows Peersus's `key_file`, written again here against Athena's own types.
use iroh::SecretKey;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::{io, path::Path};

/// The file's name in the state directory.
pub const FILE: &str = "identity.key";

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("the stored identity is not valid; it has not been replaced")]
    Invalid,
    #[error("the stored identity could not be read; it has not been replaced: {0}")]
    Unreadable(io::Error),
    #[error("the identity could not be saved: {0}")]
    NotSaved(io::Error),
}

fn read(path: &Path) -> Result<Option<SecretKey>, IdentityError> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let bytes: [u8; 32] = bytes.try_into().map_err(|_| IdentityError::Invalid)?;
            Ok(Some(SecretKey::from_bytes(&bytes)))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(IdentityError::Unreadable(error)),
    }
}

fn publish(temporary: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        rustix::fs::renameat_with(
            rustix::fs::CWD,
            temporary,
            rustix::fs::CWD,
            destination,
            rustix::fs::RenameFlags::NOREPLACE,
        )
        .map_err(Into::into)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        std::fs::hard_link(temporary, destination)
    }
}

/// The key of `directory`: made the first time, the same on every start after, including starts at
/// the same moment.
pub fn load(directory: &Path) -> Result<SecretKey, IdentityError> {
    let path = directory.join(FILE);
    if let Some(key) = read(&path)? {
        return Ok(key);
    }
    std::fs::create_dir_all(directory).map_err(IdentityError::NotSaved)?;
    let key = SecretKey::generate();
    // A name of its own per start, from random bytes (a fresh public key is exactly that).
    let suffix: String = key.public().as_bytes()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let temporary = directory.join(format!("{FILE}.new.{suffix}"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let written = options
        .open(&temporary)
        .and_then(|mut file| {
            io::Write::write_all(&mut file, &key.to_bytes())?;
            file.sync_all()
        })
        .and_then(|()| {
            #[cfg(unix)]
            std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))?;
            Ok(())
        });
    let published = written.and_then(|()| publish(&temporary, &path));
    let _ = std::fs::remove_file(&temporary);
    match published {
        Ok(()) => Ok(key),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            read(&path)?.ok_or(IdentityError::NotSaved(error))
        }
        Err(error) => Err(IdentityError::NotSaved(error)),
    }
}

/// Where the key replaced by [`reset`] is kept, so that a reset made by mistake can be undone by hand.
pub const PREVIOUS: &str = "identity.key.previous";

/// Make this device a new one, because its person asked: a new key replaces the old, which is kept once as [`PREVIOUS`].
/// Everyone who allowed the old key must allow the new one; everyone this device allowed stays allowed.
pub fn reset(directory: &Path) -> Result<SecretKey, IdentityError> {
    std::fs::create_dir_all(directory).map_err(IdentityError::NotSaved)?;
    let path = directory.join(FILE);
    let key = SecretKey::generate();
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(IdentityError::NotSaved)?;
    io::Write::write_all(&mut file, &key.to_bytes()).map_err(IdentityError::NotSaved)?;
    file.as_file().sync_all().map_err(IdentityError::NotSaved)?;
    #[cfg(unix)]
    std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o600))
        .map_err(IdentityError::NotSaved)?;
    match std::fs::rename(&path, directory.join(PREVIOUS)) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(IdentityError::NotSaved(error)),
    }
    file.persist(&path)
        .map_err(|error| IdentityError::NotSaved(error.error))?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    #[test]
    fn the_key_is_made_once_and_every_later_start_has_it() {
        let directory = tempfile::tempdir().unwrap();
        let first = load(directory.path()).unwrap().public();
        assert_eq!(first, load(directory.path()).unwrap().public());
    }

    #[test]
    fn starts_at_the_same_moment_end_as_one_device() {
        let directory = tempfile::tempdir().unwrap();
        let threads = 16;
        let barrier = Arc::new(Barrier::new(threads));
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                let (path, barrier) = (directory.path().to_path_buf(), Arc::clone(&barrier));
                std::thread::spawn(move || {
                    barrier.wait();
                    load(&path).unwrap().public()
                })
            })
            .collect();
        let keys: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert!(keys.windows(2).all(|pair| pair[0] == pair[1]));
        assert_eq!(load(directory.path()).unwrap().public(), keys[0]);
    }

    #[test]
    fn a_file_that_is_not_a_key_is_never_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(FILE);
        std::fs::write(&path, [1u8, 2, 3]).unwrap();
        assert!(matches!(
            load(directory.path()),
            Err(IdentityError::Invalid)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), [1u8, 2, 3]);
    }

    #[test]
    fn a_reset_makes_a_new_device_and_keeps_the_old_key_once() {
        let directory = tempfile::tempdir().unwrap();
        let old = load(directory.path()).unwrap();
        let new = reset(directory.path()).unwrap();
        assert_ne!(old.public(), new.public());
        assert_eq!(load(directory.path()).unwrap().public(), new.public());
        assert_eq!(
            std::fs::read(directory.path().join(PREVIOUS)).unwrap(),
            old.to_bytes()
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_private_and_no_temporary_is_left() {
        let directory = tempfile::tempdir().unwrap();
        load(directory.path()).unwrap();
        let mode = std::fs::metadata(directory.path().join(FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }
}
