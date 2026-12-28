//! The manifest of an extension: who made it, what pages it adds and what it asks for.
//!
//! Whatever it says that is not known here refuses all of it. An extension that asks for something that does nothing would
//! teach people to agree to anything.
use crate::{Kind, VERSION, form::Form};
use athena_api::{says, sentence};
use serde::{Deserialize, Serialize};

/// The largest manifest, in bytes.
pub const MOST_MANIFEST: usize = 64 * 1024;
/// The most letters of a name or a title.
const MOST_TITLE: usize = 60;
/// The most letters of a sentence.
const MOST_SENTENCE: usize = 300;
/// The most letters of a page that is read before it is installed.
const MOST_READ: usize = 1500;
/// The most pages, rights, and commands of a right.
const MOST_LISTED: usize = 32;

/// Why a manifest is refused.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Refused {
    /// It is of a version that did not exist when this Athena was made.
    Newer,
    /// What is wrong with it, for whoever wrote it.
    Wrong(String),
}

says!(Refused {
    Self::Newer => sentence!("This extension is made for a newer Athena."),
    Self::Wrong(why) => sentence!("The manifest of this extension is wrong: {reason}", reason = why),
});

/// A manifest that was read and checked. Its texts are in English, and are found in the files of its languages.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Manifest {
    /// What tells it from every other extension, and never changes: `com.example.files`.
    pub id: String,
    /// What a person reads.
    pub name: String,
    /// Three numbers: `1.0.2`.
    pub version: String,
    /// What it is for, in a sentence.
    pub summary: String,
    /// Who made it, as they say.
    pub author: String,
    /// Under which licence it is given.
    pub licence: Licence,
    /// What a person has to know before they install it.
    pub notice: Notice,
    /// Where its source is, if it is anywhere.
    pub source: Option<String>,
    /// What it adds. At least one.
    pub pages: Vec<Page>,
    /// What it asks for.
    pub rights: Vec<Wish>,
}

/// A page an extension adds.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    /// What the extension calls it.
    pub id: String,
    /// What a person reads.
    pub title: String,
    /// The devices it can be opened for. None when it is for no device: it stands by itself then.
    #[serde(default, rename = "for")]
    pub kinds: Vec<Kind>,
}

/// The licence of an extension. A person reads it before it is installed, and agrees to it.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Licence {
    /// Its short name, as `Apache-2.0`.
    pub name: String,
    /// Where all of it stands.
    pub link: String,
    /// What it says, in short.
    pub explains: String,
    /// What is different for the person once they agree.
    pub changes: String,
}

/// What a person has to know about an extension. They read it before it is installed, and agree to it.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    /// What it does, and with what.
    pub explains: String,
    /// What is different for the person, their devices and their files once it is there.
    pub changes: String,
}

/// A right that is asked for, and why. Each is given by itself, for one device.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Wish {
    /// What the extension calls it.
    pub id: String,
    /// What.
    pub right: Right,
    /// The devices it is of use on. None when that is every one a page is for.
    pub kinds: Vec<Kind>,
    /// Why, in the words of whoever made the extension.
    pub why: String,
}

/// Something an extension may do only when the person said so.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Right {
    /// Run these commands on the device a page is opened for.
    Run(Vec<Form>),
}

/// How a person gives a right. What is not given is refused.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grant {
    /// They are asked each time, and see what it is about to do.
    Ask,
    /// It does so by itself.
    Always,
}

impl Wish {
    /// Whether it is of use on a device of this kind.
    pub fn is_for(&self, kind: Kind) -> bool {
        self.kinds.is_empty() || self.kinds.contains(&kind)
    }
}

impl Right {
    /// The service it is for.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Run(_) => "device.run",
        }
    }

    /// Whether it is for this command.
    pub fn covers(&self, program: &str, arguments: &[String]) -> bool {
        match self {
            Self::Run(commands) => commands.iter().any(|form| form.fits(program, arguments)),
        }
    }

    /// Whether whoever has it can do anything there is.
    pub fn is_all(&self) -> bool {
        match self {
            Self::Run(commands) => commands.iter().any(Form::is_open),
        }
    }
}

/// As it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    #[serde(rename = "extension")]
    _version: i64,
    id: String,
    name: String,
    version: String,
    summary: String,
    author: String,
    source: Option<String>,
    licence: Licence,
    notice: Notice,
    #[serde(default)]
    page: Vec<Page>,
    #[serde(default)]
    right: Vec<WrittenWish>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenWish {
    id: String,
    name: String,
    #[serde(default, rename = "for")]
    kinds: Vec<Kind>,
    why: String,
    #[serde(default)]
    commands: Vec<String>,
}

impl Manifest {
    /// Reads a manifest and checks it.
    pub fn read(text: &str) -> Result<Self, Refused> {
        /// Read before the rest: one of a later version is refused for being later, not for the first thing that is new.
        #[derive(Deserialize)]
        struct Version {
            extension: i64,
        }
        if text.len() > MOST_MANIFEST {
            return wrong(format!("it is larger than {MOST_MANIFEST} bytes"));
        }
        match parse::<Version>(text)?.extension {
            VERSION => {}
            later if later > VERSION => return Err(Refused::Newer),
            other => return wrong(format!("there is no version {other}")),
        }
        parse::<Written>(text)?.checked()
    }

    /// The page the extension calls `id`.
    pub fn page(&self, id: &str) -> Option<&Page> {
        self.pages.iter().find(|page| page.id == id)
    }
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, Refused> {
    toml::from_str(text).map_err(|error| {
        let line = error
            .span()
            .map_or(1, |span| text[..span.start].matches('\n').count() + 1);
        Refused::Wrong(format!("line {line}: {}", error.message()))
    })
}

/// An address that is opened as it stands: nothing in it can be taken for another one.
fn address(what: &str, address: &str) -> Result<(), Refused> {
    let host = address
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .unwrap_or_default();
    if host.is_empty()
        || host.contains('@')
        || address.len() > MOST_SENTENCE
        || !address.bytes().all(|b| b.is_ascii_graphic())
    {
        return wrong(format!(
            "{what}: it is not a plain address that begins with https://"
        ));
    }
    Ok(())
}

fn wrong<T>(why: impl Into<String>) -> Result<T, Refused> {
    Err(Refused::Wrong(why.into()))
}

/// A text a person reads: something, in one line, and not more than there is room for.
fn text(what: &str, text: &str, most: usize) -> Result<(), Refused> {
    match text.chars().count() {
        0 => wrong(format!("{what} is empty")),
        letters if letters > most => wrong(format!(
            "{what} has {letters} letters, and {most} is the most"
        )),
        _ if text.trim() != text || text.chars().any(char::is_control) => {
            wrong(format!("{what} is not one line without spaces around it"))
        }
        _ => Ok(()),
    }
}

/// Each name once, and not too many of them.
fn apart<'a>(what: &str, names: impl ExactSizeIterator<Item = &'a str>) -> Result<(), Refused> {
    if names.len() > MOST_LISTED {
        return wrong(format!("{MOST_LISTED} is the most of {what}"));
    }
    let mut seen = std::collections::HashSet::new();
    for name in names {
        if !seen.insert(name) {
            return wrong(format!("{what}: `{name}` is there twice"));
        }
    }
    Ok(())
}

/// Each kind of device once.
fn once(what: &str, kinds: &[Kind]) -> Result<(), Refused> {
    match kinds {
        [] | [_] => Ok(()),
        [one, other] if one != other => Ok(()),
        _ => wrong(format!("{what} is for the same devices twice")),
    }
}

impl Written {
    fn checked(self) -> Result<Manifest, Refused> {
        if !is_id(&self.id) {
            return wrong(format!(
                "id: `{}` is not a name like com.example.files",
                self.id
            ));
        }
        if !is_version(&self.version) {
            return wrong(format!(
                "version: `{}` is not three numbers like 1.0.2",
                self.version
            ));
        }
        text("name", &self.name, MOST_TITLE)?;
        text("summary", &self.summary, MOST_SENTENCE)?;
        text("author", &self.author, MOST_TITLE)?;
        let Licence {
            name,
            link,
            explains,
            changes,
        } = &self.licence;
        text("the name of the licence", name, MOST_TITLE)?;
        address("the link of the licence", link)?;
        text("what the licence explains", explains, MOST_READ)?;
        text("what the licence changes", changes, MOST_READ)?;
        let Notice { explains, changes } = &self.notice;
        text("what the notice explains", explains, MOST_READ)?;
        text("what the notice changes", changes, MOST_READ)?;
        if let Some(source) = &self.source {
            address("source", source)?;
        }
        if self.page.is_empty() {
            return wrong("it adds nothing: there is no [[page]]");
        }
        apart("page", self.page.iter().map(|page| page.id.as_str()))?;
        for page in &self.page {
            if !crate::call::is_name(&page.id) {
                return wrong(format!("page: `{}` is not a plain name", page.id));
            }
            text(
                &format!("the title of the page {}", page.id),
                &page.title,
                MOST_TITLE,
            )?;
            once(&format!("the page {}", page.id), &page.kinds)?;
        }
        apart("right", self.right.iter().map(|wish| wish.id.as_str()))?;
        let shown = |kind: &Kind| self.page.iter().any(|page| page.kinds.contains(kind));
        for wish in &self.right {
            once(&format!("the right {}", wish.id), &wish.kinds)?;
            let of_use = match &wish.kinds[..] {
                [] => [Kind::Phone, Kind::Computer].iter().any(shown),
                kinds => kinds.iter().all(shown),
            };
            if !of_use {
                return wrong(format!(
                    "the right {}: no page is for the device it would be used on",
                    wish.id
                ));
            }
        }
        let rights = self
            .right
            .into_iter()
            .map(WrittenWish::checked)
            .collect::<Result<_, _>>()?;
        Ok(Manifest {
            id: self.id,
            name: self.name,
            version: self.version,
            summary: self.summary,
            author: self.author,
            licence: self.licence,
            notice: self.notice,
            source: self.source,
            pages: self.page,
            rights,
        })
    }
}

impl WrittenWish {
    fn checked(self) -> Result<Wish, Refused> {
        let id = self.id;
        if !crate::call::is_name(&id) {
            return wrong(format!("right: `{id}` is not a plain name"));
        }
        text(
            &format!("why the right {id} is asked for"),
            &self.why,
            MOST_SENTENCE,
        )?;
        let right = match self.name.as_str() {
            "device.run" => {
                if self.commands.is_empty() {
                    return wrong(format!("the right {id} is for no commands"));
                }
                apart("commands", self.commands.iter().map(String::as_str))?;
                let forms = self.commands.iter().map(|command| Form::read(command));
                let forms = forms.collect::<Result<_, _>>();
                Right::Run(forms.or_else(|why| wrong(format!("the right {id}: {why}")))?)
            }
            other => return wrong(format!("there is no right `{other}`")),
        };
        Ok(Wish {
            id,
            right,
            kinds: self.kinds,
            why: self.why,
        })
    }
}

/// Whether an extension can be called this. It is the name of its folder too, on any system.
pub fn is_id(id: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && !part.starts_with('-')
            && !part.ends_with('-')
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    // Windows has devices by these names, whatever follows the dot.
    let device = |part: &str| {
        matches!(part, "con" | "prn" | "aux" | "nul")
            || part.len() == 4
                && (part.starts_with("com") || part.starts_with("lpt"))
                && part.ends_with(|c: char| c.is_ascii_digit())
    };
    id.len() <= 100
        && id.contains('.')
        && id.split('.').all(part)
        && !id.split('.').next().is_some_and(device)
}

fn is_version(version: &str) -> bool {
    let number =
        |part: &str| (1..=6).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    version.split('.').count() == 3 && version.split('.').all(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: &str = r#"
extension = 1
id = "com.example.apps"
name = "Apps"
version = "1.0.2"
summary = "What is installed on a phone."
author = "Somebody"

[licence]
name = "Apache-2.0"
link = "https://www.apache.org/licenses/LICENSE-2.0"
explains = "Use it, change it, share it."
changes = "Nobody answers for it."

[notice]
explains = "It lists the apps."
changes = "Nothing until you allow it."

[[page]]
id = "apps"
title = "Apps"
for = ["phone"]

[[page]]
id = "about"
title = "About"

[[right]]
id = "list"
name = "device.run"
commands = ["pm list packages"]
why = "To list them."

[[right]]
id = "stop"
name = "device.run"
commands = ["am force-stop {word}"]
why = "To stop one."
"#;

    #[test]
    fn a_manifest_says_what_it_adds_and_what_it_asks_for() {
        let manifest = Manifest::read(WHOLE).unwrap();
        assert_eq!(manifest.page("apps").unwrap().kinds, [Kind::Phone]);
        assert!(
            manifest.page("about").unwrap().kinds.is_empty() && manifest.page("other").is_none()
        );
        let covers = |id: &str, program: &str, arguments: &[&str]| {
            let wish = manifest.rights.iter().find(|wish| wish.id == id).unwrap();
            let arguments: Vec<_> = arguments.iter().map(|&word| word.to_owned()).collect();
            wish.right.covers(program, &arguments)
        };
        assert!(covers("list", "pm", &["list", "packages"]));
        assert!(!covers("list", "am", &["force-stop", "com.example"]));
        assert!(covers("stop", "am", &["force-stop", "com.example"]));
        assert_eq!(manifest.licence.name, "Apache-2.0");
        assert_eq!(manifest.notice.explains, "It lists the apps.");
    }

    #[test]
    fn one_made_for_a_later_athena_is_refused_for_that_whatever_else_is_in_it() {
        let later = WHOLE.replace("extension = 1", "extension = 2\nfilm = true");
        assert_eq!(Manifest::read(&later), Err(Refused::Newer));
    }

    #[test]
    fn what_is_not_known_or_not_plain_refuses_all_of_it() {
        for (from, to, why) in [
            (
                "[[right]]",
                "colour = 1\n[[right]]",
                "unknown field `colour`",
            ),
            (
                "name = \"device.run\"",
                "name = \"device.format\"",
                "there is no right `device.format`",
            ),
            ("[\"pm list packages\"]", "[]", "for no commands"),
            ("pm list packages", "pm list; rm {file}", "is none of"),
            (
                "[\"pm list packages\"]",
                "[\"pm list\", \"pm list\"]",
                "twice",
            ),
            ("id = \"list\"", "id = \"stop\"", "twice"),
            ("id = \"list\"", "id = \"../a\"", "not a plain name"),
            ("for = [\"phone\"]", "", "no page is for the device"),
            (
                "name = \"device.run\"",
                "name = \"device.run\"\nfor = [\"computer\"]",
                "no page is for the device",
            ),
            ("[notice]", "[note]", "unknown field `note`"),
            ("Nobody answers for it.", "", "is empty"),
            (
                "https://www.apache.org/",
                "http://www.apache.org/",
                "https://",
            ),
            (
                "https://www.apache.org/",
                "https://www.apache.org@example.com/",
                "https://",
            ),
            ("com.example.apps", "../apps", "id:"),
            ("com.example.apps", "apps", "id:"),
            ("com.example.apps", "nul.apps", "id:"),
            ("com.example.apps", "com1.apps", "id:"),
            ("1.0.2", "1.0", "version:"),
            ("id = \"about\"", "id = \"apps\"", "twice"),
            ("[\"phone\"]", "[\"phone\", \"phone\"]", "twice"),
            ("[\"phone\"]", "[\"fridge\"]", "unknown variant `fridge`"),
            ("To list them.", "", "is empty"),
            (
                "name = \"Apps\"",
                "name = \"Apps\\nAthena asks:\"",
                "one line",
            ),
        ] {
            assert!(WHOLE.contains(from), "{from}");
            let Err(Refused::Wrong(said)) = Manifest::read(&WHOLE.replacen(from, to, 1)) else {
                panic!("{to} was taken");
            };
            assert!(said.contains(why), "{to}: {said}");
        }
    }

    #[test]
    fn an_id_is_the_name_of_a_folder_anywhere() {
        for good in [
            "com.example.files",
            "dev.axxa.athena.apps",
            "a.b-c",
            "com.x1",
        ] {
            assert!(is_id(good), "{good}");
        }
        for bad in [
            "", ".", "..", "a", "a.", ".a", "a..b", "A.b", "a.-b", "a/b.c", "a.b c", "con.a",
            "lpt9.a",
        ] {
            assert!(!is_id(bad), "{bad}");
        }
    }
}
