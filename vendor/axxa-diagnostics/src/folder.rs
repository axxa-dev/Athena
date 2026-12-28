//! The reports of one application on this device.
//!
//! A report is one file or two of the same name, `<kind>-<program>-<milliseconds since 1970>`: a text (`.txt`), a minidump
//! (`.dmp`), or both. Files of other names in the folder are nobody's here: they are not listed and not removed.
use crate::Program;
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// The most reports kept, of every program together. The oldest go first.
const KEEP: usize = 20;
/// The most the minidumps may hold together. The newest is kept whatever it holds.
const DUMPS: u64 = 128 * 1024 * 1024;
/// The most a text holds. What is longer is cut at a line.
const TEXT: usize = 64 * 1024;

/// What a report is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Kind {
    /// A signal ended the program.
    Crash,
    /// Work took longer than it may. The program may have gone on.
    Hang,
    /// The code gave up on one thread.
    Panic,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Crash, Self::Hang, Self::Panic];

    fn word(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::Hang => "hang",
            Self::Panic => "panic",
        }
    }

    /// What a report begins with.
    fn title(self) -> &'static str {
        match self {
            Self::Crash => "A crash",
            Self::Hang => "No answer",
            Self::Panic => "A panic",
        }
    }
}

/// One report, without what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Report {
    /// The name its files have, without an ending. It is what [`Folder::read`] takes.
    pub name: String,
    /// What it is of.
    pub kind: Kind,
    /// The program, as it named itself.
    pub program: String,
    /// When it was made, in milliseconds since 1970.
    pub at: u64,
    /// What its files hold together.
    pub bytes: u64,
    /// Whether it has a text to read.
    pub text: bool,
    /// Whether it has a minidump.
    pub dump: bool,
}

impl Program {
    fn head(&self, kind: Kind) -> String {
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        let build = if cfg!(debug_assertions) { ", a debug build" } else { "" };
        format!("{}\nprogram: {} {} on {os} {arch}{build}\n", kind.title(), self.name, self.version)
    }
}

/// The folder of the reports. Making one touches nothing: it is made with the first report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder(PathBuf);

/// A program's name as it can stand in a file's.
pub(crate) fn plain(program: &str) -> bool {
    !program.is_empty()
        && program.len() <= 64
        && program.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The kind, the program and the time in the name of a report.
fn parts(name: &str) -> Option<(Kind, &str, u64)> {
    let (kind, rest) =
        Kind::ALL.into_iter().find_map(|kind| Some((kind, name.strip_prefix(kind.word())?.strip_prefix('-')?)))?;
    let (program, at) = rest.rsplit_once('-')?;
    let whole = at.len() <= 16 && at.bytes().all(|b| b.is_ascii_digit());
    (plain(program) && whole).then(|| at.parse().ok()).flatten().map(|at| (kind, program, at))
}

impl Folder {
    /// The folder of reports in the folder where the application keeps what is its own.
    pub fn of(data: &Path) -> Self {
        Self(data.join("diagnostics"))
    }

    /// The folder itself.
    pub fn at(path: PathBuf) -> Self {
        Self(path)
    }

    /// Where it is, whether it exists or not.
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The reports, newest first. A folder that does not exist has none.
    pub fn reports(&self) -> io::Result<Vec<Report>> {
        let entries = match fs::read_dir(&self.0) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut found = BTreeMap::<String, Report>::new();
        for entry in entries {
            let entry = entry?;
            let file = entry.file_name();
            let Some((name, ending)) = file.to_str().and_then(|file| file.rsplit_once('.')) else { continue };
            let (Some((kind, program, at)), "txt" | "dmp") = (parts(name), ending) else { continue };
            // Gone since the folder was read, or no file.
            let Ok(about) = entry.metadata() else { continue };
            if !about.is_file() {
                continue;
            }
            let report = found.entry(name.to_owned()).or_insert_with(|| Report {
                name: name.to_owned(),
                kind,
                program: program.to_owned(),
                at,
                bytes: 0,
                text: false,
                dump: false,
            });
            report.bytes += about.len();
            report.text |= ending == "txt";
            report.dump |= ending == "dmp";
        }
        let mut found: Vec<_> = found.into_values().collect();
        found.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.name.cmp(&a.name)));
        Ok(found)
    }

    /// The text of the report `name`.
    pub fn read(&self, name: &str) -> io::Result<String> {
        parts(name).ok_or(io::ErrorKind::InvalidInput)?;
        fs::read_to_string(self.file(name, "txt"))
    }

    /// Removes every report, and nothing else. Says how many went.
    pub fn delete(&self) -> io::Result<usize> {
        let reports = self.reports()?;
        for report in &reports {
            self.remove(report)?;
        }
        Ok(reports.len())
    }

    /// Writes a report in text, which says itself what program and version it is of, and lets go of what is too old. Gives
    /// its name.
    pub fn write(&self, kind: Kind, program: &Program, text: &str) -> io::Result<String> {
        let (name, mut file) = self.create(kind, program.name, "txt")?;
        file.write_all(bounded(&format!("{}{text}", program.head(kind))).as_bytes())?;
        self.keep_newest();
        Ok(name)
    }

    fn file(&self, name: &str, ending: &str) -> PathBuf {
        self.0.join(format!("{name}.{ending}"))
    }

    fn remove(&self, report: &Report) -> io::Result<()> {
        for (there, ending) in [(report.dump, "dmp"), (report.text, "txt")] {
            match fs::remove_file(self.file(&report.name, ending)) {
                Err(error) if there && error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// Makes the folder, for its owner alone.
    pub(crate) fn make(&self) -> io::Result<()> {
        fs::create_dir_all(&self.0)?;
        if !fs::symlink_metadata(&self.0)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    /// The first file of a new report, for its owner alone, and the report's name.
    pub(crate) fn create(&self, kind: Kind, program: &str, ending: &str) -> io::Result<(String, File)> {
        if !plain(program) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.make()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64);
        // Two of the same millisecond are two reports, the second newer than the first. (One from a clock that was wrong is
        // not followed into the future.)
        let last = self.reports()?.iter().map(|report| report.at).find(|at| (now..now + 1000).contains(at));
        for at in last.map_or(now, |last| last + 1)..now + 2000 {
            let name = format!("{}-{program}-{at}", kind.word());
            match private(&self.file(&name, ending)) {
                Ok(file) => return Ok((name, file)),
                // Another program was faster.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    /// The text beside the minidump of the report `name`.
    #[cfg(all(target_os = "linux", feature = "helper"))]
    pub(crate) fn beside(&self, name: &str, text: &str) -> io::Result<()> {
        private(&self.file(name, "txt"))?.write_all(bounded(text).as_bytes())
    }

    /// Removes the oldest reports past the most that are kept. Another program may do the same now: what is gone is gone.
    pub(crate) fn keep_newest(&self) {
        let mut dumps = 0;
        for (index, report) in self.reports().unwrap_or_default().iter().enumerate() {
            if report.dump {
                dumps += report.bytes;
            }
            if index >= KEEP || (index > 0 && report.dump && dumps > DUMPS) {
                let _ = self.remove(report);
            }
        }
    }
}

/// A new file only its owner reads. One that exists is never followed or written over.
fn private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn bounded(text: &str) -> &str {
    let cut = &text[..text.floor_char_boundary(TEXT)];
    if cut.len() == text.len() { text } else { cut.rfind('\n').map_or(cut, |line| &cut[..=line]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, Folder) {
        let data = tempfile::tempdir().unwrap();
        let folder = Folder::of(data.path());
        (data, folder)
    }

    #[test]
    fn a_minidump_and_the_text_beside_it_are_one_report_and_the_newest_comes_first() {
        let (_data, folder) = folder();
        assert_eq!(folder.reports().unwrap(), [], "a folder that is not there has none");
        folder.make().unwrap();
        for (file, held) in [
            ("crash-window-100.dmp", "dump"),
            ("crash-window-100.txt", "text"),
            ("hang-the-service-300.txt", "text"),
            ("panic-window-200.txt", "text"),
        ] {
            fs::write(folder.path().join(file), held).unwrap();
        }
        let others = ["notes.txt", "crash-window-x.dmp", "crash-100.dmp", "crash-Window-1.dmp", "panic-window-1.log"];
        for file in others {
            fs::write(folder.path().join(file), "mine").unwrap();
        }
        fs::create_dir(folder.path().join("panic-window-900.txt")).unwrap();
        let found = folder.reports().unwrap();
        let seen: Vec<_> = found.iter().map(|r| (r.kind, r.program.as_str(), r.at, r.bytes, r.text, r.dump)).collect();
        assert_eq!(
            seen,
            [
                (Kind::Hang, "the-service", 300, 4, true, false),
                (Kind::Panic, "window", 200, 4, true, false),
                (Kind::Crash, "window", 100, 8, true, true),
            ]
        );
        assert_eq!(folder.read(&found[2].name).unwrap(), "text");
        assert_eq!(folder.delete().unwrap(), 3);
        assert_eq!(folder.reports().unwrap(), []);
        for file in others {
            assert!(folder.path().join(file).exists(), "{file} is not a report and stays");
        }
    }

    #[test]
    fn only_a_report_is_read() {
        let (data, folder) = folder();
        folder.make().unwrap();
        fs::write(data.path().join("key.txt"), "secret").unwrap();
        fs::write(folder.path().join("notes.txt"), "mine").unwrap();
        for name in ["../key", "notes", "crash-../key-1", "crash-window-1/../../key", ""] {
            assert_eq!(folder.read(name).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{name}");
        }
    }

    const WINDOW: Program = Program { name: "window", version: "1" };

    #[test]
    fn the_newest_are_kept_and_the_large_ones_only_while_they_fit() {
        let (_data, folder) = folder();
        for n in 0..KEEP + 3 {
            folder.write(Kind::Panic, &WINDOW, &format!("number {n}")).unwrap();
        }
        let kept = folder.reports().unwrap();
        assert_eq!(kept.len(), KEEP);
        assert!(folder.read(&kept[0].name).unwrap().ends_with(&format!("number {}", KEEP + 2)));
        folder.delete().unwrap();
        for at in 1..=3 {
            // Files with nothing in them but a size: they take no room on the disk.
            let file = File::create(folder.path().join(format!("crash-window-{at}.dmp"))).unwrap();
            file.set_len(DUMPS / 2 + 1).unwrap();
        }
        folder.keep_newest();
        assert_eq!(folder.reports().unwrap().iter().map(|r| r.at).collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn two_reports_of_one_moment_are_two_and_a_long_one_ends_with_a_line() {
        let (_data, folder) = folder();
        for _ in 0..10 {
            folder.write(Kind::Hang, &WINDOW, "x").unwrap();
        }
        assert_eq!(folder.reports().unwrap().len(), 10);
        let long = "știe ce face\n".repeat(TEXT / 10);
        let kept = folder.read(&folder.write(Kind::Hang, &WINDOW, &long).unwrap()).unwrap();
        assert!(kept.len() <= TEXT && kept.len() > TEXT - 20 && kept.ends_with("face\n"));
        assert!(folder.write(Kind::Hang, &Program { name: "../window", version: "1" }, "x").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_reads_them() {
        use std::os::unix::fs::PermissionsExt;
        let (_data, folder) = folder();
        let name = folder.write(Kind::Panic, &WINDOW, "x").unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(folder.path()), mode(&folder.file(&name, "txt"))), (0o700, 0o600));
    }
}
