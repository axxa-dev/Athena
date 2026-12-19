//! What the apps on this device did through the privileged service, and what went wrong for them: the Activity page's list and
//! the problems the Diagnostics page shows. The privileged process tells the app (see `IAthenaManager.report`); nothing here
//! asks anyone anything.
//!
//! Bounded: the newest [`KEPT`] events, the same event in a row counted rather than repeated. Kept in a file of the private
//! folder, so that a restart of the app (which Android does often) does not empty the list. Nothing in it leaves the device.
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// How many events are kept.
pub const KEPT: usize = 500;
/// The same event again within this many seconds is counted on the one before.
const SAME_WITHIN: u64 = 120;

/// What kind of thing happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It attached through one of the APIs (the detail names which).
    Attach,
    /// It asked for the permission.
    Ask,
    /// It ran a command. Neither the command nor its arguments belong in the event history.
    Run,
    /// It called a system service through the process (the detail names the service and the call).
    Call,
    /// It started one of its user services.
    Service,
    /// It granted or revoked a runtime permission of an app.
    Permission,
    /// An operation was blocked by policy. It is not a person's answer.
    Blocked,
    /// Only the permission UI, never an access check, emits these decisions.
    Granted,
    DeniedByUser,
    /// It asked for something the process does not offer: an API mismatch.
    Unsupported,
    /// Something failed for it.
    Error,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Attach => "attach",
            Kind::Ask => "ask",
            Kind::Run => "run",
            Kind::Call => "call",
            Kind::Service => "service",
            Kind::Permission => "permission",
            Kind::Blocked => "blocked",
            Kind::Granted => "granted",
            Kind::DeniedByUser => "denied_by_user",
            Kind::Unsupported => "unsupported",
            Kind::Error => "error",
        }
    }

    pub fn from_id(id: &str) -> Option<Kind> {
        // Older brokers used this for an enforcement failure, not a user decision.
        if id == "refused" {
            return Some(Self::Blocked);
        }
        [
            Kind::Attach,
            Kind::Ask,
            Kind::Run,
            Kind::Call,
            Kind::Service,
            Kind::Permission,
            Kind::Blocked,
            Kind::Granted,
            Kind::DeniedByUser,
            Kind::Unsupported,
            Kind::Error,
        ]
        .into_iter()
        .find(|kind| kind.id() == id)
    }

    /// A problem, which the Diagnostics page lists.
    pub fn is_problem(self) -> bool {
        matches!(self, Kind::Blocked | Kind::Unsupported | Kind::Error)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Seconds since the epoch, of the newest time it happened.
    pub at: u64,
    /// Who: an app's id ("user:package:certificate").
    pub who: String,
    pub kind: Kind,
    pub detail: String,
    /// How many times in a row.
    pub count: u32,
}

pub struct Events {
    path: PathBuf,
    list: Mutex<VecDeque<Event>>,
}

impl Events {
    /// The events kept in `directory`; none when the file is missing or cannot be read.
    pub fn open(directory: &Path) -> Self {
        let path = directory.join("events.tsv");
        let list = std::fs::read_to_string(&path)
            .map(|text| text.lines().filter_map(parse_line).collect())
            .unwrap_or_default();
        Self {
            path,
            list: Mutex::new(list),
        }
    }

    /// Something happened at `now`. Kept and written down.
    pub fn record(&self, now: u64, who: &str, kind: Kind, detail: &str) {
        let detail = event_detail(kind, detail);
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        match list.back_mut() {
            Some(last)
                if last.who == who
                    && last.kind == kind
                    && last.detail == detail
                    && now.saturating_sub(last.at) <= SAME_WITHIN =>
            {
                last.count = last.count.saturating_add(1);
                last.at = now;
            }
            _ => list.push_back(Event {
                at: now,
                who: who.to_owned(),
                kind,
                detail,
                count: 1,
            }),
        }
        while list.len() > KEPT {
            list.pop_front();
        }
        let text: String = list.iter().map(line_of).collect();
        // A failed write loses the history after a restart, not the event: it is shown until then.
        let _ = write_atomically(&self.path, &text);
    }

    /// Latest observed protocol for exactly this user, package and signing certificate.
    pub fn last_api(&self, app_id: &str) -> Option<&'static str> {
        let list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        list.iter().rev().find_map(|event| {
            if event.who != app_id || !matches!(event.kind, Kind::Attach | Kind::Ask) {
                return None;
            }
            match event.detail.as_str() {
                "shizuku" => Some("Shizuku"),
                "stellar" => Some("Stellar"),
                "athena" => Some("Athena"),
                _ => None,
            }
        })
    }

    /// Newest first.
    pub fn list(&self) -> Vec<Event> {
        let list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        list.iter().rev().cloned().collect()
    }

    /// Forget every event.
    pub fn clear(&self) {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        list.clear();
        let _ = std::fs::remove_file(&self.path);
    }
}

/// One line, tab separated: at, kind, count, who, detail. Tabs and line ends inside the text are made spaces when recorded.
fn line_of(event: &Event) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}\n",
        event.at,
        event.kind.id(),
        event.count,
        event.who,
        event.detail
    )
}

fn parse_line(line: &str) -> Option<Event> {
    let mut parts = line.splitn(5, '\t');
    let at = parts.next()?.parse().ok()?;
    let kind = Kind::from_id(parts.next()?)?;
    let count = parts.next()?.parse().ok()?;
    let who = parts.next()?.to_owned();
    let detail = event_detail(kind, parts.next()?);
    Some(Event {
        at,
        who,
        kind,
        detail,
        count,
    })
}

fn event_detail(kind: Kind, text: &str) -> String {
    // Older servers send the command line, and older event files may still contain it.
    if kind == Kind::Run {
        return String::new();
    }
    text.chars()
        .map(|c| {
            if c == '\t' || c == '\n' || c == '\r' {
                ' '
            } else {
                c
            }
        })
        .take(400)
        .collect()
}

fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let temporary = path.with_extension("tsv.new");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_follows_the_last_connection_of_the_same_signed_installation() {
        let dir = tempfile::tempdir().unwrap();
        let events = Events::open(dir.path());
        let app = "0:example.app:one";
        events.record(1, app, Kind::Ask, "shizuku");
        events.record(2, "0:example.app:two", Kind::Attach, "athena");
        events.record(3, "10:example.app:one", Kind::Ask, "stellar");
        events.record(4, app, Kind::Call, "stellar");
        assert_eq!(events.last_api(app), Some("Shizuku"));
        events.record(5, app, Kind::Attach, "stellar");
        assert_eq!(Events::open(dir.path()).last_api(app), Some("Stellar"));
        events.clear();
        assert_eq!(events.last_api(app), None);
    }

    #[test]
    fn command_arguments_are_not_replayed_or_saved_even_from_an_older_server() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.tsv");
        std::fs::write(&path, "10\trun\t1\tapp\tsh -c private-input\n").unwrap();
        let events = Events::open(dir.path());
        assert!(events.list()[0].detail.is_empty());
        events.record(200, "app", Kind::Run, "sh -c private-input");
        assert!(events.list()[0].detail.is_empty());
        assert!(
            !std::fs::read_to_string(path)
                .unwrap()
                .contains("private-input")
        );
        assert_eq!(Events::open(dir.path()).list(), events.list());
    }

    #[test]
    fn the_same_event_in_a_row_is_counted_and_the_list_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let events = Events::open(dir.path());
        events.record(
            100,
            "0:a.b:00",
            Kind::Call,
            "android.content.pm.IPackageManager #3",
        );
        events.record(
            130,
            "0:a.b:00",
            Kind::Call,
            "android.content.pm.IPackageManager #3",
        );
        events.record(
            140,
            "0:a.b:00",
            Kind::Unsupported,
            "Stellar newPtyProcess\twith\ttabs",
        );
        let list = events.list();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].kind, Kind::Unsupported);
        assert_eq!(list[0].detail, "Stellar newPtyProcess with tabs");
        assert_eq!((list[1].count, list[1].at), (2, 130));

        let again = Events::open(dir.path());
        assert_eq!(again.list(), list);
    }

    #[test]
    fn only_the_newest_are_kept_and_a_long_pause_starts_a_new_line() {
        let dir = tempfile::tempdir().unwrap();
        let events = Events::open(dir.path());
        for at in 0..(KEPT as u64 + 10) {
            events.record(at * 1000, "0:a.b:00", Kind::Run, "id");
        }
        let list = events.list();
        assert_eq!(list.len(), KEPT);
        assert_eq!(list[0].at, (KEPT as u64 + 9) * 1000);
        assert!(list.iter().all(|event| event.count == 1));
    }
}
