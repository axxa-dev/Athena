//! The programs of a release take the place of those in the folder an application runs from.
//!
//! Everything is written beside what is there and compared with the list first, so an archive that is not what was signed
//! changes nothing. Then each takes its place, and when one cannot, all are put back. What runs goes on as it was started:
//! the new programs are those of the next start.
use crate::{Artifact, Digest, name::is_plain};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fmt, fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

/// The most that an archive may hold.
const MOST_UNPACKED: u64 = 2 << 30;
/// How the names of new files end until they are in their place, and those of the ones that were there.
const NEW: &str = ".new";
const BEFORE: &str = ".before";

/// Who else keeps the programs of an installation current.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kept {
    /// Flatpak.
    Flatpak,
    /// Its person, who fetches the next AppImage.
    AppImage,
    /// Whoever the folder belongs to: a package of the system, or an administrator.
    System,
}

/// Why no program was replaced.
#[derive(Debug)]
pub enum NotReplaced {
    /// What came is not what the list says, or not for this application.
    Another,
    /// It could not be written. Everything is as it was.
    NotWritten(io::Error),
    /// Some programs are new and some are not: they could not be put back either.
    Mixed(io::Error),
}
impl fmt::Display for NotReplaced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Another => f.write_str("the archive is not the one that was published"),
            Self::NotWritten(error) => write!(f, "the programs could not be written: {error}"),
            Self::Mixed(error) => write!(f, "only some of the programs were replaced: {error}"),
        }
    }
}
impl std::error::Error for NotReplaced {}

/// The folder that an application runs from.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Programs {
    folder: PathBuf,
    /// The program that asks, which every release has.
    own: OsString,
}

/// A file that is written and waits for its place.
struct Waits {
    now: PathBuf,
    place: PathBuf,
}
/// All of them. What did not go to its place is removed.
#[derive(Default)]
struct Waiting(Vec<Waits>);
impl Drop for Waiting {
    fn drop(&mut self) {
        for one in &self.0 {
            let _ = fs::remove_file(&one.now);
        }
    }
}

impl Programs {
    /// The folder of the program that runs, as [`std::env::current_exe`] said it when it was started: after an update that
    /// names a file which is gone.
    pub fn beside(program: &Path) -> io::Result<Self> {
        let program = program.canonicalize()?;
        let missing = || io::Error::from(io::ErrorKind::NotFound);
        Ok(Self {
            folder: program.parent().ok_or_else(missing)?.to_owned(),
            own: program.file_name().ok_or_else(missing)?.to_owned(),
        })
    }
    /// Who else keeps them current, if somebody does.
    pub fn kept_by(&self) -> Option<Kept> {
        if std::env::var_os("FLATPAK_ID").is_some() {
            return Some(Kept::Flatpak);
        }
        if std::env::var_os("APPIMAGE").is_some() {
            return Some(Kept::AppImage);
        }
        // What the rights of the folder say is not all: it may be of a system that is only read.
        let probe = self.beside_them(&self.own.to_string_lossy(), NEW);
        let writes = create(&probe, false).is_ok();
        let _ = fs::remove_file(probe);
        (!writes).then_some(Kept::System)
    }
    fn beside_them(&self, name: &str, ending: &str) -> PathBuf {
        self.folder.join(format!(".{name}{ending}"))
    }

    /// Puts the programs of `archive` in place, if they are those of `artifact`. A file that is no program, a licence, is
    /// only brought up to date where it is: an application may stand in a folder with others.
    pub fn replace(&self, archive: impl Read, artifact: &Artifact) -> Result<(), NotReplaced> {
        let another = |_| NotReplaced::Another;
        let mut waiting = Waiting::default();
        let mut seen = BTreeSet::new();
        let unpacked = flate2::read::GzDecoder::new(archive).take(MOST_UNPACKED);
        let mut archive = tar::Archive::new(unpacked);
        for entry in archive.entries().map_err(another)? {
            let mut entry = entry.map_err(another)?;
            let kind = entry.header().entry_type();
            if kind.is_dir() {
                continue;
            }
            let path = entry.path().map_err(another)?.into_owned();
            let name = only_name(&path).filter(|name| kind.is_file() && is_plain(name)).ok_or(NotReplaced::Another)?;
            let listed = artifact.inside.get(name).ok_or(NotReplaced::Another)?;
            if !seen.insert(name.to_owned()) {
                return Err(NotReplaced::Another);
            }
            let runs = entry.header().mode().map_err(another)? & 0o111 != 0 || name.ends_with(".exe");
            let now = self.beside_them(name, NEW);
            let place = self.folder.join(name);
            // Left by one that was cut short: nobody else gives a file this name.
            let _ = fs::remove_file(&now);
            let file = create(&now, runs).map_err(NotReplaced::NotWritten)?;
            waiting.0.push(Waits { now, place });
            let mut written = Written { file, digest: Digest::default(), failed: None };
            if let Err(error) = io::copy(&mut entry, &mut written) {
                // What could not be written, or else what could not be read.
                return Err(written.failed.map_or(NotReplaced::Another, |_| NotReplaced::NotWritten(error)));
            }
            written.file.sync_all().map_err(NotReplaced::NotWritten)?;
            if written.digest.hash() != *listed {
                return Err(NotReplaced::Another);
            }
            if !runs && waiting.0.last().is_some_and(|last| !last.place.exists()) {
                let last = waiting.0.pop().map(|last| fs::remove_file(last.now));
                last.transpose().map_err(NotReplaced::NotWritten)?;
            }
        }
        let own = self.own.to_str().is_some_and(|own| seen.contains(own));
        if !own || seen.len() != artifact.inside.len() {
            return Err(NotReplaced::Another);
        }
        self.take_their_places(&waiting.0)
    }

    fn take_their_places(&self, waiting: &[Waits]) -> Result<(), NotReplaced> {
        let mut done: Vec<(&Path, Option<PathBuf>)> = Vec::new();
        for Waits { now, place } in waiting {
            let moved = self.set_aside(place).and_then(|before| {
                // Known before it is moved: what was set aside comes back also when this one does not go.
                done.push((place, before));
                fs::rename(now, place)
            });
            let Err(error) = moved else { continue };
            for (place, before) in done.iter().rev() {
                let back = match before {
                    Some(before) => fs::rename(before, place),
                    None => fs::remove_file(place).or_else(|error| match error.kind() {
                        io::ErrorKind::NotFound => Ok(()),
                        _ => Err(error),
                    }),
                };
                back.map_err(NotReplaced::Mixed)?;
            }
            return Err(NotReplaced::NotWritten(error));
        }
        for before in done.into_iter().filter_map(|(_, before)| before) {
            // Windows keeps one that runs: see `tidy`.
            let _ = fs::remove_file(before);
        }
        if let Ok(folder) = fs::File::open(&self.folder) {
            let _ = folder.sync_all();
        }
        Ok(())
    }
    /// Keeps what is at `place` under another name, for the case that the new one does not go there.
    fn set_aside(&self, place: &Path) -> io::Result<Option<PathBuf>> {
        match fs::symlink_metadata(place) {
            Ok(there) if there.is_dir() => return Err(io::ErrorKind::IsADirectory.into()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
        let name = place.file_name().unwrap_or_default();
        let before = self.beside_them(&name.to_string_lossy(), BEFORE);
        let _ = fs::remove_file(&before);
        // Both names for a moment, so that the program is there whatever happens. Windows moves over none that runs, and some
        // file systems have no second names.
        if cfg!(windows) || fs::hard_link(place, &before).is_err() {
            fs::rename(place, &before)?;
        }
        Ok(Some(before))
    }

    /// Removes what an earlier update could not, because it still ran: programs whose names begin with `product`.
    pub fn tidy(&self, product: &str) {
        let Ok(files) = fs::read_dir(&self.folder) else { return };
        let begins = format!(".{product}");
        for file in files.flatten() {
            let name = file.file_name();
            let left = name
                .to_str()
                .is_some_and(|name| name.starts_with(&begins) && (name.ends_with(BEFORE) || name.ends_with(NEW)));
            if left {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

/// `athena`, or `athena-0.1.0-dev.42-linux-x86_64/athena`: the name of a file that lies in one folder at most.
fn only_name(path: &Path) -> Option<&str> {
    let mut parts = path.components().filter(|part| *part != Component::CurDir);
    let (first, second) = (parts.next()?, parts.next());
    let (Component::Normal(name), None) = (second.unwrap_or(first), parts.next()) else { return None };
    matches!(first, Component::Normal(_)).then(|| name.to_str())?
}

/// A new file, never one that is there, nor what a link there points to.
fn create(path: &Path, runs: bool) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, if runs { 0o755 } else { 0o644 });
    #[cfg(not(unix))]
    let _ = runs;
    options.open(path)
}

/// A file that is written, and reckoned on the way.
struct Written {
    file: fs::File,
    digest: Digest,
    failed: Option<()>,
}
impl Write for Written {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.file.write(bytes).inspect_err(|_| self.failed = Some(()))?;
        self.digest.write_all(&bytes[..written])?;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
