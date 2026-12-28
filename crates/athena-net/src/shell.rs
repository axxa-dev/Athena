//! Commands on a computer over the network ([`ALPN_SHELL`]): what `ssh host command` does, for a device paired with the
//! computer. One stream per command; see `athena_api::shell` for what travels.
//!
//! The computer serves it (feature `shell`, [`serve_connection`]): a caller that holds [`Capability::Shell`] has each command
//! run by the shell of the person signed in there, in their home folder, with nothing on its input. When the caller stops a
//! stream, or its grant ends, the command and everything it started are ended. A device that runs commands there uses
//! [`run`] on a stream of a [`Direct::shell`](crate::tunnel::Direct::shell).
//!
//! A terminal is the same stream with both sides open ([`terminal`]): the computer runs the person's shell on a
//! pseudo-terminal, as `sshd` does for `ssh host`, and hangs it up when the caller ends its side or goes away.
#[cfg(feature = "shell")]
use crate::{Permissions, tunnel};
#[cfg(feature = "shell")]
use athena_api::Capability;
#[allow(unused_imports)]
use athena_api::{
    ALPN_SHELL, frame,
    shell::{
        EXIT, FAILED, INPUT, MAX_RECORD, OUTPUT, RESIZE, Run, Terminal, header, parse_header,
        parse_size, size,
    },
};
use athena_api::{Sentence, sentence};
#[cfg(feature = "shell")]
use iroh::endpoint::{RecvStream, SendStream};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Run `command` on the computer at the other end of `tx`/`rx`, giving what it prints to `output` as it comes. Its exit code
/// when it ended by itself; `None` when `stop` was ready first (the computer then ends it) or the computer did not say.
pub async fn run(
    tx: impl AsyncWrite + Unpin,
    rx: impl AsyncRead + Unpin,
    command: &str,
    output: impl FnMut(&[u8]),
    stop: impl Future<Output = ()>,
) -> Result<Option<i32>, Sentence> {
    run_with_input(tx, rx, command, None, output, stop).await
}

/// What a command reads, piece by piece: an empty piece is the end of it. An error, or the channel closing before the
/// end, ends the command instead, so that it never takes part of its input for all of it.
pub type Input = tokio::sync::mpsc::Receiver<std::io::Result<Vec<u8>>>;

/// [`run`], with `input` on the command's input, as `ssh host command` passes its own.
pub async fn run_with_input(
    mut tx: impl AsyncWrite + Unpin,
    mut rx: impl AsyncRead + Unpin,
    command: &str,
    input: Option<Input>,
    mut output: impl FnMut(&[u8]),
    stop: impl Future<Output = ()>,
) -> Result<Option<i32>, Sentence> {
    let request = Run {
        input: input.is_some(),
        ..Run::command(command)
    };
    ask(&mut tx, request).await?;
    let Some(input) = input else {
        return listen(tx, rx, None, output, stop).await;
    };
    let sent = async {
        send_input(&mut tx, input).await?;
        // What the command still prints is read to its end.
        std::future::pending::<Result<(), Sentence>>().await
    };
    tokio::select! {
        ended = records(&mut rx, &mut output, Some(old_input)) => ended,
        Err(error) = sent => Err(error),
        () = stop => Ok(None),
    }
}

/// Run the program that is the first of `words` with the others, on the computer at the other end of `tx`/`rx`: as [`run`],
/// but no shell reads them.
pub async fn run_program(
    mut tx: impl AsyncWrite + Unpin,
    rx: impl AsyncRead + Unpin,
    words: Vec<String>,
    output: impl FnMut(&[u8]),
    stop: impl Future<Output = ()>,
) -> Result<Option<i32>, Sentence> {
    ask(&mut tx, Run::program(words)).await?;
    listen(tx, rx, Some(old_words), output, stop).await
}

/// Send what is to be run.
async fn ask(tx: &mut (impl AsyncWrite + Unpin), request: Run) -> Result<(), Sentence> {
    let request = request.checked().ok_or(sentence!(
        "that command cannot be sent: it is empty, too long, or holds a NUL"
    ))?;
    let frame = frame::encode(&request)?;
    tx.write_all(&frame).await.map_err(|error| {
        sentence!(
            "the computer closed the connection: {reason}",
            reason = error
        )
    })
}

/// What a command that reads nothing prints, until it ends or `stop` is ready.
async fn listen(
    tx: impl AsyncWrite + Unpin,
    mut rx: impl AsyncRead + Unpin,
    older: Option<fn() -> Sentence>,
    mut output: impl FnMut(&[u8]),
    stop: impl Future<Output = ()>,
) -> Result<Option<i32>, Sentence> {
    // Dropping a QUIC sender finishes its stream. A split local socket stays open until the
    // reader drops too, so the daemon can distinguish a running command from a cancelled one.
    drop(tx);
    tokio::select! {
        ended = records(&mut rx, &mut output, older) => ended,
        () = stop => Ok(None),
    }
}

/// INPUT records for each piece, and the empty one that says the input is whole. The stream is left open after it: a
/// local service relaying it takes its end for the caller leaving. A computer that stops reading (its command ended)
/// is not an error: how the command ended is what counts.
async fn send_input(tx: &mut (impl AsyncWrite + Unpin), mut input: Input) -> Result<(), Sentence> {
    loop {
        let bytes = match input.recv().await {
            Some(Ok(bytes)) => bytes,
            Some(Err(error)) => {
                return Err(sentence!(
                    "the input could not be read: {reason}",
                    reason = error
                ));
            }
            None => return Err(sentence!("the input ended before it was whole")),
        };
        if bytes.is_empty() {
            let _ = tx.write_all(&header(INPUT, 0)).await;
            return Ok(());
        }
        for piece in bytes.chunks(MAX_RECORD) {
            let written = async {
                tx.write_all(&header(INPUT, piece.len())).await?;
                tx.write_all(piece).await
            };
            if written.await.is_err() {
                return Ok(());
            }
        }
    }
}

fn old_terminal() -> Sentence {
    sentence!(
        "its Athena is older than this one and has no terminal: update it there, or give a command to run"
    )
}
fn old_input() -> Sentence {
    sentence!(
        "its Athena is older than this one and passes no input to a command: update it there, or run with -n to send none"
    )
}

fn old_words() -> Sentence {
    sentence!("its Athena is older than this one and cannot run this: update it there")
}

fn protocol_reset(error: &std::io::Error) -> bool {
    matches!(error.get_ref().and_then(|e| e.downcast_ref::<iroh::endpoint::ReadError>()),
        Some(iroh::endpoint::ReadError::Reset(code)) if u64::from(*code) == u64::from(athena_api::close::PROTOCOL))
}

/// Why the way to the computer ended before the command did: what that computer said as it closed it, if it said anything.
fn cut(error: &std::io::Error) -> Sentence {
    use athena_api::close::{BUSY, REFUSED, REVOKED};
    use iroh::endpoint::{ConnectionError::ApplicationClosed, ReadError};
    let read = error.get_ref().and_then(|e| e.downcast_ref::<ReadError>());
    let said = match read {
        Some(ReadError::ConnectionLost(ApplicationClosed(closed))) => u64::from(closed.error_code),
        Some(ReadError::Reset(code)) => u64::from(*code),
        _ => return Sentence::quoted(error),
    };
    match u32::try_from(said) {
        Ok(REVOKED) => sentence!("it does not let this device in any more"),
        Ok(REFUSED) => sentence!("it does not let this device in"),
        Ok(BUSY) => sentence!("it serves as many devices as it can already"),
        _ => Sentence::quoted(error),
    }
}

/// EOF between records is a clean end. A partial header or body never is.
async fn record(rx: &mut (impl AsyncRead + Unpin)) -> std::io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0; 5];
    let n = rx.read(&mut head).await?;
    if n == 0 {
        return Ok(None);
    }
    rx.read_exact(&mut head[n..]).await?;
    let (kind, len) = parse_header(head).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "the computer sent a record larger than allowed",
        )
    })?;
    let mut body = vec![0; len];
    rx.read_exact(&mut body).await?;
    Ok(Some((kind, body)))
}

/// Carry one stream, not the whole shared connection. The local caller disappearing must
/// stop just this command. Preserve protocol resets for clients of pre-terminal hosts.
#[cfg(all(unix, feature = "shell"))]
pub async fn relay(mut local: tokio::net::UnixStream, mut tx: SendStream, mut rx: RecvStream) {
    let (mut input, mut output) = local.split();
    let replies = async {
        loop {
            let (kind, bytes) = match record(&mut rx).await {
                Ok(Some(item)) => item,
                Ok(None) => return,
                Err(error) => {
                    // The one who hears it may be another version, which knows of English alone.
                    let reason = if protocol_reset(&error) {
                        old_terminal().to_string()
                    } else {
                        cut(&error).to_string()
                    };
                    let _ = output.write_all(&header(FAILED, reason.len())).await;
                    let _ = output.write_all(reason.as_bytes()).await;
                    return;
                }
            };
            if output.write_all(&header(kind, bytes.len())).await.is_err()
                || output.write_all(&bytes).await.is_err()
            {
                return;
            }
        }
    };
    tokio::select! {
        _ = tokio::io::copy(&mut input, &mut tx) => {},
        () = replies => {},
    }
}

/// What the computer sends back for a command or a terminal, given to `output` as it comes, until it ends: the exit code,
/// or `None` when the computer did not say.
async fn records(
    rx: &mut (impl AsyncRead + Unpin),
    output: &mut impl FnMut(&[u8]),
    older: Option<fn() -> Sentence>,
) -> Result<Option<i32>, Sentence> {
    let mut code = None;
    loop {
        let (kind, body) = match record(rx).await {
            Ok(Some(item)) => item,
            Ok(None) => return Ok(code),
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(sentence!("the computer ended the command midway"));
            }
            Err(_) if code.is_some() => return Ok(code),
            Err(error) if older.is_some() && protocol_reset(&error) => {
                return Err(older.map_or_else(|| Sentence::quoted(&error), |older| older()));
            }
            Err(error) => {
                return Err(sentence!(
                    "the command was cut off: {reason}",
                    reason = cut(&error)
                ));
            }
        };
        match kind {
            OUTPUT => output(&body),
            EXIT => {
                let bytes: [u8; 4] = body
                    .as_slice()
                    .try_into()
                    .map_err(|_| sentence!("the computer sent an exit code that is not one"))?;
                code = Some(i32::from_be_bytes(bytes));
            }
            FAILED => {
                let reason = String::from_utf8_lossy(&body);
                return Err(sentence!(
                    "the computer could not run it: {reason}",
                    reason = &*reason
                ));
            }
            // A kind this version does not know is passed over, as a newer computer may send more.
            _ => {}
        }
    }
}

pub use athena_api::shell::Keys;

/// A terminal on the computer at the other end of `tx`/`rx`, as `ssh host` gives one: `command` runs on it, or the
/// person's own shell when it is empty. `term` and `size` (rows, columns) are the caller's terminal; `keys` is what is
/// typed there and how its size changes, and what the computer's terminal shows is given to `output` as it comes. Ends
/// when the shell does (its exit code), or when `keys` ends: the computer then hangs the terminal up (`None`).
pub async fn terminal(
    mut tx: impl AsyncWrite + Unpin,
    mut rx: impl AsyncRead + Unpin,
    command: &str,
    term: &str,
    size_now: (u16, u16),
    mut keys: tokio::sync::mpsc::Receiver<Keys>,
    mut output: impl FnMut(&[u8]),
) -> Result<Option<i32>, Sentence> {
    let request = Run {
        terminal: Some(Terminal {
            term: term.to_owned(),
            rows: size_now.0,
            columns: size_now.1,
        }),
        ..Run::command(command)
    }
    .checked()
    .ok_or(sentence!(
        "that terminal cannot be asked for: its kind or its size is not one"
    ))?;
    let frame = frame::encode(&request)?;
    tx.write_all(&frame).await.map_err(|error| {
        sentence!(
            "the computer closed the connection: {reason}",
            reason = error
        )
    })?;
    // Each direction is a loop of its own, run side by side: a record half read is never left for the other.
    let typed = async {
        while let Some(keys) = keys.recv().await {
            let sent = match keys {
                Keys::Typed(bytes) => {
                    let mut sent = Ok(());
                    for chunk in bytes.chunks(MAX_RECORD) {
                        sent = async {
                            tx.write_all(&header(INPUT, chunk.len())).await?;
                            tx.write_all(chunk).await
                        }
                        .await;
                        if sent.is_err() {
                            break;
                        }
                    }
                    sent
                }
                Keys::Resized { rows, columns } => {
                    async {
                        tx.write_all(&header(RESIZE, 4)).await?;
                        tx.write_all(&size(rows, columns)).await
                    }
                    .await
                }
            };
            if sent.is_err() {
                break;
            }
        }
        // Nothing more is typed, or the computer reads no more: ending this side hangs up, and what the computer
        // still says is read to its end.
        let _ = tx.shutdown().await;
        std::future::pending::<()>().await
    };
    tokio::select! {
        ended = records(&mut rx, &mut output, Some(old_terminal)) => ended,
        () = typed => unreachable!("it never ends"),
    }
}

/// Serve one accepted shell connection until the caller leaves or its grant ends; at most as many commands run at once over
/// all callers as `slots` allows.
#[cfg(feature = "shell")]
pub async fn serve_connection(
    connection: iroh::endpoint::Connection,
    permissions: Permissions,
    slots: std::sync::Arc<tokio::sync::Semaphore>,
) {
    tunnel::serve_granted(
        connection,
        permissions,
        Capability::Shell,
        slots,
        |tx, rx, permissions, principal| async move {
            serve_stream(tx, rx, &permissions, &principal).await;
        },
    )
    .await;
}

/// How long the caller has to send its command once the stream is open.
#[cfg(feature = "shell")]
const REQUEST: std::time::Duration = std::time::Duration::from_secs(10);

#[cfg(feature = "shell")]
async fn serve_stream(
    mut tx: SendStream,
    mut rx: RecvStream,
    permissions: &Permissions,
    principal: &athena_core::Principal,
) {
    let read = async {
        let mut head = [0u8; 4];
        rx.read_exact(&mut head).await.ok()?;
        let mut body = vec![0u8; frame::body_len(head).ok()?];
        rx.read_exact(&mut body).await.ok()?;
        frame::decode::<Run>(&body).ok()?.checked()
    };
    let Ok(Some(request)) = tokio::time::timeout(REQUEST, read).await else {
        let _ = tx.reset(athena_api::close::PROTOCOL.into());
        return;
    };
    // Asked again at the last moment before anything runs: a revoke that came after the stream was accepted runs nothing.
    if !permissions.check(principal, Capability::Shell).is_allowed() {
        let _ = tx.reset(athena_api::close::REVOKED.into());
        return;
    }
    if let Some(terminal) = request.terminal.clone() {
        tracing::info!(caller = %principal, "opening a terminal for a paired device");
        return serve_terminal(tx, rx, &request.command, terminal).await;
    }
    tracing::info!(caller = %principal, "running a command for a paired device");
    let mut child = match incidents::as_before(|| command(&request).spawn()) {
        Ok(child) => child,
        Err(error) => return fail(&mut tx, &error.to_string()).await,
    };
    let group = child.id();
    let stdin = child.stdin.take();
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        end_group(group);
        return;
    };
    // The caller stops the stream (or leaves) to end the command: everything it started ends with it.
    let stopped = tx.stopped();
    let ran = async {
        relay_output(&mut tx, stdout, stderr).await?;
        let status = child.wait().await?;
        let code = exit_code(status);
        tx.write_all(&header(EXIT, 4)).await?;
        tx.write_all(&code.to_be_bytes()).await?;
        tx.finish()?;
        Ok::<_, std::io::Error>(())
    };
    let stopped = async {
        let _ = stopped.await;
    };
    let cut_off = async {
        if let Some(stdin) = stdin
            && !feed(&mut rx, stdin).await
        {
            return;
        }
        std::future::pending::<()>().await
    };
    tokio::select! {
        result = ran => {
            if result.is_err() {
                end_group(group);
            }
        }
        () = stopped => end_group(group),
        () = cut_off => end_group(group),
    }
}

/// Give the command what the caller sends as its input, until the empty record that ends it: then its input closes.
/// `false` when the caller's side ended without that record, and so what arrived is not all there was.
#[cfg(feature = "shell")]
async fn feed(rx: &mut RecvStream, stdin: tokio::process::ChildStdin) -> bool {
    use tokio::io::AsyncWriteExt;
    // A command that reads no more (`head -c1`) keeps running; the rest is read and let go.
    let mut stdin = Some(stdin);
    loop {
        let mut head = [0u8; 5];
        if rx.read_exact(&mut head).await.is_err() {
            return false;
        }
        let Some((kind, length)) = parse_header(head) else {
            return false;
        };
        let mut body = vec![0u8; length];
        if rx.read_exact(&mut body).await.is_err() {
            return false;
        }
        if kind != INPUT {
            continue;
        }
        if body.is_empty() {
            return true;
        }
        if let Some(open) = &mut stdin
            && open.write_all(&body).await.is_err()
        {
            stdin = None;
        }
    }
}

/// Say why nothing runs, and end the stream.
#[cfg(feature = "shell")]
async fn fail(tx: &mut SendStream, words: &str) {
    let _ = tx.write_all(&header(FAILED, words.len())).await;
    let _ = tx.write_all(words.as_bytes()).await;
    let _ = tx.finish();
}

/// How long what a shell still had to show is waited for once it ended: something it left running may keep the terminal
/// open for good.
#[cfg(all(feature = "shell", unix))]
const LAST_WORDS: std::time::Duration = std::time::Duration::from_millis(300);
/// How long a shell has to end once its terminal was hung up, before it is ended.
#[cfg(all(feature = "shell", unix))]
const HANG_UP: std::time::Duration = std::time::Duration::from_secs(2);

/// A terminal for the caller: `line` (none: the person's own shell, as when they sign in) on a pseudo-terminal of the
/// caller's kind and size, until the shell ends or the caller hangs up.
#[cfg(all(feature = "shell", unix))]
async fn serve_terminal(mut tx: SendStream, mut rx: RecvStream, line: &str, terminal: Terminal) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let opened = (|| {
        let (pty, pts) = pty_process::open()?;
        pty.resize(pty_process::Size::new(terminal.rows, terminal.columns))?;
        let shell = terminal_command(line, &terminal.term);
        let child = incidents::as_before(|| shell.spawn(pts))?;
        Ok::<_, pty_process::Error>((pty, child))
    })();
    let (pty, mut child) = match opened {
        Ok(opened) => opened,
        Err(error) => return fail(&mut tx, &error.to_string()).await,
    };
    let group = child.id();
    let (mut screen, mut keyboard) = pty.into_split();
    let stopped = tx.stopped();
    enum Ended {
        /// The shell ended, and said how.
        Shell(Option<std::process::ExitStatus>),
        /// Every process on the terminal ended, or the caller reads no more.
        Closed,
        /// The caller ended its side or went away.
        HungUp,
    }
    let ended = {
        // What the terminal shows, to the caller.
        let shown = async {
            let mut buffer = vec![0u8; 16 * 1024];
            loop {
                match screen.read(&mut buffer).await {
                    // The last process on the terminal ended: Linux says so with an error, others with an end.
                    Ok(0) | Err(_) => return,
                    Ok(count) => {
                        let sent = async {
                            tx.write_all(&header(OUTPUT, count)).await?;
                            tx.write_all(&buffer[..count]).await
                        };
                        if sent.await.is_err() {
                            return;
                        }
                    }
                }
            }
        };
        // What the caller types, and how large its window is, to the terminal.
        let typed = async {
            loop {
                let mut head = [0u8; 5];
                if rx.read_exact(&mut head).await.is_err() {
                    return;
                }
                let Some((kind, length)) = parse_header(head) else {
                    return;
                };
                let mut body = vec![0u8; length];
                if rx.read_exact(&mut body).await.is_err() {
                    return;
                }
                match kind {
                    INPUT => {
                        if keyboard.write_all(&body).await.is_err() {
                            return;
                        }
                    }
                    RESIZE => {
                        if let Some((rows, columns)) = parse_size(&body) {
                            let _ = keyboard.resize(pty_process::Size::new(rows, columns));
                        }
                    }
                    // A kind this version does not know is passed over, as a newer caller may send more.
                    _ => {}
                }
            }
        };
        tokio::pin!(shown);
        tokio::select! {
            status = child.wait() => {
                let _ = tokio::time::timeout(LAST_WORDS, &mut shown).await;
                Ended::Shell(status.ok())
            }
            () = &mut shown => Ended::Closed,
            () = typed => Ended::HungUp,
            _ = stopped => Ended::HungUp,
        }
    };
    // Closing this side of the terminal hangs it up: what still runs on it is told, as when a window is closed.
    drop((screen, keyboard));
    let hung_up = matches!(ended, Ended::HungUp);
    let status = match ended {
        Ended::Shell(status) => status,
        Ended::Closed | Ended::HungUp => {
            match tokio::time::timeout(HANG_UP, child.wait()).await {
                // A caller that hung up is told nothing of how: it was its own doing.
                Ok(status) => status.ok().filter(|_| !hung_up),
                Err(_) => {
                    end_group(group);
                    None
                }
            }
        }
    };
    if let Some(status) = status {
        let code = exit_code(status);
        let _ = tx.write_all(&header(EXIT, 4)).await;
        let _ = tx.write_all(&code.to_be_bytes()).await;
    }
    let _ = tx.finish();
}

/// No pseudo-terminal is made on this system yet.
#[cfg(all(feature = "shell", not(unix)))]
async fn serve_terminal(mut tx: SendStream, _rx: RecvStream, _line: &str, _terminal: Terminal) {
    fail(
        &mut tx,
        "this computer's system gives no terminal yet: give a command to run",
    )
    .await;
}

/// The person's shell on a terminal of the kind `term`: `line` run by it, or, with none, the shell itself as when they
/// sign in (it reads their profile), in their home folder.
#[cfg(all(feature = "shell", unix))]
pub fn terminal_command(line: &str, term: &str) -> pty_process::Command {
    let shell = std::env::var_os("SHELL")
        .filter(|shell| std::path::Path::new(shell).is_absolute())
        .unwrap_or_else(|| "/bin/sh".into());
    let mut command = pty_process::Command::new(shell);
    command = if line.trim().is_empty() {
        command.arg("-l")
    } else {
        command.arg("-c").arg(line)
    };
    if let Some(home) = std::env::var_os("HOME") {
        command = command.current_dir(home);
    }
    command.env("TERM", term).kill_on_drop(true)
}

/// Copy the command's output and error into records as they come, until both end.
#[cfg(feature = "shell")]
async fn relay_output(
    tx: &mut SendStream,
    mut stdout: tokio::process::ChildStdout,
    mut stderr: tokio::process::ChildStderr,
) -> std::io::Result<()> {
    use tokio::io::AsyncReadExt;
    let (mut out_buffer, mut err_buffer) = (vec![0u8; 16 * 1024], vec![0u8; 16 * 1024]);
    let (mut out_open, mut err_open) = (true, true);
    while out_open || err_open {
        let (count, from_out) = tokio::select! {
            read = stdout.read(&mut out_buffer), if out_open => (read?, true),
            read = stderr.read(&mut err_buffer), if err_open => (read?, false),
        };
        if count == 0 {
            if from_out {
                out_open = false;
            } else {
                err_open = false;
            }
            continue;
        }
        let bytes = if from_out {
            &out_buffer[..count]
        } else {
            &err_buffer[..count]
        };
        tx.write_all(&header(OUTPUT, count)).await?;
        tx.write_all(bytes).await?;
    }
    Ok(())
}

/// The command as the person signed in here would run it: their shell, or the program that is named, in their home folder,
/// with the caller's input or nothing on its own, in a process group of its own so that ending it ends what it started.
#[cfg(feature = "shell")]
fn command(run: &Run) -> tokio::process::Command {
    use std::process::Stdio;
    let mut command = match run.words.split_first() {
        Some((program, words)) => {
            let mut command = tokio::process::Command::new(program);
            command.args(words);
            command
        }
        None => shell(&run.command),
    };
    #[cfg(unix)]
    command.process_group(0);
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        command.current_dir(home);
    }
    command
        .stdin(if run.input {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

/// The person's shell with a line to run.
#[cfg(feature = "shell")]
fn shell(line: &str) -> tokio::process::Command {
    #[cfg(unix)]
    {
        let shell = std::env::var_os("SHELL")
            .filter(|shell| std::path::Path::new(shell).is_absolute())
            .unwrap_or_else(|| "/bin/sh".into());
        let mut command = tokio::process::Command::new(shell);
        command.arg("-c").arg(line);
        command
    }
    #[cfg(windows)]
    {
        let mut command = tokio::process::Command::new("cmd");
        command.arg("/C").arg(line);
        command
    }
}

/// The code a caller is told: the exit code, or 128 and the signal that ended the command, as a shell says it.
#[cfg(feature = "shell")]
fn exit_code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(-1)
}

/// End the command's process group: the command and everything it started.
#[cfg(feature = "shell")]
fn end_group(group: Option<u32>) {
    #[cfg(unix)]
    if let Some(pid) = group.and_then(|pid| rustix::process::Pid::from_raw(pid as i32)) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    #[cfg(not(unix))]
    let _ = group;
}

#[cfg(all(test, unix, feature = "shell"))]
mod tests {
    use super::*;

    #[test]
    fn a_signal_reads_as_a_shell_says_it() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(exit_code(std::process::ExitStatus::from_raw(3 << 8)), 3);
        assert_eq!(exit_code(std::process::ExitStatus::from_raw(9)), 137);
    }
}
