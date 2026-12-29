//! Programs of the person's own system: their shell, `adb`, a command they or a device they allowed asks for.
//!
//! Usually they are started as any other. In a Flatpak Athena is closed in with a system that is not the person's: their
//! shell, `adb` and files are outside, so there a program is started outside too, through `flatpak-spawn`. The one outside
//! ends with the one that was started here, however that ends.
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};
use tokio::process::Command;

/// Whether this program is in a Flatpak.
pub fn closed_in() -> bool {
    static IN: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| Path::new("/.flatpak-info").exists());
    *IN
}

/// `program` of the person's system, in their home folder, where the caller names no other.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    if !closed_in() {
        return Command::new(program);
    }
    let mut command = Command::new("flatpak-spawn");
    command.args(through(home().as_deref(), None)).arg(program);
    command
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// What `flatpak-spawn` is told before the program: the folder it starts in, and the kind of its terminal, since no variable
/// of this program goes along.
fn through(folder: Option<&Path>, term: Option<&str>) -> Vec<OsString> {
    let mut words: Vec<OsString> = vec!["--host".into(), "--watch-bus".into()];
    if let Some(folder) = folder {
        let mut word = OsString::from("--directory=");
        word.push(folder);
        words.push(word);
    }
    words.extend(term.map(|term| format!("--env=TERM={term}").into()));
    words
}

/// The person's shell, and what it is told before its own words. In a Flatpak `SHELL` is not theirs; outside it is.
pub fn shell() -> (OsString, Vec<OsString>) {
    if closed_in() {
        let own = r#"exec "${SHELL:-/bin/sh}" "$@""#;
        return ("/bin/sh".into(), vec!["-c".into(), own.into(), "sh".into()]);
    }
    let shell = std::env::var_os("SHELL")
        .filter(|shell| Path::new(shell).is_absolute())
        .unwrap_or_else(|| "/bin/sh".into());
    (shell, Vec::new())
}

/// A program on a terminal of its own.
#[cfg(unix)]
pub struct OnTerminal {
    pub program: OsString,
    pub words: Vec<OsString>,
    /// The kind of terminal, as `TERM` says it.
    pub term: String,
    /// Where it starts; none is where this program is.
    pub folder: Option<PathBuf>,
}

#[cfg(unix)]
impl OnTerminal {
    /// The person's shell in their home folder: `line` run by it, or, with none, the shell as when they sign in (it reads
    /// their profile).
    pub fn shell(line: &str, term: &str) -> Self {
        let (program, mut words) = shell();
        if line.trim().is_empty() {
            words.push("-l".into());
        } else {
            words.extend(["-c".into(), line.into()]);
        }
        Self {
            program,
            words,
            term: term.to_owned(),
            folder: home(),
        }
    }

    /// Starts it on a new terminal of `rows` and `columns`. It is ended when what is returned is let go of.
    pub fn start(
        self,
        rows: u16,
        columns: u16,
    ) -> Result<(pty_process::Pty, tokio::process::Child), pty_process::Error> {
        let (pty, side) = pty_process::open()?;
        pty.resize(pty_process::Size::new(rows, columns))?;
        let child = if closed_in() {
            drop(side);
            self.start_outside(&pty)?
        } else {
            let mut command = pty_process::Command::new(self.program)
                .args(self.words)
                .env("TERM", self.term)
                .kill_on_drop(true);
            if let Some(folder) = self.folder {
                command = command.current_dir(folder);
            }
            incidents::as_before(|| command.spawn(side))?
        };
        Ok((pty, child))
    }

    /// The terminal is opened as nobody's own: a terminal belongs to one session, and it is the shell outside that needs it,
    /// for Ctrl-C and for its jobs.
    fn start_outside(self, pty: &pty_process::Pty) -> std::io::Result<tokio::process::Child> {
        use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt};
        let name = rustix::pty::ptsname(pty, Vec::new())?;
        let nobodys = rustix::fs::OFlags::NOCTTY.bits().cast_signed();
        let side = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(nobodys)
            .open(OsStr::from_bytes(name.as_bytes()))?;
        let mut command = Command::new("flatpak-spawn");
        command
            .args(through(self.folder.as_deref(), Some(&self.term)))
            .arg(self.program)
            .args(self.words)
            .stdin(side.try_clone()?)
            .stdout(side.try_clone()?)
            .stderr(side)
            .process_group(0)
            .kill_on_drop(true);
        incidents::as_before(|| command.spawn())
    }
}
