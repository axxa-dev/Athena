//! The computer's own `adb`, driven for the person: connecting it to a tunnel, running a command on the phone, following
//! its log. `adb` is the program named by `ATHENA_ADB`, else the one on the PATH; Athena never replaces it, it only
//! gives it a port that leads to the phone.
use std::{ffi::OsString, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};

/// How long `adb connect` and the checks after it may take.
const CONNECT_TIME: Duration = Duration::from_secs(20);
/// How long the phone's adbd may take to say it trusts this computer, after the tunnel is up.
const READY_TIME: Duration = Duration::from_secs(8);

pub fn program() -> OsString {
    std::env::var_os("ATHENA_ADB")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "adb".into())
}

fn adb() -> Command {
    let mut command = Command::new(program());
    command.stdin(Stdio::null()).kill_on_drop(true);
    command
}

/// What a finished command printed, its standard output and error together in the order they are read, and its code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub text: String,
    /// `None` when it was ended by a signal or by Athena (time up, stopped).
    pub code: Option<i32>,
    /// The output went past the limit and the rest was not kept.
    pub cut: bool,
}

async fn quick(args: &[&str]) -> Result<String, String> {
    let run = adb().args(args).output();
    let output = tokio::time::timeout(CONNECT_TIME, run)
        .await
        .map_err(|_| "adb did not answer in time".to_owned())?
        .map_err(|e| not_found(&e))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(text.trim().to_owned())
}

fn not_found(error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        "adb is not installed here, or not on the PATH (set ATHENA_ADB to its path)".to_owned()
    } else {
        format!("adb could not be started: {error}")
    }
}

/// Connect `adb` to the tunnel at `serial` (`127.0.0.1:port`) and wait until the phone's adbd trusts this computer.
pub async fn connect(serial: &str) -> Result<(), String> {
    let said = quick(&["connect", serial]).await?;
    if !(said.contains("connected to") || said.contains("already connected")) {
        return Err(format!("adb could not connect: {said}"));
    }
    let deadline = tokio::time::Instant::now() + READY_TIME;
    loop {
        let state = quick(&["-s", serial, "get-state"])
            .await
            .unwrap_or_default();
        if state == "device" {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            let _ = quick(&["disconnect", serial]).await;
            return Err(if state.contains("unauthorized") {
                "the phone has not allowed this computer's adb key: allow USB debugging on the phone, then connect again"
                    .to_owned()
            } else {
                format!("adb reached the phone but it is not ready ({state})")
            });
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

pub async fn disconnect(serial: &str) {
    let _ = quick(&["disconnect", serial]).await;
}

/// `line` as `adb` arguments for the phone at `serial`: a line that starts with `adb` is an adb command of its own
/// (`adb install app.apk`), any other is run by the phone's shell as it is written.
pub fn arguments(serial: &str, line: &str) -> Result<Vec<String>, String> {
    let line = line.trim();
    let mut args = vec!["-s".to_owned(), serial.to_owned()];
    match line.strip_prefix("adb") {
        Some(rest) if rest.is_empty() || rest.starts_with(char::is_whitespace) => {
            let words = split(rest)?;
            if words.is_empty() {
                return Err("say what adb should do: adb devices, adb install app.apk…".into());
            }
            if words
                .iter()
                .any(|w| w == "-s" || w == "-t" || w == "-d" || w == "-e")
            {
                return Err("the phone is chosen already: leave out -s, -t, -d and -e".into());
            }
            args.extend(words);
        }
        _ => {
            args.push("shell".to_owned());
            args.push(line.to_owned());
        }
    }
    Ok(args)
}

/// Words as a shell splits them: spaces separate, single and double quotes hold spaces, a backslash keeps the next
/// character.
pub fn split(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') | (None, '\\') => {
                word.push(chars.next().ok_or("a line cannot end with \\")?);
                in_word = true;
            }
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                in_word = true;
            }
            (None, c) if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            (None, c) => {
                word.push(c);
                in_word = true;
            }
        }
    }
    if quote.is_some() {
        return Err("a quote is not closed".into());
    }
    if in_word {
        words.push(word);
    }
    Ok(words)
}

/// Run `adb args`, keeping at most `limit` bytes of what it prints, for at most `time`. `stop` ends it early.
pub async fn run(
    args: &[String],
    limit: usize,
    time: Duration,
    stop: tokio::sync::oneshot::Receiver<()>,
) -> Result<Output, String> {
    let mut child = adb()
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| not_found(&e))?;
    let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
    let mut kept: Vec<u8> = Vec::new();
    let mut cut = false;
    let mut buffer = [0u8; 8192];
    let mut error_buffer = [0u8; 8192];
    let deadline = tokio::time::sleep(time);
    tokio::pin!(deadline, stop);
    let mut ended_by_us = false;
    while out.is_some() || err.is_some() {
        let (from_out, read) = tokio::select! {
            n = async { out.as_mut().unwrap().read(&mut buffer).await }, if out.is_some() => (true, n),
            n = async { err.as_mut().unwrap().read(&mut error_buffer).await }, if err.is_some() => (false, n),
            _ = &mut deadline => { ended_by_us = true; break }
            _ = &mut stop => { ended_by_us = true; break }
        };
        let n = match read {
            Ok(0) | Err(_) => {
                if from_out {
                    out = None;
                } else {
                    err = None;
                }
                continue;
            }
            Ok(n) => n,
        };
        let bytes = if from_out {
            &buffer[..n]
        } else {
            &error_buffer[..n]
        };
        let room = limit.saturating_sub(kept.len());
        if bytes.len() > room {
            kept.extend_from_slice(&bytes[..room]);
            cut = true;
            ended_by_us = true;
            break;
        }
        kept.extend_from_slice(bytes);
    }
    let code = if ended_by_us {
        let _ = child.kill().await;
        None
    } else {
        child.wait().await.ok().and_then(|status| status.code())
    };
    Ok(Output {
        text: String::from_utf8_lossy(&kept).replace('\r', ""),
        code,
        cut,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_shell_command_unless_it_starts_with_adb() {
        assert_eq!(
            arguments("127.0.0.1:5", "ls -l /sdcard").unwrap(),
            ["-s", "127.0.0.1:5", "shell", "ls -l /sdcard"]
        );
        assert_eq!(
            arguments("127.0.0.1:5", "adb install \"my app.apk\"").unwrap(),
            ["-s", "127.0.0.1:5", "install", "my app.apk"]
        );
        // A word that only starts with adb is a shell command.
        assert_eq!(arguments("s", "adbd_status").unwrap()[2], "shell");
        assert!(arguments("s", "adb").is_err());
        assert!(arguments("s", "adb -s other shell").is_err());
    }

    #[test]
    fn words_split_as_a_shell_splits_them() {
        assert_eq!(
            split(r#"a 'b c' "d \" e" f\ g"#).unwrap(),
            ["a", "b c", "d \" e", "f g"]
        );
        assert_eq!(split("  ").unwrap(), Vec::<String>::new());
        assert_eq!(split("''").unwrap(), [""]);
        assert!(split("'open").is_err());
    }
}
