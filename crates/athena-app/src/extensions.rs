//! The extensions of this device: their files, what the person allows each of them, and what each keeps.
//!
//! An extension is one file ([`athena_plugin_api::file`]), `ID.wasm` in the folder `extensions`. What the person allows is
//! allowed to that very file, by its digest, and for one device: another file with the same id begins without any right,
//! whoever made it, and so does another device.
//! Whatever changes here changes the folder itself, which is how another program of the same person sees it.
use athena_api::{Sentence, Words, sentence};
use athena_net::store;
use athena_plugin_api::{
    call::{MOST_KEPT, is_name},
    file::{Extension, MOST_FILE, OwnWords, Refusal},
    manifest::{Grant, is_id},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

mod deeds;
pub mod page;

pub use deeds::{Deed, End};

/// The most things one extension keeps.
const MOST_THINGS: usize = 256;
/// What is allowed, in the state folder. Whatever changes about an extension changes it.
pub const RIGHTS_FILE: &str = "extensions/rights.json";
/// What this device is called among those a right is given for. The others go by their keys, which are longer.
const HERE: &str = "here";

/// What is allowed on each device: how each right is given, by its id.
type Given = BTreeMap<String, BTreeMap<String, Grant>>;

pub struct Extensions {
    folder: PathBuf,
    rights: PathBuf,
    known: Mutex<Known>,
    deeds: deeds::Deeds,
}

/// What was read, and how old the folder was then.
#[derive(Default)]
struct Known {
    at: Option<SystemTime>,
    list: Arc<List>,
}

/// What is installed.
#[derive(Default, Debug)]
pub struct List {
    /// By their names.
    pub extensions: Vec<Arc<Installed>>,
    /// Files that are no extension this Athena can read: what they are called, and why.
    pub broken: Vec<(String, Refusal)>,
}

/// An extension that is installed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Installed {
    pub extension: Extension,
    /// Of its file.
    pub digest: String,
    given: Given,
}

/// Whose rights are taken back.
#[derive(Clone, Copy, Debug)]
pub enum Whose<'a> {
    /// All of this extension, on every device.
    Extension(&'a str),
    /// All that any has on this device, by its key. None is the one this runs on.
    Device(Option<&'a str>),
}

/// A file somebody may want to install.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Offer {
    pub extension: Extension,
    /// Of the file. Whoever agrees to what it says of itself agrees to this.
    pub digest: String,
    /// The one whose place it takes.
    pub instead_of: Option<Arc<Installed>>,
    /// What was looked at is what is installed, whatever becomes of the file it was read from.
    file: Vec<u8>,
}

/// What is allowed to one file.
#[derive(Clone, Serialize, Deserialize)]
struct Allowed {
    file: String,
    #[serde(default)]
    given: Given,
}

impl List {
    pub fn find(&self, id: &str) -> Option<&Arc<Installed>> {
        self.extensions.iter().find(|one| one.id() == id)
    }
}

impl Installed {
    pub fn id(&self) -> &str {
        &self.extension.manifest.id
    }

    /// How the person gave it this right on a device, by its key, or on this one. None when they did not.
    pub fn grant(&self, device: Option<&str>, right: &str) -> Option<Grant> {
        let given = self.given.get(device.unwrap_or(HERE))?;
        given.get(right).copied()
    }

    /// The devices it may do something on, by their keys. None is this one.
    pub fn devices(&self) -> impl Iterator<Item = Option<&str>> {
        let key = |device: &'_ String| device != HERE;
        self.given
            .keys()
            .map(move |device| key(device).then_some(device.as_str()))
    }

    /// What its sentences are said in, for somebody who reads `words`.
    pub fn words(&self, words: Words) -> OwnWords<'_> {
        self.extension.words(words)
    }
}

fn digest(file: &[u8]) -> String {
    blake3::hash(file).to_hex().to_string()
}

fn unkept(error: impl ToString) -> Sentence {
    sentence!("It could not be kept: {reason}", reason = error.to_string())
}

/// All of a file. Of one that is larger than an extension may be only as much as shows that.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MOST_FILE as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

impl Extensions {
    /// Those kept in the state folder `home`.
    pub fn open(home: &Path) -> Self {
        let folder = home.join("extensions");
        Self {
            deeds: deeds::Deeds::of(&folder),
            rights: home.join(RIGHTS_FILE),
            folder,
            known: Mutex::default(),
        }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.wasm"))
    }

    /// What is installed now.
    pub fn list(&self) -> Arc<List> {
        // Read before the files: what changes in between is seen the next time.
        let at = fs::metadata(&self.folder)
            .and_then(|folder| folder.modified())
            .ok();
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        if at.is_none() || known.at != at {
            *known = Known {
                at,
                list: Arc::new(self.look()),
            };
        }
        known.list.clone()
    }

    fn look(&self) -> List {
        let mut list = List::default();
        let allowed = self.allowed();
        for entry in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|name| name.strip_suffix(".wasm"))
                .filter(|id| is_id(id))
            else {
                continue;
            };
            let file = read(&entry.path()).unwrap_or_default();
            match Extension::read(&file) {
                // One that says it is another was not put there by us.
                Ok(extension) if extension.manifest.id == id => {
                    let digest = digest(&file);
                    let given = allowed.get(id).filter(|allowed| allowed.file == digest);
                    let given = given
                        .map(|allowed| allowed.given.clone())
                        .unwrap_or_default();
                    list.extensions.push(Arc::new(Installed {
                        extension,
                        digest,
                        given,
                    }));
                }
                Ok(_) => list.broken.push((id.to_owned(), Refusal::Other)),
                Err(refusal) => list.broken.push((id.to_owned(), refusal)),
            }
        }
        list.extensions
            .sort_by_cached_key(|one| one.extension.manifest.name.to_lowercase());
        list.broken.sort_by(|a, b| a.0.cmp(&b.0));
        list
    }

    /// Looks at a file somebody chose. Nothing is installed by it.
    pub fn offer(&self, file: Vec<u8>) -> Result<Offer, Sentence> {
        let extension = Extension::read(&file)?;
        let instead_of = self.list().find(&extension.manifest.id).cloned();
        Ok(Offer {
            digest: digest(&file),
            extension,
            instead_of,
            file,
        })
    }

    /// The same of the file at `path`.
    pub fn offer_file(&self, path: &Path) -> Result<Offer, Sentence> {
        let file = read(path)
            .map_err(|error| sentence!("The file could not be read: {reason}", reason = error))?;
        self.offer(file)
    }

    /// Installs what was looked at. It may do nothing. `agreed` is the digest of the file whose licence and notice the person
    /// read and agreed to: without it nothing is installed, whoever asks.
    pub fn install(&self, offer: &Offer, agreed: &str) -> Result<(), Sentence> {
        if agreed != offer.digest {
            return Err(sentence!(
                "The licence and the notice of this very file were not agreed to. Read them, and try again."
            ));
        }
        let manifest = &offer.extension.manifest;
        self.change(|allowed| {
            // What another file by this name was allowed goes first: should the rest fail, less is allowed and not more.
            allowed.remove(&manifest.id);
            self.write_allowed(allowed)?;
            store::write(&self.file(&manifest.id), &offer.file)
        })
    }

    /// Gives an extension a right it asks for on a device, by its key, or on this one. With no `grant` it is taken back.
    pub fn allow(
        &self,
        id: &str,
        right: &str,
        device: Option<&str>,
        grant: Option<Grant>,
    ) -> Result<(), Sentence> {
        let list = self.list();
        let one = list.find(id).ok_or_else(|| absent(id))?;
        let manifest = &one.extension.manifest;
        if !manifest.rights.iter().any(|wish| wish.id == right) {
            return Err(sentence!(
                "{name} does not ask for {right}.",
                name = &manifest.name,
                right = right
            ));
        }
        self.change(|allowed| {
            // As it is now, and not as it was when it was looked at: two windows may each give something.
            let kept = allowed.remove(id).filter(|kept| kept.file == one.digest);
            let mut kept = kept.unwrap_or_else(|| Allowed {
                file: one.digest.clone(),
                given: Given::new(),
            });
            let device = device.unwrap_or(HERE).to_owned();
            let given = kept.given.entry(device).or_default();
            match grant {
                Some(grant) => drop(given.insert(right.to_owned(), grant)),
                None => drop(given.remove(right)),
            }
            kept.given.retain(|_, given| !given.is_empty());
            allowed.insert(id.to_owned(), kept);
            self.write_allowed(allowed)
        })
    }

    /// Takes back everything that was given to one extension, or for one device.
    pub fn take_back(&self, whose: Whose<'_>) -> Result<(), Sentence> {
        // Most devices never had any, and a folder is not made to say so.
        if !self.folder.exists() {
            return Ok(());
        }
        self.change(|allowed| {
            match whose {
                Whose::Extension(id) => drop(allowed.remove(id)),
                Whose::Device(key) => {
                    for one in allowed.values_mut() {
                        one.given.remove(key.unwrap_or(HERE));
                    }
                }
            }
            self.write_allowed(allowed)
        })
    }

    /// What the extensions did, the last one first.
    pub fn deeds(&self) -> Vec<Deed> {
        self.deeds.all()
    }

    /// Differs when they did something more.
    pub fn deeds_state(&self) -> Option<(u64, SystemTime)> {
        self.deeds.state()
    }

    /// Lets go of an extension, its rights and everything it kept.
    pub fn remove(&self, id: &str) -> Result<(), Sentence> {
        if !is_id(id) {
            return Err(absent(id));
        }
        self.change(|allowed| {
            let gone = |removed: io::Result<()>| match removed {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
            fs::remove_file(self.file(id))?;
            gone(fs::remove_dir_all(self.kept(id)))?;
            allowed.remove(id);
            self.write_allowed(allowed)
        })
        .map_err(|why| {
            if self.file(id).exists() {
                why
            } else {
                absent(id)
            }
        })
    }

    fn allowed(&self) -> BTreeMap<String, Allowed> {
        let kept = fs::read(&self.rights);
        kept.ok()
            .and_then(|kept| serde_json::from_slice(&kept).ok())
            .unwrap_or_default()
    }

    fn write_allowed(&self, allowed: &BTreeMap<String, Allowed>) -> io::Result<()> {
        store::write(&self.rights, &serde_json::to_vec_pretty(allowed)?)
    }

    /// One change at a time, in any program of this person.
    fn change<T>(
        &self,
        with: impl FnOnce(&mut BTreeMap<String, Allowed>) -> io::Result<T>,
    ) -> Result<T, Sentence> {
        let changed = || {
            let _lock = store::lock(&self.folder.join("lock"))?;
            let done = with(&mut self.allowed());
            // Two changes within one tick of the clock look like one.
            self.known.lock().unwrap_or_else(|e| e.into_inner()).at = None;
            done
        };
        changed().map_err(unkept)
    }

    /// Where an extension keeps something.
    fn kept(&self, id: &str) -> PathBuf {
        self.folder.join("kept").join(id)
    }

    /// What an extension keeps under a name.
    pub fn read_kept(&self, id: &str, name: &str) -> Option<Vec<u8>> {
        (is_id(id) && is_name(name))
            .then(|| fs::read(self.kept(id).join(name)).ok())
            .flatten()
    }

    /// Keeps something for an extension, in place of what it kept under this name. With no bytes it keeps nothing there.
    pub fn write_kept(&self, id: &str, name: &str, bytes: &[u8]) -> Result<(), Sentence> {
        if !is_id(id) || !is_name(name) {
            return Err(sentence!("Nothing can be kept as `{name}`.", name = name));
        }
        let folder = self.kept(id);
        let file = folder.join(name);
        if bytes.is_empty() {
            return match fs::remove_file(file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(unkept(error)),
                _ => Ok(()),
            };
        }
        let others = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name() != name);
        let (count, size) = others.fold((1, bytes.len() as u64), |(count, size), entry| {
            (
                count + 1,
                size + entry.metadata().map_or(0, |about| about.len()),
            )
        });
        if count > MOST_THINGS || size > MOST_KEPT as u64 {
            return Err(sentence!("It keeps as much as an extension may already."));
        }
        store::write(&file, bytes).map_err(unkept)
    }
}

fn absent(id: &str) -> Sentence {
    sentence!("No extension is called {id}.", id = id)
}

#[cfg(all(test, unix, feature = "desktop"))]
mod tests;
