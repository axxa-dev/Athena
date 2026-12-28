//! Athena's own extensions: built for WebAssembly, put together with what belongs to each, and opened once. They are a
//! workspace of their own in `extensions/`, and are made as anybody else's are.
use crate::{run, sentences};
use athena_plugin_api::{
    Answer, Call, Denied, Kind, Screen,
    file::Extension,
    folder,
    manifest::{Manifest, Page},
    wire::{self, Limits, Stopped},
};
use std::{
    fs,
    io::pipe,
    path::{Path, PathBuf},
};

const FOLDER: &str = "extensions";
const SYSTEM: &str = "wasm32-unknown-unknown";
/// Where they are built, apart from the programs of the computer.
const BUILT: &str = "target/extensions-build";
const MADE: &str = "target/extensions";

/// `cargo` in the workspace of the extensions.
pub fn cargo(command: &str, args: &[&str]) -> Result<(), String> {
    let manifest = format!("{FOLDER}/Cargo.toml");
    let first = [command, "--manifest-path", &manifest];
    run("cargo", &[&first, args].concat())
}

/// The folders with an extension in them.
fn each() -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(FOLDER).map_err(|error| format!("{FOLDER}: {error}"))?;
    let folders = entries.flatten().map(|entry| entry.path());
    let mut folders: Vec<_> = folders
        .filter(|path| path.join("extension.toml").exists())
        .collect();
    folders.sort();
    Ok(folders)
}

/// Everything the gate wants of them.
pub fn check() -> Result<(), String> {
    let place = ["--target-dir", BUILT, "--locked"];
    cargo(
        "clippy",
        &[&place[..], &["--all-targets", "--", "-D", "warnings"]].concat(),
    )?;
    cargo("test", &place)?;
    make()
}

/// Builds each, puts it together and opens it.
pub fn make() -> Result<(), String> {
    cargo(
        "build",
        &[
            "--release",
            "--locked",
            "--target",
            SYSTEM,
            "--target-dir",
            BUILT,
        ],
    )?;
    fs::create_dir_all(MADE).map_err(|error| format!("{MADE}: {error}"))?;
    for folder in each()? {
        let name = folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let module = Path::new(BUILT)
            .join(SYSTEM)
            .join("release")
            .join(format!("{name}.wasm"));
        let module = fs::read(&module).map_err(|error| format!("{}: {error}", module.display()))?;
        let file = folder::file_of(&folder, &module)?;
        let extension = Extension::read(&file).map_err(|error| error.to_string())?;
        for page in &extension.manifest.pages {
            open(&file, page).map_err(|why| format!("{name}, page {}: {why}", page.id))?;
        }
        let made = Path::new(MADE).join(format!("{}.wasm", extension.manifest.id));
        fs::write(&made, &file).map_err(|error| format!("{}: {error}", made.display()))?;
        eprintln!("extension: {} ({} kB)", made.display(), file.len() / 1000);
    }
    Ok(())
}

/// Opens a page in the sandbox, for every device it is for, with nothing allowed. It has to show something all the same.
fn open(file: &[u8], page: &Page) -> Result<(), String> {
    let kinds: Vec<Option<Kind>> = match &page.kinds[..] {
        [] => vec![None],
        kinds => kinds.iter().copied().map(Some).collect(),
    };
    for device in kinds {
        let said = |error: std::io::Error| error.to_string();
        let ((from, mut to), (mut back, there)) = (pipe().map_err(said)?, pipe().map_err(said)?);
        let process = std::thread::spawn(move || athena_plugin_runtime::serve(from, there));
        let call = Call::Open {
            page: page.id.clone(),
            device,
            language: "en".into(),
        };
        let json = |value: serde_json::Result<Vec<u8>>| value.map_err(|error| error.to_string());
        wire::send(
            &mut to,
            wire::LOAD,
            &json(serde_json::to_vec(&Limits::default()))?,
            file,
        )
        .map_err(said)?;
        wire::send(&mut to, wire::CALL, &json(serde_json::to_vec(&call))?, &[]).map_err(said)?;
        let (mut shown, mut done) = (None, 0);
        // Once when it is loaded, and once when the page is open.
        while done < 2 {
            let message = wire::receive(&mut back)
                .map_err(said)?
                .ok_or("it ended by itself")?;
            match message.kind {
                wire::DONE => done += 1,
                wire::ASK => {
                    let denied = Answer::Denied(Denied::Right("none".into()));
                    wire::send(
                        &mut to,
                        wire::ANSWER,
                        &json(serde_json::to_vec(&denied))?,
                        &[],
                    )
                    .map_err(said)?;
                }
                wire::SHOW => {
                    let mut screen: Screen =
                        serde_json::from_slice(&message.text).map_err(|error| error.to_string())?;
                    screen.bytes = message.bytes;
                    screen.check()?;
                    shown = Some(screen);
                }
                _ => {
                    let why: Stopped =
                        serde_json::from_slice(&message.text).map_err(|error| error.to_string())?;
                    return Err(why.to_string());
                }
            }
        }
        if shown.is_none_or(|screen| screen.parts.is_empty()) {
            return Err("it shows nothing".into());
        }
        drop(to);
        process
            .join()
            .map_err(|_| "the sandbox broke")?
            .map_err(said)?;
    }
    Ok(())
}

/// Brings the languages of each up to date with its code and its manifest, as `languages` does with those of Athena. Returns
/// what was written, or with `check` what would be.
pub fn languages(check: bool) -> Result<Vec<String>, String> {
    let mut written = Vec::new();
    for folder in each()? {
        // What the library for extensions says to a person is said by each of them.
        let mut found = sentences(&[folder.join("src"), Path::new(FOLDER).join("sdk/src")])?;
        let manifest = folder.join("extension.toml");
        let text = fs::read_to_string(&manifest)
            .map_err(|error| format!("{}: {error}", manifest.display()))?;
        let Manifest {
            name,
            summary,
            licence,
            notice,
            pages,
            rights,
            ..
        } = Manifest::read(&text).map_err(|error| format!("{}: {error}", manifest.display()))?;
        let titles = pages.iter().map(|page| &page.title);
        let reasons = rights.iter().map(|wish| &wish.why);
        let read = [
            &licence.explains,
            &licence.changes,
            &notice.explains,
            &notice.changes,
        ];
        let texts = [&name, &summary].into_iter().chain(read);
        for text in texts.chain(titles).chain(reasons) {
            found.add(text, None, &manifest.display().to_string());
        }
        if !found.wrong.is_empty() {
            return Err(found.wrong.join("\n"));
        }
        let place = folder.join("languages");
        fs::create_dir_all(&place).map_err(|error| format!("{}: {error}", place.display()))?;
        let template = place.join("messages.pot");
        let mut files = vec![(
            template,
            found.template("Gathered from the code by `cargo xtask languages`."),
        )];
        for entry in fs::read_dir(&place)
            .map_err(|error| format!("{}: {error}", place.display()))?
            .flatten()
        {
            let path = entry.path();
            if path.extension().is_some_and(|ending| ending == "po") {
                let text = fs::read_to_string(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                let whole = found
                    .merge(&text)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                files.push((path, whole));
            }
        }
        for (path, text) in files {
            if fs::read_to_string(&path).is_ok_and(|now| now == text) {
                continue;
            }
            if !check {
                fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
            }
            written.push(path.display().to_string());
        }
    }
    Ok(written)
}
