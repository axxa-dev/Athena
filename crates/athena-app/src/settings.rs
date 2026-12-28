//! What a person has chosen for how Athena looks and behaves, kept in one small file next to the key and the permissions.
//!
//! One line per setting, `name=value`. A name is lowercase letters, digits, dots, dashes and underscores; a value is any text
//! on one line. A line that is not of this form is ignored when reading and is not written back. A change is written to a
//! temporary file in the same folder, made durable and renamed over the old one, so a stopped process leaves the old file or the new one and
//! never half of either; a write that fails changes nothing, in the file or in memory.
use athena_api::{Sentence, sentence};
use athena_net::store;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// The name of the file in the state folder.
pub const FILE: &str = "settings";

pub struct Settings {
    path: PathBuf,
    values: Mutex<BTreeMap<String, String>>,
}

/// Whether `name` may be a setting's name.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
        })
}

fn parse(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (name, value) = line.split_once('=')?;
            valid_name(name).then(|| (name.to_owned(), value.to_owned()))
        })
        .collect()
}

fn render(values: &BTreeMap<String, String>) -> String {
    values
        .iter()
        .map(|(name, value)| format!("{name}={value}\n"))
        .collect()
}

/// What the file at `path` holds; nothing when there is none.
fn stored(path: &Path) -> Result<BTreeMap<String, String>, Sentence> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(parse(&text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(sentence!(
            "could not read the settings: {reason}",
            reason = error
        )),
    }
}

impl Settings {
    /// The settings kept in `directory`. A missing file is no settings; a file that cannot be read is an error, so that what
    /// could not be read is never written over.
    pub fn open(directory: &Path) -> Result<Self, Sentence> {
        let path = directory.join(FILE);
        let values = Mutex::new(stored(&path)?);
        Ok(Self { path, values })
    }

    /// Reads again what another program of this person has changed.
    pub fn look(&self) -> Result<(), Sentence> {
        let mut values = self.values();
        *values = stored(&self.path)?;
        Ok(())
    }

    fn values(&self) -> MutexGuard<'_, BTreeMap<String, String>> {
        self.values.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, name: &str) -> Option<String> {
        self.values().get(name).cloned()
    }

    /// `name` as a yes or no, `default` when it is not set or is not one of the two.
    pub fn flag(&self, name: &str, default: bool) -> bool {
        match self.get(name).as_deref() {
            Some("on") => true,
            Some("off") => false,
            _ => default,
        }
    }

    /// Keep `value` under `name`. Nothing changes if it cannot be written.
    pub fn set(&self, name: &str, value: &str) -> Result<(), Sentence> {
        self.set_all(&[(name, Some(value))])
    }

    /// Keep several settings in one write, each as its value or (`None`) not at all: choices that belong together are
    /// all kept or none is. Nothing changes if one of them is not a setting or the file cannot be written.
    pub fn set_all(&self, changes: &[(&str, Option<&str>)]) -> Result<(), Sentence> {
        let unsaved = |error| sentence!("could not save the settings: {reason}", reason = error);
        let mut values = self.values();
        // From what is stored, not from what this program last read: the command line may have changed another one since.
        let _lock = store::lock(&self.path.with_extension("lock")).map_err(unsaved)?;
        let mut next = stored(&self.path)?;
        for &(name, value) in changes {
            if !valid_name(name) {
                return Err(sentence!(
                    "`{name}` is not a setting's name",
                    name = name.to_string()
                ));
            }
            match value {
                Some(value) if value.contains(['\n', '\r']) => {
                    return Err(sentence!("a setting is one line"));
                }
                Some(value) => next.insert(name.to_owned(), value.to_owned()),
                None => next.remove(name),
            };
        }
        store::write(&self.path, render(&next).as_bytes()).map_err(unsaved)?;
        *values = next;
        Ok(())
    }

    pub fn set_flag(&self, name: &str, on: bool) -> Result<(), Sentence> {
        self.set(name, if on { "on" } else { "off" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn what_was_kept_is_there_after_the_file_is_opened_again() {
        let dir = folder();
        let settings = Settings::open(dir.path()).unwrap();
        assert_eq!(settings.get("appearance"), None);
        settings.set("appearance", "black").unwrap();
        settings.set_flag("boot.start", true).unwrap();
        let again = Settings::open(dir.path()).unwrap();
        assert_eq!(again.get("appearance").as_deref(), Some("black"));
        assert!(again.flag("boot.start", false));
        assert!(!again.flag("never-set", false));
        assert!(again.flag("never-set", true));
    }

    #[test]
    fn a_value_that_is_not_a_yes_or_a_no_is_the_default() {
        let dir = folder();
        let settings = Settings::open(dir.path()).unwrap();
        settings.set("x", "maybe").unwrap();
        assert!(settings.flag("x", true));
        assert!(!settings.flag("x", false));
    }

    #[test]
    fn lines_that_are_not_settings_are_ignored_and_not_written_back() {
        let dir = folder();
        fs::write(
            dir.path().join(FILE),
            "appearance=paper\nnot a setting\nBad Name=1\n=empty\naccent=sky\n",
        )
        .unwrap();
        let settings = Settings::open(dir.path()).unwrap();
        assert_eq!(settings.get("appearance").as_deref(), Some("paper"));
        assert_eq!(settings.get("accent").as_deref(), Some("sky"));
        settings.set("extra", "1").unwrap();
        let text = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert_eq!(text, "accent=sky\nappearance=paper\nextra=1\n");
    }

    #[test]
    fn a_name_or_a_value_that_cannot_be_kept_is_refused_and_changes_nothing() {
        let dir = folder();
        let settings = Settings::open(dir.path()).unwrap();
        settings.set("a", "1").unwrap();
        assert!(settings.set("Bad", "1").is_err());
        assert!(settings.set("", "1").is_err());
        assert!(settings.set("b", "two\nlines").is_err());
        assert_eq!(settings.get("b"), None);
        assert_eq!(settings.get("a").as_deref(), Some("1"));
    }

    #[test]
    fn a_failed_write_changes_nothing_in_memory_and_leaves_no_file_behind() {
        let dir = folder();
        // The place of the file is a folder, so the new file cannot be moved there.
        fs::create_dir(dir.path().join(FILE)).unwrap();
        let broken = Settings {
            path: dir.path().join(FILE),
            values: Mutex::new(BTreeMap::from([("a".to_owned(), "1".to_owned())])),
        };
        assert!(broken.set("a", "2").is_err());
        assert_eq!(broken.get("a").as_deref(), Some("1"));
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let left = names.iter().any(|name| name.starts_with(".tmp"));
        assert!(!left, "a temporary file was left behind");
    }

    #[test]
    fn what_another_program_changed_stays_and_is_seen_when_looked_for() {
        let dir = folder();
        let open = || Settings::open(dir.path()).unwrap();
        let (service, command) = (open(), open());
        command.set("reports.capture", "on").unwrap();
        assert_eq!(service.get("reports.capture"), None);
        // Not told yet, a change made here must not take away what was chosen there.
        service.set("accent", "sky").unwrap();
        assert_eq!(open().get("reports.capture").as_deref(), Some("on"));
        command.set("accent", "mint").unwrap();
        service.look().unwrap();
        assert_eq!(service.get("accent").as_deref(), Some("mint"));
    }

    #[test]
    fn settings_kept_together_are_all_kept_or_none_is() {
        let dir = folder();
        let settings = Settings::open(dir.path()).unwrap();
        settings.set("a", "1").unwrap();
        settings
            .set_all(&[("a", None), ("b", Some("2")), ("c", Some("3"))])
            .unwrap();
        let again = Settings::open(dir.path()).unwrap();
        assert_eq!(again.get("a"), None);
        assert_eq!(again.get("b").as_deref(), Some("2"));
        assert_eq!(again.get("c").as_deref(), Some("3"));
        // One that is not a setting: nothing of the rest is kept, in memory or in the file.
        assert!(
            settings
                .set_all(&[("b", Some("9")), ("c", Some("two\nlines"))])
                .is_err()
        );
        assert!(
            settings
                .set_all(&[("b", None), ("Not A Name", None)])
                .is_err()
        );
        assert_eq!(settings.get("b").as_deref(), Some("2"));
        assert_eq!(
            Settings::open(dir.path()).unwrap().get("b").as_deref(),
            Some("2")
        );
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_an_error_and_changes_nothing() {
        let dir = folder();
        let blocked = dir.path().join("file");
        fs::write(&blocked, "").unwrap();
        let broken = Settings {
            path: blocked.join("inside").join(FILE),
            values: Mutex::new(BTreeMap::new()),
        };
        assert!(broken.set("a", "1").is_err());
        assert_eq!(broken.get("a"), None);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_and_is_not_replaced() {
        let dir = folder();
        // A folder where the file should be: reading it fails, and it must not be written over.
        fs::create_dir(dir.path().join(FILE)).unwrap();
        assert!(Settings::open(dir.path()).is_err());
        assert!(dir.path().join(FILE).is_dir());
    }
}
