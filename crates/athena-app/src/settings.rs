//! What a person has chosen for how Athena looks and behaves, kept in one small file next to the key and the permissions.
//!
//! One line per setting, `name=value`. A name is lowercase letters, digits, dots, dashes and underscores; a value is any text
//! on one line. A line that is not of this form is ignored when reading and is not written back. A change is written to a
//! temporary file in the same folder, made durable and renamed over the old one, so a stopped process leaves the old file or the new one and
//! never half of either; a write that fails changes nothing, in the file or in memory.
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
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

impl Settings {
    /// The settings kept in `directory`. A missing file is no settings; a file that cannot be read is an error, so that what
    /// could not be read is never written over.
    pub fn open(directory: &Path) -> Result<Self, String> {
        let path = directory.join(FILE);
        let values = match fs::read_to_string(&path) {
            Ok(text) => parse(&text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(format!("could not read the settings: {error}")),
        };
        Ok(Self {
            path,
            values: Mutex::new(values),
        })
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
    pub fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.set_all(&[(name, Some(value))])
    }

    /// Keep several settings in one write, each as its value or (`None`) not at all: choices that belong together are
    /// all kept or none is. Nothing changes if one of them is not a setting or the file cannot be written.
    pub fn set_all(&self, changes: &[(&str, Option<&str>)]) -> Result<(), String> {
        let mut values = self.values();
        let mut next = values.clone();
        for &(name, value) in changes {
            if !valid_name(name) {
                return Err(format!("`{name}` is not a setting's name"));
            }
            match value {
                Some(value) if value.contains(['\n', '\r']) => {
                    return Err("a setting is one line".to_owned());
                }
                Some(value) => next.insert(name.to_owned(), value.to_owned()),
                None => next.remove(name),
            };
        }
        write_atomically(&self.path, &render(&next))
            .map_err(|error| format!("could not save the settings: {error}"))?;
        *values = next;
        Ok(())
    }

    pub fn set_flag(&self, name: &str, on: bool) -> Result<(), String> {
        self.set(name, if on { "on" } else { "off" })
    }
}

/// Write `text` to a new file beside `path`, make sure it is on disk, and move it over `path`: the same way the permissions are
/// saved. A failure leaves `path` as it was and no new file behind.
fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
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
        assert_eq!(names, [FILE], "a temporary file was left behind");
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
