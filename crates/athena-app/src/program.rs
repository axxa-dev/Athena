//! A program run on a device for somebody who reads what it wrote, as an extension does. Its words reach it as they are, and
//! what it says went wrong is kept apart where the device tells it apart.
use athena_adb::exec::{Wrote, exec_apart};
use athena_api::{Sentence, sentence};
use athena_net::tunnel::Direct;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Notify;

/// The most of its output that is kept. It is ended when it writes more.
pub const MOST_OUTPUT: usize = athena_plugin_api::call::MOST_OUTPUT;
/// The most of its complaints that is kept.
const MOST_ERROR: usize = athena_plugin_api::call::MOST_ERROR;
/// How long it may run.
pub const TIME: Duration = Duration::from_secs(120);

/// A program that ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// `None` when it was ended, or when the device does not say.
    pub code: Option<i32>,
    pub output: Vec<u8>,
    /// What it says went wrong. A computer does not tell it apart: there it is in the output.
    pub error: String,
    /// It wrote more than [`MOST_OUTPUT`].
    pub cut: bool,
}

/// What is kept of what it writes.
#[derive(Default)]
struct Kept {
    output: Vec<u8>,
    error: Vec<u8>,
    cut: bool,
}

impl Kept {
    /// Returns whether there is room for more.
    fn take(&mut self, wrote: Wrote, bytes: &[u8]) -> bool {
        let (kept, most) = match wrote {
            Wrote::Output => (&mut self.output, MOST_OUTPUT),
            Wrote::Error => (&mut self.error, MOST_ERROR),
        };
        let room = most - kept.len();
        kept.extend_from_slice(&bytes[..bytes.len().min(room)]);
        // More complaints than anybody reads are no reason to end it.
        self.cut |= wrote == Wrote::Output && bytes.len() > room;
        !self.cut
    }

    fn ran(self, code: Option<i32>) -> Ran {
        Ran {
            code,
            output: self.output,
            error: String::from_utf8_lossy(&self.error).into_owned(),
            cut: self.cut,
        }
    }
}

/// `words` as a line that the shell of any phone reads back as the same words.
pub fn quoted(words: &[String]) -> Result<String, Sentence> {
    if words.is_empty() || words.iter().any(|word| word.contains('\0')) {
        return Err(sentence!(
            "that command cannot be sent: it is empty, or holds a NUL"
        ));
    }
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"_-./:=@%+,".contains(&b);
    let quoted = words.iter().map(|word| match word.as_str() {
        word if !word.is_empty() && word.bytes().all(plain) => word.to_owned(),
        word => format!("'{}'", word.replace('\'', r"'\''")),
    });
    Ok(quoted.collect::<Vec<_>>().join(" "))
}

/// Ends what runs past [`TIME`].
async fn in_time<T>(work: impl Future<Output = Result<T, Sentence>>) -> Result<T, Sentence> {
    tokio::time::timeout(TIME, work).await.map_err(|_| {
        sentence!(
            "the command ran past {seconds} seconds and was ended",
            seconds = TIME.as_secs()
        )
    })?
}

/// Ready with either.
async fn either(stop: impl Future<Output = ()>, full: &Notify) {
    tokio::select! {
        () = stop => {}
        () = full.notified() => {}
    }
}

/// Runs a program on the phone whose ADB is at the other end of `stream`.
pub async fn on_phone(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    words: &[String],
    stop: impl Future<Output = ()>,
) -> Result<Ran, Sentence> {
    let line = quoted(words)?;
    let (mut kept, full) = (Kept::default(), Notify::new());
    let output = |wrote, bytes: &[u8]| {
        if !kept.take(wrote, bytes) {
            full.notify_one();
        }
    };
    let code = in_time(async {
        exec_apart(stream, &line, output, either(stop, &full))
            .await
            .map_err(Sentence::from)
    })
    .await?;
    Ok(kept.ran(code))
}

/// Runs a program on the computer `shell` leads to.
pub async fn on_computer(
    shell: &Direct,
    words: Vec<String>,
    stop: impl Future<Output = ()>,
) -> Result<Ran, Sentence> {
    let (mut kept, full) = (Kept::default(), Notify::new());
    let output = |bytes: &[u8]| {
        if !kept.take(Wrote::Output, bytes) {
            full.notify_one();
        }
    };
    let code = in_time(async {
        let (tx, rx) = shell.open_bi().await?;
        athena_net::shell::run_program(tx, rx, words, output, either(stop, &full)).await
    })
    .await?;
    Ok(kept.ran(code))
}

/// Runs a program on the phone this computer's `adb` calls `serial`.
#[cfg(feature = "desktop")]
pub async fn by_adb(
    serial: &str,
    words: &[String],
    stop: impl Future<Output = ()>,
) -> Result<Ran, Sentence> {
    let line = quoted(words)?;
    let mut adb = tokio::process::Command::new(crate::adb::program());
    adb.args(["-s", serial, "shell", "-T", &line]);
    let mut kept = Kept::default();
    let code = in_time(async {
        child(&mut adb, stop, |wrote, bytes| kept.take(wrote, bytes))
            .await
            .map_err(|error| crate::adb::not_found(&error))
    })
    .await?;
    Ok(kept.ran(code))
}

/// Runs a program on this computer, in the person's own folder.
#[cfg(feature = "desktop")]
pub async fn here(words: &[String], stop: impl Future<Output = ()>) -> Result<Ran, Sentence> {
    let Some((program, words)) = words.split_first() else {
        return Err(sentence!(
            "that command cannot be sent: it is empty, or holds a NUL"
        ));
    };
    let mut command = tokio::process::Command::new(program);
    command.args(words);
    if let Some(home) = std::env::home_dir() {
        command.current_dir(home);
    }
    let mut kept = Kept::default();
    let code = in_time(async {
        child(&mut command, stop, |wrote, bytes| kept.take(wrote, bytes))
            .await
            .map_err(|error| {
                sentence!(
                    "{program} could not be started: {reason}",
                    program = program,
                    reason = error
                )
            })
    })
    .await?;
    Ok(kept.ran(code))
}

/// Runs `command` with nothing on its input and gives what it writes to `wrote` as it comes. It is ended when `stop` is
/// ready, or when `wrote` says that this is enough. Its code, if it ended by itself.
#[cfg(feature = "desktop")]
pub(crate) async fn child(
    command: &mut tokio::process::Command,
    stop: impl Future<Output = ()>,
    mut wrote: impl FnMut(Wrote, &[u8]) -> bool,
) -> std::io::Result<Option<i32>> {
    use std::process::Stdio;
    use tokio::io::AsyncReadExt;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn()?;
    let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
    let (mut output, mut error) = (vec![0; 64 * 1024], vec![0; 8 * 1024]);
    tokio::pin!(stop);
    while out.is_some() || err.is_some() {
        let (from, count) = tokio::select! {
            count = async { out.as_mut().unwrap().read(&mut output).await }, if out.is_some() => (Wrote::Output, count),
            count = async { err.as_mut().unwrap().read(&mut error).await }, if err.is_some() => (Wrote::Error, count),
            () = &mut stop => {
                child.kill().await?;
                return Ok(None);
            }
        };
        let bytes = match from {
            Wrote::Output => &output,
            Wrote::Error => &error,
        };
        match count {
            Ok(0) | Err(_) if from == Wrote::Output => out = None,
            Ok(0) | Err(_) => err = None,
            Ok(count) => {
                if !wrote(from, &bytes[..count]) {
                    child.kill().await?;
                    return Ok(None);
                }
            }
        }
    }
    // It may close both and go on.
    tokio::select! {
        status = child.wait() => Ok(status?.code()),
        () = &mut stop => {
            child.kill().await?;
            Ok(None)
        }
    }
}

#[cfg(all(test, unix, feature = "desktop"))]
mod tests {
    use super::*;
    use std::future::pending;

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    /// The real shell reads it back: whatever is in a word, it is one word and nothing else.
    #[tokio::test]
    async fn a_shell_reads_the_same_words_back_whatever_is_in_them() {
        let odd = [
            "printf", "%s\n", "a b", "$(id)", "'; id #", "", "`id`", "\\", "a\nb", "*", "ș", "a=b",
        ];
        let line = quoted(&words(&odd)).unwrap();
        let ran = here(&words(&["sh", "-c", &line]), pending()).await.unwrap();
        assert_eq!(
            String::from_utf8(ran.output).unwrap(),
            odd[2..].join("\n") + "\n"
        );
        assert_eq!(quoted(&words(&["pm", "list", "-3"])).unwrap(), "pm list -3");
        assert!(quoted(&words(&["a\0b"])).is_err() && quoted(&[]).is_err());
    }

    #[tokio::test]
    async fn what_went_wrong_is_apart_and_the_code_is_the_programs() {
        let ran = here(
            &words(&["sh", "-c", "echo out; echo no >&2; exit 3"]),
            pending(),
        )
        .await
        .unwrap();
        let whole = Ran {
            code: Some(3),
            output: b"out\n".into(),
            error: "no\n".into(),
            cut: false,
        };
        assert_eq!(ran, whole);
        let missing = here(&words(&["no-such-program-here"]), pending())
            .await
            .unwrap_err();
        assert!(
            missing
                .to_string()
                .starts_with("no-such-program-here could not be started")
        );
    }

    #[tokio::test]
    async fn one_that_writes_for_ever_or_is_stopped_is_ended() {
        let ran = here(&words(&["cat", "/dev/zero"]), pending())
            .await
            .unwrap();
        assert_eq!(
            (ran.code, ran.output.len(), ran.cut),
            (None, MOST_OUTPUT, true)
        );
        let stop = tokio::time::sleep(Duration::from_millis(50));
        let quiet = "exec >&- 2>&-; exec sleep 30";
        let ran = here(&words(&["sh", "-c", quiet]), stop).await.unwrap();
        assert_eq!(ran, Ran::default());
    }
}
