//! The file of an extension: a WebAssembly module, and in it, as sections every other reader passes over, all else there is
//! to it. So nothing is unpacked, there is no path to get out by, and what was looked at is what runs.
//!
//! | Section | What it holds |
//! | --- | --- |
//! | `athena.manifest` | The [`Manifest`]. |
//! | `athena.language.ro` | A gettext file with its sentences in Romanian, and so on for each language. |
//! | `athena.picture` | Its picture, [`PICTURE_SIDE`] pixels each way: red, green, blue and how solid, a byte each. |
use crate::manifest::{Manifest, Refused};
use athena_api::{
    Speech, Words,
    languages::{Catalog, Language},
    says, sentence,
};
use std::collections::BTreeMap;

/// The largest file of an extension, in bytes.
pub const MOST_FILE: usize = 16 * 1024 * 1024;
/// Pixels of the picture, across and down.
pub const PICTURE_SIDE: u32 = 64;
/// Bytes of the picture.
pub const PICTURE_BYTES: usize = (PICTURE_SIDE * PICTURE_SIDE * 4) as usize;
/// The largest file of a language, in bytes.
const MOST_LANGUAGE: usize = 256 * 1024;
/// The most languages.
const MOST_LANGUAGES: usize = 100;

const HEAD: &[u8] = b"\0asm\x01\0\0\0";
const MANIFEST: &str = "athena.manifest";
const LANGUAGE: &str = "athena.language.";
const PICTURE: &str = "athena.picture";
/// How every section of ours begins.
const OURS: &str = "athena.";

/// What the file of an extension says of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Extension {
    /// Its manifest.
    pub manifest: Manifest,
    /// Its picture, of [`PICTURE_BYTES`].
    pub picture: Option<Vec<u8>>,
    /// Its languages beside English.
    languages: BTreeMap<String, Catalog>,
}

/// What the sentences of an extension are said in: its own translation, where it has one, else English. It goes with the
/// extension. [`Words::read`] would keep each file until Athena ends, and has room for few.
#[derive(Clone, Copy, Debug)]
pub struct OwnWords<'a> {
    own: Option<&'a Catalog>,
    /// How numbers are written there.
    around: Words,
}

impl<'a> Speech<'a> for OwnWords<'a> {
    fn find(self, text: &str) -> Option<&'a str> {
        self.own?.get(None, text)
    }
    fn find_count(self, one: &str, count: u64) -> Option<&'a str> {
        self.own?.plural(None, one, count)
    }
    fn number(self, number: u64) -> String {
        self.around.number(number)
    }
}

/// Why a file is no extension.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Refusal {
    /// It is something else.
    Other,
    /// It is larger than [`MOST_FILE`].
    Large,
    /// Its manifest is refused.
    Manifest(Refused),
    /// Something in it is wrong, for whoever made it.
    Wrong(String),
}

says!(Refusal {
    Self::Other => sentence!("This file is not an extension of Athena."),
    Self::Large => sentence!("This file is larger than an extension may be."),
    Self::Manifest(refused) => refused.sentence(),
    Self::Wrong(why) => sentence!("This extension is damaged: {reason}", reason = why),
});

impl From<Refused> for Refusal {
    fn from(refused: Refused) -> Self {
        Self::Manifest(refused)
    }
}

fn wrong<T>(why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal::Wrong(why.into()))
}

impl Extension {
    /// Reads what the file of an extension says of it, and checks all of it but whether it runs.
    pub fn read(file: &[u8]) -> Result<Self, Refusal> {
        if file.len() > MOST_FILE {
            return Err(Refusal::Large);
        }
        let (mut manifest, mut picture, mut languages) = (None, None, BTreeMap::new());
        for section in Sections::of(file)? {
            let Section {
                name: Some(name),
                data,
                ..
            } = section?
            else {
                continue;
            };
            let text =
                || std::str::from_utf8(data).or_else(|_| wrong(format!("{name} is not a text")));
            let first = if name == MANIFEST {
                manifest.replace(Manifest::read(text()?)?).is_none()
            } else if name == PICTURE {
                if data.len() != PICTURE_BYTES {
                    return wrong(format!("{PICTURE} is not {PICTURE_SIDE} pixels each way"));
                }
                picture.replace(data.to_vec()).is_none()
            } else if let Some(tag) = name.strip_prefix(LANGUAGE) {
                languages
                    .insert(tag.to_owned(), language(tag, text()?)?)
                    .is_none()
            } else if name.starts_with(OURS) {
                return wrong(format!("nothing here is called {name}"));
            } else {
                true
            };
            if !first {
                return wrong(format!("{name} is there twice"));
            }
        }
        if languages.len() > MOST_LANGUAGES {
            return wrong("it has too many languages");
        }
        // A module without one is somebody else's.
        Ok(Self {
            manifest: manifest.ok_or(Refusal::Other)?,
            picture,
            languages,
        })
    }

    /// What its sentences are said in, for somebody who reads `words`: that language, or the one it is a kind of, or
    /// English.
    pub fn words(&self, words: Words) -> OwnWords<'_> {
        let own = self.said_for(words.language());
        OwnWords {
            own,
            around: own.map_or(Words::ENGLISH, |_| words),
        }
    }

    fn said_for(&self, language: Language) -> Option<&Catalog> {
        [language, language.primary()]
            .iter()
            .find_map(|language| self.languages.get(language.tag()))
    }
}

/// The file of a language, checked. A translation that does not fit is left out, and its sentence stays in English.
fn language(tag: &str, text: &str) -> Result<Catalog, Refusal> {
    let catalog =
        Catalog::parse(text).or_else(|error| wrong(format!("the language {tag}: {error}")))?;
    let said = catalog
        .language()
        .is_some_and(|language| language.tag() == tag);
    if !said || text.len() > MOST_LANGUAGE {
        return wrong(format!(
            "the file of the language {tag} is of another one, or too large"
        ));
    }
    Ok(catalog.without_problems(None).0)
}

/// Puts an extension together: `module` with its manifest, its languages, each with its tag, and its picture. What it had of
/// them before is left out.
pub fn pack(
    module: &[u8],
    manifest: &str,
    languages: &[(String, String)],
    picture: Option<&[u8]>,
) -> Result<Vec<u8>, Refusal> {
    let mut file = HEAD.to_vec();
    for section in Sections::of(module)? {
        let section = section?;
        if section.name.is_none_or(|name| !name.starts_with(OURS)) {
            file.extend_from_slice(section.whole);
        }
    }
    add(&mut file, MANIFEST, manifest.as_bytes());
    for (tag, text) in languages {
        add(&mut file, &format!("{LANGUAGE}{tag}"), text.as_bytes());
    }
    if let Some(picture) = picture {
        add(&mut file, PICTURE, picture);
    }
    Extension::read(&file)?;
    Ok(file)
}

/// Adds a section of this name.
fn add(file: &mut Vec<u8>, name: &str, data: &[u8]) {
    let mut named = Vec::new();
    write_number(&mut named, name.len());
    named.extend_from_slice(name.as_bytes());
    file.push(0);
    write_number(file, named.len() + data.len());
    file.extend_from_slice(&named);
    file.extend_from_slice(data);
}

/// A number as WebAssembly writes it: seven bits to a byte, the lowest first, and the highest bit where more follow.
fn write_number(to: &mut Vec<u8>, mut number: usize) {
    while number > 0x7f {
        to.push(number as u8 | 0x80);
        number >>= 7;
    }
    to.push(number as u8);
}

fn read_number(from: &mut &[u8]) -> Option<usize> {
    let mut number = 0u64;
    for shift in [0, 7, 14, 21, 28] {
        let (byte, rest) = from.split_first()?;
        *from = rest;
        number |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return u32::try_from(number).ok().map(|number| number as usize);
        }
    }
    None
}

/// The sections of a module, one after another.
struct Sections<'a> {
    rest: &'a [u8],
}

struct Section<'a> {
    /// Of one that is no part of the program.
    name: Option<&'a str>,
    /// What is in it, without the name.
    data: &'a [u8],
    /// All of it, as it stands in the file.
    whole: &'a [u8],
}

impl<'a> Sections<'a> {
    fn of(module: &'a [u8]) -> Result<Self, Refusal> {
        module
            .strip_prefix(HEAD)
            .map(|rest| Self { rest })
            .ok_or(Refusal::Other)
    }

    fn section(&mut self) -> Option<Section<'a>> {
        let whole = self.rest;
        let (kind, mut rest) = whole.split_first()?;
        let length = read_number(&mut rest)?;
        let (mut data, rest) = rest.split_at_checked(length)?;
        let mut name = None;
        if *kind == 0 {
            let length = read_number(&mut data)?;
            let (first, last) = data.split_at_checked(length)?;
            (name, data) = (Some(std::str::from_utf8(first).ok()?), last);
        }
        self.rest = rest;
        Some(Section {
            name,
            data,
            whole: &whole[..whole.len() - rest.len()],
        })
    }
}

impl<'a> Iterator for Sections<'a> {
    type Item = Result<Section<'a>, Refusal>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        Some(self.section().ok_or_else(|| {
            self.rest = &[];
            Refusal::Wrong("it ends in the middle of something".into())
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: &str = r#"
extension = 1
id = "com.example.a"
name = "Apps"
version = "1.0.2"
summary = "What is installed."
author = "Somebody"

[licence]
name = "Apache-2.0"
link = "https://www.apache.org/licenses/LICENSE-2.0"
explains = "Do as you like."
changes = "Nobody answers for it."

[notice]
explains = "It shows a list."
changes = "Nothing."
[[page]]
id = "a"
title = "Apps"
"#;
    const ROMANIAN: &str =
        "msgid \"\"\nmsgstr \"\"\n\"Language: ro\\n\"\n\nmsgid \"Apps\"\nmsgstr \"Aplicații\"\n";

    fn romanian() -> Vec<(String, String)> {
        vec![("ro".into(), ROMANIAN.into())]
    }

    /// A module with something of its own in it: a section of the program, and one that is none.
    fn module() -> Vec<u8> {
        let mut module = HEAD.to_vec();
        module.extend_from_slice(&[1, 1, 0]);
        add(&mut module, "producers", &[7; 200]);
        module
    }

    #[test]
    fn an_extension_is_one_file_with_all_that_belongs_to_it() {
        let picture = vec![9; PICTURE_BYTES];
        let file = pack(&module(), WHOLE, &romanian(), Some(&picture)).unwrap();
        let extension = Extension::read(&file).unwrap();
        assert_eq!(extension.manifest.id, "com.example.a");
        assert_eq!(extension.picture, Some(picture));
        let said = |tag| {
            let own = extension.said_for(Language::parse(tag).unwrap());
            own?.get(None, "Apps")
        };
        assert_eq!(said("ro"), Some("Aplicații"));
        assert_eq!(said("ro-MD"), Some("Aplicații"));
        assert_eq!(said("de"), None);
        // The program itself is as it was, and packing it again changes nothing.
        assert!(file.starts_with(&module()));
        let again = pack(&file, WHOLE, &romanian(), extension.picture.as_deref()).unwrap();
        assert_eq!(again, file);
    }

    /// Each extension that is looked at has a file of its own, and so has each newer one of them.
    #[test]
    fn however_many_extensions_were_read_athena_can_still_be_given_a_language() {
        let romanian = Words::read(ROMANIAN).unwrap();
        for at in 0..=athena_api::languages::MOST_READ {
            let own = format!("{ROMANIAN}\nmsgid \"Number\"\nmsgstr \"{at}\"\n");
            let file = pack(&module(), WHOLE, &[("ro".into(), own)], None).unwrap();
            let extension = Extension::read(&file).unwrap();
            let words = extension.words(romanian);
            assert_eq!(words.find("Number"), Some(at.to_string().as_str()));
        }
        let german = ROMANIAN.replace("Language: ro", "Language: de");
        assert_eq!(Words::read(&german).unwrap().language().tag(), "de");
    }

    #[test]
    fn a_file_that_is_something_else_or_not_whole_is_refused_in_its_own_words() {
        assert_eq!(Extension::read(b"PK\x03\x04"), Err(Refusal::Other));
        assert_eq!(Extension::read(&module()), Err(Refusal::Other));
        assert_eq!(
            Extension::read(&vec![0; MOST_FILE + 1]),
            Err(Refusal::Large)
        );
        let file = pack(&module(), WHOLE, &romanian(), None).unwrap();
        for end in HEAD.len() + 1..file.len() {
            let whole = Sections::of(&file[..end])
                .unwrap()
                .all(|section| section.is_ok());
            // Cut between two sections it is a module still, but for the manifest that is missing.
            let refused = Extension::read(&file[..end]).err();
            assert!(
                whole || matches!(refused, Some(Refusal::Wrong(_))),
                "{end}: {refused:?}"
            );
        }
        let mut twice = file.clone();
        add(&mut twice, MANIFEST, WHOLE.as_bytes());
        assert_eq!(
            Extension::read(&twice),
            Err(Refusal::Wrong("athena.manifest is there twice".into()))
        );
        let mut unknown = file;
        add(&mut unknown, "athena.shell", b"");
        assert!(matches!(Extension::read(&unknown), Err(Refusal::Wrong(_))));
    }

    #[test]
    fn a_language_is_the_one_it_says_and_a_picture_has_its_size() {
        let as_french = [("fr".to_owned(), ROMANIAN.to_owned())];
        assert!(pack(&module(), WHOLE, &as_french, None).is_err());
        assert!(pack(&module(), WHOLE, &[], Some(&[0; 16])).is_err());
    }

    #[test]
    fn a_number_is_read_as_it_was_written() {
        for number in [0, 1, 127, 128, 300, 16_384, u32::MAX as usize] {
            let mut wire = Vec::new();
            write_number(&mut wire, number);
            assert_eq!(read_number(&mut wire.as_slice()), Some(number));
        }
        assert_eq!(read_number(&mut [0xff; 9].as_slice()), None);
        assert_eq!(read_number(&mut [0x80].as_slice()), None);
    }
}
