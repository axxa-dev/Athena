//! What Linux tells of a shell this program started, and how a folder or a file is written in a line for it.
//!
//! A shell goes to another folder only if it is told to in a line. Such a line has a name in it that anybody may have
//! chosen, as whoever packed an archive did, so it is written by the rules of the very shell that reads it, and not at all
//! where they are not known.
use athena_ui::desktop::Shell;
use rustix::{
    fs::{Access, Mode, OFlags},
    termios::{LocalModes, tcgetattr},
};
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// A shell, by the number of its process.
pub(crate) struct Process(pub u32);

/// The rules a name is quoted by.
#[derive(Clone, Copy)]
enum Words {
    Posix,
    Fish,
    Nu,
}

impl Words {
    /// One word that stands for `path` and nothing else. None for a name that nobody can type: one that is not text, or
    /// has a control character in it, which a terminal takes for a key.
    fn quote(self, path: &Path) -> Option<String> {
        let name = path.to_str()?;
        if name.contains(char::is_control) {
            return None;
        }
        Some(match self {
            Self::Posix => format!("'{}'", name.replace('\'', r"'\''")),
            Self::Fish => {
                let name = name.replace('\\', r"\\").replace('\'', r"\'");
                format!("'{name}'")
            }
            // Nothing stands for anything else between single quotes there, a single quote neither.
            Self::Nu if !name.contains('\'') => format!("'{name}'"),
            Self::Nu => {
                let name = name.replace('\\', r"\\").replace('"', "\\\"");
                format!("\"{name}\"")
            }
        })
    }
}

impl Process {
    fn told(&self, what: &str) -> PathBuf {
        format!("/proc/{}/{what}", self.0).into()
    }

    /// The rules of the shell that runs: one that was started may have made way for another.
    fn words(&self) -> Option<Words> {
        let program = self.told("exe").read_link().ok()?;
        // As the system calls it once an update has replaced it.
        let name = program.file_name()?.to_str()?;
        match name.strip_suffix(" (deleted)").unwrap_or(name) {
            "sh" | "bash" | "zsh" | "dash" | "ksh" | "mksh" => Some(Words::Posix),
            "fish" => Some(Words::Fish),
            "nu" => Some(Words::Nu),
            _ => None,
        }
    }

    /// Whether it has the terminal: a program it runs has that for itself.
    fn is_in_front(&self) -> bool {
        let Ok(stat) = std::fs::read_to_string(self.told("stat")) else {
            return false;
        };
        // After the name, which may have anything in it: its state, parent, group, session and terminal, and the group
        // that has the terminal.
        let mut rest = stat.rsplit(')').next().unwrap_or("").split(' ').skip(3);
        let (group, front) = (rest.next(), rest.nth(2));
        group.is_some() && group == front
    }
}

/// What tells one folder from another, whatever it is called.
fn identity(folder: &Path) -> Option<(u64, u64)> {
    let is = std::fs::metadata(folder).ok()?;
    Some((is.dev(), is.ino()))
}

/// `folder` within the person's own is called as they call that, also where the system keeps it somewhere else.
fn as_they_call_it(folder: PathBuf, home: PathBuf) -> PathBuf {
    let real = home.canonicalize();
    match real.as_ref().map(|real| folder.strip_prefix(real)) {
        Ok(Ok(rest)) if rest.as_os_str().is_empty() => home,
        Ok(Ok(rest)) => home.join(rest),
        _ => folder,
    }
}

impl Shell for Process {
    fn folder(&self, known: &[&Path]) -> Option<PathBuf> {
        let place = self.told("cwd");
        let now = place.read_link().ok()?;
        let is = identity(&place)?;
        let mut names = known.iter().filter(|name| identity(name) == Some(is));
        if let Some(name) = names.next() {
            return Some(name.to_path_buf());
        }
        // One that was deleted has no name any more.
        if identity(&now) != Some(is) {
            return None;
        }
        Some(match std::env::home_dir() {
            Some(home) => as_they_call_it(now, home),
            None => now,
        })
    }

    fn reads(&self) -> bool {
        // A shell takes every key as it comes while it reads a line, and leaves whole lines to the terminal otherwise.
        let terminal = || {
            let flags = OFlags::RDONLY | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::CLOEXEC;
            tcgetattr(rustix::fs::open(self.told("fd/0"), flags, Mode::empty())?)
        };
        self.is_in_front()
            && terminal().is_ok_and(|now| !now.local_modes.contains(LocalModes::ICANON))
    }

    fn way_to(&self, folder: &Path) -> Option<String> {
        if !folder.is_absolute()
            || !folder.is_dir()
            || rustix::fs::access(folder, Access::EXEC_OK).is_err()
        {
            return None;
        }
        // The space keeps it out of the history, in a shell that was told so.
        Some(format!(" cd {}", self.words()?.quote(folder)?))
    }

    fn names(&self, files: &[PathBuf]) -> Option<String> {
        let words = self.words().unwrap_or(Words::Posix);
        let names: Option<Vec<_>> = files.iter().map(|file| words.quote(file)).collect();
        Some(names?.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_api::shell::Keys;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };
    use tokio::sync::{mpsc, oneshot};

    /// Names somebody could give a folder, to have a shell do something else than go there.
    const NAMES: [&str; 14] = [
        "with space",
        "it's",
        "a''b",
        "\"quoted\"",
        "$(touch ran)`touch ran`$HOME",
        "'; touch ran; '",
        "\\'; touch ran; '\\",
        "back\\slash \\\\ \\",
        "bang!! !x",
        "*?[a]{a,b}~",
        "-P",
        "a & touch ran | # x",
        "\"; touch ran; \" 'x'",
        "ăîș 日本 🙂",
    ];

    /// A real shell on a terminal of its own.
    struct Sits {
        shell: Process,
        types: mpsc::Sender<Keys>,
        /// Whether it takes something pasted. As in the window, nothing is typed for it before: what a shell that still
        /// begins is told may be lost.
        takes: Arc<AtomicBool>,
    }
    impl Sits {
        async fn down(program: &str, words: &[&str], folder: &Path) -> Self {
            let (types, keys) = mpsc::channel(64);
            let command = athena_net::outside::OnTerminal {
                program: program.into(),
                words: words.iter().map(Into::into).collect(),
                term: "xterm-256color".to_owned(),
                folder: Some(folder.to_owned()),
            };
            // Some ask what terminal this is, and wait for a while if none answers.
            let answers = types.downgrade();
            let takes = Arc::new(AtomicBool::new(false));
            let told = takes.clone();
            let output = Box::new(move |bytes: &[u8]| {
                let last = |what: &[u8]| bytes.windows(what.len()).rposition(|part| part == what);
                let (on, off) = (last(b"\x1b[?2004h"), last(b"\x1b[?2004l"));
                if on != off {
                    told.store(on > off, Ordering::Release);
                }
                let asks = |what: &[u8]| last(what).is_some();
                let Some(types) = answers.upgrade() else {
                    return;
                };
                if asks(b"\x1b[c") || asks(b"\x1b[0c") {
                    let _ = types.try_send(Keys::Typed(b"\x1b[?1;2c".into()));
                }
                if asks(b"\x1b[6n") {
                    let _ = types.try_send(Keys::Typed(b"\x1b[1;1R".into()));
                }
            });
            let (begun, process) = oneshot::channel();
            let begun = |process| begun.send(process).unwrap();
            tokio::spawn(crate::remote::on_terminal(
                command,
                (30, 200),
                keys,
                output,
                begun,
            ));
            let shell = Process(process.await.unwrap());
            Self {
                shell,
                types,
                takes,
            }
        }
        /// Whether it reads a line, as the window would say.
        fn reads(&self) -> bool {
            self.takes.load(Ordering::Acquire) && self.shell.reads()
        }
        async fn writes(&self, line: &str) {
            let line = Keys::Typed(line.into());
            self.types.send(line).await.unwrap();
        }
        async fn until(&self, what: &str, it_is: impl Fn(&Process) -> bool) {
            for _ in 0..2000 {
                if it_is(&self.shell) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("{what}: it never came");
        }
    }

    #[tokio::test]
    async fn a_shell_goes_to_a_folder_whatever_that_is_called_and_does_nothing_else() {
        let place = tempfile::tempdir().unwrap();
        let place = place.path().canonicalize().unwrap();
        let mut tried = Vec::new();
        for (program, words) in [
            ("bash", &["--noprofile", "--norc"][..]),
            ("zsh", &["-f"]),
            ("fish", &["--no-config"]),
            ("nu", &["--no-config-file"]),
        ] {
            let paths = std::env::var_os("PATH").unwrap_or_default();
            if !std::env::split_paths(&paths).any(|path| path.join(program).is_file()) {
                continue;
            }
            tried.push(program);
            let sits = Sits::down(program, words, &place).await;
            sits.until(program, |_| sits.reads()).await;
            assert_eq!(sits.shell.folder(&[]).as_deref(), Some(&*place));
            for name in NAMES {
                let folder = place.join(name);
                std::fs::create_dir_all(&folder).unwrap();
                let way = sits.shell.way_to(&folder).unwrap();
                // As the window has it typed: something pasted.
                let way = format!("\x1b[200~{way}\x1b[201~\r");
                sits.writes(&way).await;
                let there = |shell: &Process| shell.folder(&[]).as_ref() == Some(&folder);
                sits.until(&format!("{program} to {name}"), |shell| {
                    there(shell) && sits.reads()
                })
                .await;
                assert!(!folder.join("ran").exists() && !place.join("ran").exists());
            }
            // While something else has the terminal, nothing typed there is for the shell.
            sits.writes("cat\r").await;
            sits.until(program, |shell| !shell.reads()).await;
            sits.writes("\x04").await;
            sits.until(program, |_| sits.reads()).await;
        }
        assert!(tried.contains(&"bash"), "{tried:?}");
    }

    #[tokio::test]
    async fn what_cannot_be_typed_or_gone_to_is_no_way() {
        let place = tempfile::tempdir().unwrap();
        let sits = Sits::down("bash", &["--noprofile", "--norc"], place.path()).await;
        for name in ["new\nline", "\u{1b}[201~", "tab\t", "\u{9b}1m"] {
            let folder = place.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            assert_eq!(sits.shell.way_to(&folder), None, "{name:?}");
            assert_eq!(sits.shell.names(&[folder]), None, "{name:?}");
        }
        let file = place.path().join("a file");
        std::fs::write(&file, "").unwrap();
        assert_eq!(sits.shell.way_to(&file), None);
        assert_eq!(sits.shell.way_to(&place.path().join("nothing")), None);
        assert_eq!(sits.shell.way_to(Path::new("relative")), None);
        let names = sits.shell.names(&[file, "/b".into()]).unwrap();
        assert_eq!(names, format!("'{}/a file' '/b'", place.path().display()));
    }

    #[tokio::test]
    async fn a_folder_is_called_as_it_is_known() {
        let place = tempfile::tempdir().unwrap();
        let real = place.path().canonicalize().unwrap().join("real");
        let link = place.path().join("link");
        std::fs::create_dir_all(real.join("below")).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let sits = Sits::down("bash", &["--noprofile", "--norc"], &real).await;
        sits.until("bash", Process::reads).await;
        let folder = |known: &[&Path]| sits.shell.folder(known);
        assert_eq!(folder(&[]).as_ref(), Some(&real));
        assert_eq!(folder(&[place.path(), &link]).as_ref(), Some(&link));
        // As where /home is a link itself.
        assert_eq!(as_they_call_it(real.clone(), link.clone()), link);
        let below = as_they_call_it(real.join("below"), link.clone());
        assert_eq!(below, link.join("below"));
        assert_eq!(as_they_call_it("/usr".into(), link), Path::new("/usr"));
        // Gone, it is no folder anybody could go to.
        std::fs::remove_dir_all(&real).unwrap();
        assert_eq!(folder(&[]), None);
    }
}
