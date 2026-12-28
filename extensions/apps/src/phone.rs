//! What a phone says of its apps, and what it does about them.
use athena::{Said, sentence};
use std::collections::{BTreeMap, BTreeSet};

/// The apps of whoever uses the phone now, not those of a work profile.
const PERSON: [&str; 2] = ["--user", "current"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    /// A person installed them.
    Added,
    /// They came with the phone.
    System,
    /// They cannot run.
    Frozen,
}

impl Which {
    pub fn id(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::System => "system",
            Self::Frozen => "frozen",
        }
    }

    pub fn of(id: &str) -> Self {
        let all = [Self::Added, Self::System, Self::Frozen];
        all.into_iter()
            .find(|which| which.id() == id)
            .unwrap_or(Self::Added)
    }
}

/// The room an app takes, in bytes.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Room {
    pub app: u64,
    pub data: u64,
    pub cache: u64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct App {
    pub name: String,
    pub room: Option<Room>,
    /// All of its room.
    pub size: Option<u64>,
}

/// What there is to say of one. What the phone does not say is empty.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct About {
    pub name: String,
    pub version: String,
    pub target: String,
    pub installed: String,
    pub updated: String,
    pub system: bool,
}

/// Runs a program of the phone. What it wrote, or why it did not do what it is for.
fn run(program: &str, arguments: &[&str]) -> Result<String, Said> {
    let ran = athena::run(program, arguments).map_err(athena::why)?;
    match ran.went_well() {
        true => Ok(ran.text().into_owned()),
        false => Err(failed(&ran.complaint())),
    }
}

fn failed(reason: &str) -> Said {
    match reason {
        "" => sentence!("The phone did not do it, and does not say why.").into(),
        reason => sentence!("The phone says: {reason}", reason = reason).into(),
    }
}

fn names(flag: &str) -> Result<Vec<String>, Said> {
    let listed = run(
        "pm",
        &[&["list", "packages"], &PERSON[..], &[flag]].concat(),
    )?;
    let name = |line: &str| {
        line.strip_prefix("package:")
            .map(|name| name.trim().to_owned())
    };
    let mut names: Vec<_> = listed.lines().filter_map(name).collect();
    names.sort_unstable();
    Ok(names)
}

pub fn list(which: Which) -> Result<Vec<App>, Said> {
    let flag = match which {
        Which::Added => "-3",
        Which::System => "-s",
        Which::Frozen => "-d",
    };
    let names = names(flag)?;
    // A phone that does not say how large they are has them all the same.
    let rooms = run("dumpsys", &["diskstats"])
        .map(|text| rooms(&text))
        .unwrap_or_default();
    Ok(names
        .into_iter()
        .map(|name| {
            let room = rooms.get(&name).copied();
            App {
                name,
                room,
                size: room.map(|room| room.app + room.data + room.cache),
            }
        })
        .collect())
}

pub fn frozen() -> Result<BTreeSet<String>, Said> {
    names("-d").map(BTreeSet::from_iter)
}

/// The rooms out of `dumpsys diskstats`: four lists beside each other, of names and of numbers.
fn rooms(text: &str) -> BTreeMap<String, Room> {
    let list = |title: &str| {
        let line = text
            .lines()
            .find_map(|line| line.trim().strip_prefix(title));
        let inside = line.and_then(|line| line.trim().strip_prefix('[')?.strip_suffix(']'));
        inside
            .into_iter()
            .flat_map(|inside| inside.split(','))
            .map(|one| one.trim().trim_matches('"'))
    };
    let number = |text: Option<&str>| text.and_then(|text| text.parse().ok()).unwrap_or(0);
    let mut sizes = [
        list("App Sizes:"),
        list("App Data Sizes:"),
        list("Cache Sizes:"),
    ];
    list("Package Names:")
        .filter(|name| !name.is_empty())
        .map(|name| {
            let [app, data, cache] = sizes.each_mut().map(|sizes| number(sizes.next()));
            (name.to_owned(), Room { app, data, cache })
        })
        .collect()
}

pub fn about(name: &str) -> Result<About, Said> {
    let text = run("dumpsys", &["package", name])?;
    read(name, &text)
        .ok_or_else(|| sentence!("{app} is not on the phone any more.", app = name).into())
}

/// An app out of `dumpsys package`: what is under its name, and not what is under the version the phone came with.
fn read(name: &str, text: &str) -> Option<About> {
    let head = format!("Package [{name}]");
    let mut lines = text
        .lines()
        .map(str::trim)
        .skip_while(|line| !line.starts_with(&head));
    lines.next()?;
    let mut about = About {
        name: name.to_owned(),
        ..About::default()
    };
    for line in lines.take_while(|line| !line.starts_with("Package [")) {
        for word in line.split_whitespace() {
            if let Some(target) = word.strip_prefix("targetSdk=") {
                about.target = target.to_owned();
            }
        }
        let Some((what, value)) = line.split_once('=') else {
            continue;
        };
        let day = || value.split(' ').next().unwrap_or(value).to_owned();
        match what {
            "versionName" => about.version = value.to_owned(),
            "lastUpdateTime" => about.updated = day(),
            // One for each person; the phone's owner is first.
            "firstInstallTime" if about.installed.is_empty() => about.installed = day(),
            "pkgFlags" | "flags" => {
                about.system |= value.split_whitespace().any(|flag| flag == "SYSTEM")
            }
            _ => {}
        }
    }
    Some(about)
}

/// `pm` says a failure in its first word, whatever its code is.
fn change(arguments: &[&str], name: &str) -> Result<(), Said> {
    let text = run("pm", &[arguments, &PERSON[..], &[name]].concat())?;
    match text.trim() {
        said if said.starts_with("Failure")
            || said.starts_with("Failed")
            || said.starts_with("Error") =>
        {
            Err(failed(said))
        }
        _ => Ok(()),
    }
}

pub fn freeze(name: &str, on: bool) -> Result<(), Said> {
    change(&[if on { "disable-user" } else { "enable" }], name)
}

pub fn clear(name: &str) -> Result<(), Said> {
    change(&["clear"], name)
}

pub fn uninstall(name: &str) -> Result<(), Said> {
    change(&["uninstall"], name)
}

pub fn stop(name: &str) -> Result<(), Said> {
    run("am", &[&["force-stop"], &PERSON[..], &[name]].concat()).map(drop)
}
