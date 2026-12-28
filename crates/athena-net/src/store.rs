//! The small files a program keeps in its state folder. Each is written whole: to a temporary file beside it, then moved over
//! it, so that a reader never sees half of one. Several programs of one person write there (a service, the command line).
use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
    time::Duration,
};

/// How the name of a file that is being written begins; its own name comes at the end.
const UNFINISHED: &str = ".tmp";

/// The folder at `path`, made for this person alone when it is not there.
pub fn folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(path)
}

pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let directory = path.parent().unwrap_or(Path::new("."));
    folder(directory)?;
    let mut file = tempfile::Builder::new()
        .prefix(UNFINISHED)
        .tempfile_in(directory)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// A file that nothing is written to: whoever has it open may hold it, with its locks.
pub fn held(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Kept from reading a file until it is written, by one program at a time: of two changes made at once neither is lost. The
/// lock is a file beside that one, which is another file after each write.
pub fn lock(path: &Path) -> io::Result<File> {
    folder(path.parent().unwrap_or(Path::new(".")))?;
    let lock = held(path)?;
    lock.lock()?;
    Ok(lock)
}

/// Takes away what programs that were killed while they wrote have left in `directory`.
pub fn sweep(directory: &Path) {
    const WRITING: Duration = Duration::from_secs(24 * 60 * 60);
    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        let unfinished = entry.file_name().to_string_lossy().starts_with(UNFINISHED);
        let old = |about: fs::Metadata| {
            let age = about.modified().ok().and_then(|at| at.elapsed().ok());
            about.is_file() && age.is_some_and(|age| age >= WRITING)
        };
        if unfinished && entry.metadata().is_ok_and(old) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn what_a_killed_program_left_goes_and_what_is_being_written_stays() {
        let home = tempfile::tempdir().unwrap();
        let file = |name: &str, hours: u64| {
            let path = home.path().join(name);
            let file = File::create(&path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(hours * 3600))
                .unwrap();
            path
        };
        let (left, writing, kept) = (
            file(".tmpA1b2C3", 25),
            file(".tmpD4e5F6", 1),
            file("grants.json", 25),
        );
        sweep(home.path());
        assert_eq!(
            (left.exists(), writing.exists(), kept.exists()),
            (false, true, true)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_and_what_is_in_it_are_their_persons_alone() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("athena").join("settings");
        write(&file, b"a=1\n").unwrap();
        let _lock = lock(&file.with_extension("lock")).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(file.parent().unwrap()), 0o700);
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&file.with_extension("lock")), 0o600);
    }
}
