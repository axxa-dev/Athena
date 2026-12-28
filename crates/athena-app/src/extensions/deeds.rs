//! What the extensions did: each command one of them had run on a device, and each the person refused, as it was. The person
//! reads it on the page Permissions. It says so of one that is gone, too.
use athena_net::store;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// How large the file grows before its older half goes.
const MOST: u64 = 256 * 1024;
/// The most letters of a command that are kept.
const MOST_COMMAND: usize = 400;

/// Something an extension did.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Deed {
    /// Seconds since 1970.
    pub at: u64,
    /// Whose, by its id.
    pub extension: String,
    /// What the extension was called.
    pub name: String,
    /// The device by its key. None is this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// What the device was called, unless it is this one.
    pub on: String,
    pub command: String,
    pub end: End,
}

/// What came of it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// It ended with this code, or without one: it was ended, or the device does not say.
    Ran(Option<i32>),
    /// The device did not run it, or could not be reached.
    Failed,
    /// The person said no.
    Refused,
}

/// The file they are kept in, a line each.
pub(super) struct Deeds(PathBuf);

impl Deeds {
    /// In a folder of its own: what changes in the one of the extensions has all of them read again.
    pub fn of(folder: &Path) -> Self {
        Self(folder.join("did").join("commands.jsonl"))
    }

    /// Adds one, now.
    pub fn add(&self, mut deed: Deed) -> io::Result<()> {
        deed.at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        if let Some((cut, _)) = deed.command.char_indices().nth(MOST_COMMAND) {
            deed.command.truncate(cut);
            deed.command.push('…');
        }
        let mut line = serde_json::to_vec(&deed)?;
        line.push(b'\n');
        let _lock = store::lock(&self.0.with_extension("lock"))?;
        let mut kept = self.read();
        if kept.len() as u64 + line.len() as u64 <= MOST && !kept.is_empty() {
            let mut file = File::options().append(true).open(&self.0)?;
            // One that was cut short by a full disk or a loss of power ends here, and takes only itself along.
            if kept.last() != Some(&b'\n') {
                file.write_all(b"\n")?;
            }
            return file.write_all(&line);
        }
        let half = kept.len().saturating_sub(MOST as usize / 2);
        let whole = match half {
            0 => 0,
            half => kept[half..]
                .iter()
                .position(|&b| b == b'\n')
                .map_or(kept.len(), |end| half + end + 1),
        };
        kept.drain(..whole);
        kept.extend(line);
        store::write(&self.0, &kept)
    }

    /// The last of the file. It is never larger than this, whoever wrote it.
    fn read(&self) -> Vec<u8> {
        let mut kept = Vec::new();
        let read = File::open(&self.0).and_then(|mut file| {
            let size = file.metadata()?.len();
            file.seek(SeekFrom::Start(size.saturating_sub(MOST)))?;
            file.take(MOST).read_to_end(&mut kept)
        });
        // One that cannot be read has nothing to say.
        read.map(|_| kept).unwrap_or_default()
    }

    /// All that is kept, the last one first.
    pub fn all(&self) -> Vec<Deed> {
        let kept = self.read();
        let lines = kept.rsplit(|&b| b == b'\n');
        lines
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect()
    }

    /// Differs when another one was added.
    pub fn state(&self) -> Option<(u64, SystemTime)> {
        let about = fs::metadata(&self.0).ok()?;
        Some((about.len(), about.modified().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deed(command: &str) -> Deed {
        Deed {
            at: 0,
            extension: "com.example.trial".into(),
            name: "Trial".into(),
            device: None,
            on: "here".into(),
            command: command.into(),
            end: End::Ran(Some(0)),
        }
    }

    #[test]
    fn the_last_ones_are_kept_and_the_file_stays_small() {
        let home = tempfile::tempdir().unwrap();
        let deeds = Deeds::of(home.path());
        assert!(deeds.all().is_empty() && deeds.state().is_none());
        for number in 0..2000 {
            deeds.add(deed(&format!("sleep {number}"))).unwrap();
        }
        let all = deeds.all();
        assert_eq!(all[0].command, "sleep 1999");
        assert!(all[0].at > 1_700_000_000);
        assert!(all.len() > 500 && deeds.state().unwrap().0 <= MOST);
        // Each follows the one before it: none is half there, none is there twice.
        for (one, next) in all.iter().zip(&all[1..]) {
            let number = |deed: &Deed| deed.command[6..].parse::<u32>().unwrap();
            assert_eq!(number(one), number(next) + 1);
        }
    }

    #[test]
    fn a_line_that_was_cut_short_takes_only_itself_along() {
        let home = tempfile::tempdir().unwrap();
        let deeds = Deeds::of(home.path());
        deeds.add(deed("first")).unwrap();
        File::options()
            .append(true)
            .open(&deeds.0)
            .unwrap()
            .write_all(b"{\"at\":1,\"ext")
            .unwrap();
        deeds.add(deed(&"ă".repeat(1000))).unwrap();
        let all = deeds.all();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].command.chars().count(), MOST_COMMAND + 1);
        assert_eq!(all[1].command, "first");
    }
}
