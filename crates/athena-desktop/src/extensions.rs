//! What an extension needs of a computer: a process of its own, the devices the service reaches, and the person's files.
//!
//! The window runs the extensions, not the service: a page of one lives as long as somebody looks at it. The service only
//! runs programs on the devices for it, each on a connection of its own, so that closing the page ends them.
use crate::ipc::{self, Answer, Call, Snapshot};
use athena_api::{Sentence, Words, sentence};
use athena_app::{
    extensions::{
        self,
        page::{Hands, Process, Stop},
    },
    languages::Shown,
    paths::UnixStream,
    program::{self, Ran},
};
use athena_plugin_api::Kind;
use athena_view::extensions::{Chosen, Place, Unsaved};
use std::{
    io,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, Mutex, RwLock},
};
use tokio::{runtime::Handle, sync::watch};

pub(crate) struct Computer {
    pub home: PathBuf,
    pub runtime: Handle,
    /// What the window is written in.
    pub words: Arc<RwLock<(Shown, Words)>>,
    /// What the window shows of the service.
    pub snapshot: Arc<RwLock<Snapshot>>,
    pub changes: watch::Sender<u64>,
}

/// `athena-wasm-host`, beside this program, with nothing of the person's in its surroundings.
fn sandbox() -> io::Result<Command> {
    let name = format!("athena-wasm-host{}", std::env::consts::EXE_SUFFIX);
    let mut command = Command::new(std::env::current_exe()?.with_file_name(name));
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.env_clear().current_dir("/").process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A program of the console would show one.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(command)
}

/// The process `command` starts, spoken with over its standard input and output.
fn process(mut command: Command) -> io::Result<Process> {
    let mut child = command.spawn()?;
    let (Some(to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::ErrorKind::BrokenPipe.into());
    };
    let child = Mutex::new(child);
    Ok(Process {
        from: Box::new(io::BufReader::new(from)),
        to: Box::new(to),
        end: Box::new(move || {
            let mut child = child.lock().unwrap_or_else(|e| e.into_inner());
            let _ = child.kill();
            let _ = child.wait();
        }),
    })
}

impl Computer {
    /// Has the service run a program on one of its devices.
    fn ask(&self, key: &str, words: Vec<String>, stop: Stop) -> Result<Ran, Sentence> {
        let lost = |error: io::Error| {
            sentence!(
                "Athena's background service did not answer: {reason}",
                reason = error
            )
        };
        let mut stream = UnixStream::connect(ipc::socket(&self.home)).map_err(lost)?;
        let line = stream.try_clone().map_err(lost)?;
        // The service ends the program when its connection is closed.
        let hangs_up = self.runtime.spawn(async move {
            stop.stopped().await;
            let _ = line.shutdown(std::net::Shutdown::Both);
        });
        let answer = ipc::write_frame(&mut stream, &Call::Program(key.to_owned(), words))
            .and_then(|()| ipc::read_frame::<Answer>(&mut stream));
        hangs_up.abort();
        let ran: ipc::Ran =
            serde_json::from_value(answer.map_err(lost)??).map_err(Sentence::quoted)?;
        ran.try_into()
    }
}

impl Hands for Computer {
    fn start(&self) -> io::Result<Process> {
        process(sandbox()?)
    }

    fn run(&self, device: Option<&str>, words: Vec<String>, stop: Stop) -> Result<Ran, Sentence> {
        match device {
            None => self.runtime.block_on(program::here(&words, stop.stopped())),
            Some(key) => self.ask(key, words, stop),
        }
    }

    fn words(&self) -> Words {
        self.words.read().unwrap_or_else(|e| e.into_inner()).1
    }

    fn changed(&self) {
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }
}

impl Place for Computer {
    const HERE: Kind = Kind::Computer;

    fn known(&self, key: &str) -> Option<(Kind, String)> {
        let snapshot = self.snapshot.read().unwrap_or_else(|e| e.into_inner());
        let device = snapshot.phones.iter().find(|phone| phone.key == key)?;
        let kind = match device.computer {
            true => Kind::Computer,
            false => Kind::Phone,
        };
        Some((kind, device.name.clone()))
    }

    fn choose(&self, then: Chosen) {
        let words = self.words();
        self.runtime.spawn(async move {
            let chosen = rfd::AsyncFileDialog::new()
                .set_title(sentence!("Choose an extension").said_in(words))
                .add_filter(sentence!("Extensions of Athena").said_in(words), &["wasm"])
                .pick_file()
                .await;
            if let Some(file) = chosen {
                let path = file.path().to_owned();
                let read = tokio::task::spawn_blocking(move || extensions::read(&path)).await;
                let read = read.map_err(io::Error::from).flatten();
                then(read.map_err(|error| {
                    sentence!("The file could not be read: {reason}", reason = error)
                }));
            }
        });
    }

    fn save(&self, name: &str, file: Vec<u8>, otherwise: Unsaved) {
        let (words, name) = (self.words(), name.to_owned());
        self.runtime.spawn(async move {
            let place = rfd::AsyncFileDialog::new()
                .set_title(sentence!("Save the file").said_in(words))
                .set_file_name(name)
                .save_file()
                .await;
            if let Some(place) = place
                && let Err(error) = tokio::fs::write(place.path(), file).await
            {
                otherwise(sentence!(
                    "The file was not saved: {reason}",
                    reason = error
                ));
            }
        });
    }
}
