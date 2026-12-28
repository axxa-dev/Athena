//! Sentences for a person, before anybody has put them in that person's language.
//!
//! What went wrong is said by the part that knows it, and that part does not know who reads it: the service does not know
//! which language a window is in, and the network does not know that there is a window. So a sentence travels as its
//! English text, which is also what its translations are found by, and apart from it what stands in its places. Whoever
//! shows it puts it in the reader's language; whoever prints it (the command line, a log) has it in English.
//!
//! Names, numbers, paths and what an operating system says are no sentences of Athena's. They stand in a place as they
//! are, and nothing in them is ever taken for a place or looked up.
use languages::Words;
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, fmt};

/// A sentence, and what stands in its `{places}`. Made by [`sentence!`](crate::sentence!), which is also how the tool that
/// gathers the sentences of the code finds them.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sentence {
    text: Cow<'static, str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    many: Option<Many>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "places")]
    with: Vec<(Cow<'static, str>, Said)>,
}

/// What a sentence is said in: the language of Athena, or that of an extension, whose sentences are its own.
pub trait Speech<'a>: Copy {
    /// The translation of a sentence, by its English text.
    fn find(self, text: &str) -> Option<&'a str>;
    /// The one for so many things, by its English text for one.
    fn find_count(self, one: &str, count: u64) -> Option<&'a str>;
    /// A whole number, as the language writes it.
    fn number(self, number: u64) -> String;
}

impl<'a> Speech<'a> for Words {
    fn find(self, text: &str) -> Option<&'a str> {
        Words::find(self, text)
    }
    fn find_count(self, one: &str, count: u64) -> Option<&'a str> {
        Words::find_count(self, one, count)
    }
    fn number(self, number: u64) -> String {
        Words::number(self, number)
    }
}

/// What stands in the places, by their names, as `{"device": "Phone"}`.
mod places {
    use super::{Cow, Said};
    use serde::{Deserialize, Deserializer, Serializer};
    use std::collections::BTreeMap;

    type Places = Vec<(Cow<'static, str>, Said)>;

    pub fn serialize<S: Serializer>(with: &Places, to: S) -> Result<S::Ok, S::Error> {
        to.collect_map(with.iter().map(|(place, part)| (place, part)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Places, D::Error> {
        let with = BTreeMap::<String, Said>::deserialize(from)?;
        Ok(with
            .into_iter()
            .map(|(place, part)| (place.into(), part))
            .collect())
    }
}

/// How a sentence about several things differs from the one about a single thing.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Many {
    text: Cow<'static, str>,
    count: u64,
}

/// What somebody reads: a sentence of Athena's, or what is none. It also stands in the places of a sentence. Between two
/// programs what is none is a text, and a sentence is an object with one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Said {
    /// As it is: a name, a number, a path, what a system said.
    Plain(String),
    /// A sentence of its own.
    Sentence(Sentence),
}

impl Sentence {
    /// See [`sentence!`](crate::sentence!), which checks that the places are those of the text.
    #[doc(hidden)]
    pub fn new<const N: usize>(text: &'static str, mut with: [(&'static str, Said); N]) -> Self {
        // As they are after a crossing between two programs, so that the same sentence is equal to itself there.
        with.sort_unstable_by_key(|(place, _)| *place);
        Self {
            text: Cow::Borrowed(text),
            many: None,
            with: with
                .into_iter()
                .map(|(place, part)| (Cow::Borrowed(place), part))
                .collect(),
        }
    }

    /// See [`sentence!`](crate::sentence!). `one` is for a single thing and `several` for any other number of them.
    /// Languages have other forms, and choose among them by the number.
    #[doc(hidden)]
    pub fn counting<const N: usize>(
        one: &'static str,
        several: &'static str,
        count: u64,
        with: [(&'static str, Said); N],
    ) -> Self {
        Self {
            many: Some(Many {
                text: Cow::Borrowed(several),
                count,
            }),
            ..Self::new(one, with)
        }
    }

    /// A sentence out of a table, where [`title!`](languages::title) marks it.
    pub fn titled(text: &'static str) -> Self {
        Self::new(text, [])
    }

    /// What somebody else said, as it is: it has no translation.
    pub fn quoted(said: impl ToString) -> Self {
        Self::new("{said}", [("said", Said::Plain(said.to_string()))])
    }

    /// The English text with its places open: what a translation of it is found by.
    pub fn text(&self) -> &str {
        english(&self.text)
    }

    /// The sentence in the language of `words`, or in English where that does not say it.
    pub fn said_in<'a>(&'a self, words: impl Speech<'a>) -> Cow<'a, str> {
        let text: &str = match &self.many {
            Some(many) => {
                words
                    .find_count(&self.text, many.count)
                    .unwrap_or_else(|| match many.count {
                        1 => english(&self.text),
                        _ => &many.text,
                    })
            }
            None => words
                .find(&self.text)
                .unwrap_or_else(|| english(&self.text)),
        };
        if self.with.is_empty() && self.many.is_none() {
            return Cow::Borrowed(text);
        }
        Cow::Owned(fill(text, |place| match (&self.many, place) {
            (Some(many), "count") => Some(words.number(many.count).into()),
            _ => {
                let (_, part) = self.with.iter().find(|(name, _)| name == place)?;
                Some(part.said_in(words))
            }
        }))
    }
}

/// A text without what it means, which stands before it where one English text means two things.
fn english(text: &str) -> &str {
    text.split_once('\u{4}').map_or(text, |(_, text)| text)
}

/// `text` with each `{place}` that `part` knows filled in. It is gone through once: what stands in a place is not looked
/// at for places.
fn fill<'a>(text: &str, part: impl Fn(&str) -> Option<Cow<'a, str>>) -> String {
    let mut said = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let Some(end) = rest[start..].find('}').map(|at| start + at) else {
            break;
        };
        said.push_str(&rest[..start]);
        match part(&rest[start + 1..end]) {
            Some(part) => said.push_str(&part),
            None => said.push_str(&rest[start..=end]),
        }
        rest = &rest[end + 1..];
    }
    said.push_str(rest);
    said
}

impl fmt::Display for Sentence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.said_in(Words::ENGLISH))
    }
}
impl fmt::Debug for Sentence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.said_in(Words::ENGLISH), f)
    }
}
impl std::error::Error for Sentence {}

impl Said {
    /// It in the language of `words`, if it is a sentence.
    pub fn said_in<'a>(&'a self, words: impl Speech<'a>) -> Cow<'a, str> {
        match self {
            Self::Plain(text) => Cow::Borrowed(text),
            Self::Sentence(sentence) => sentence.said_in(words),
        }
    }
}
impl Default for Said {
    fn default() -> Self {
        Self::Plain(String::new())
    }
}
impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.said_in(Words::ENGLISH))
    }
}
impl fmt::Debug for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.said_in(Words::ENGLISH), f)
    }
}

/// For whoever prints it: the command line speaks English.
impl From<Sentence> for String {
    fn from(sentence: Sentence) -> Self {
        sentence.to_string()
    }
}

impl From<Sentence> for Said {
    fn from(sentence: Sentence) -> Self {
        Self::Sentence(sentence)
    }
}
impl From<String> for Said {
    fn from(text: String) -> Self {
        Self::Plain(text)
    }
}
impl From<&String> for Said {
    fn from(text: &String) -> Self {
        Self::Plain(text.clone())
    }
}
impl From<&Sentence> for Said {
    fn from(sentence: &Sentence) -> Self {
        Self::Sentence(sentence.clone())
    }
}
impl From<&str> for Said {
    fn from(text: &str) -> Self {
        Self::Plain(text.to_owned())
    }
}
macro_rules! plain {
    ($($kind:ty),*) => {$(
        impl From<$kind> for Said {
            fn from(value: $kind) -> Self {
                Self::Plain(value.to_string())
            }
        }
        impl From<&$kind> for Said {
            fn from(value: &$kind) -> Self {
                Self::Plain(value.to_string())
            }
        }
    )*};
}
// Numbers and addresses, and what the system says of a file or a connection.
plain!(
    u8,
    u16,
    u32,
    u64,
    usize,
    i32,
    i64,
    std::net::SocketAddr,
    std::net::IpAddr,
    std::io::Error
);

/// A sentence: `sentence!("Revoke access for {name}?", name = guest.name)`, and one that counts with a text for one and a
/// text for several: `sentence!("{count} device", "{count} devices", count = found)`. Where one English text means two
/// things, what is meant goes before it: `sentence!("a state" => "Open")`.
///
/// It is only built when exactly the places of the text are given. What is a sentence itself ([`Sentence`]) is translated
/// where it stands, and everything else stands as it is.
#[macro_export]
macro_rules! sentence {
    ($one:literal, $several:literal, count = $count:expr $(, $place:ident = $part:expr)* $(,)?) => {{
        const {
            ::std::assert!(
                $crate::languages::fits(&[$one, $several], &["count" $(, ::std::stringify!($place))*]),
                "the sentence has other places"
            )
        };
        $crate::sentence::Sentence::counting(
            $one,
            $several,
            u64::try_from($count).unwrap_or(u64::MAX),
            [$((::std::stringify!($place), $crate::sentence::Said::from($part))),*],
        )
    }};
    ($text:literal $(, $place:ident = $part:expr)* $(,)?) => {{
        const {
            ::std::assert!(
                $crate::languages::fits(&[$text], &[$(::std::stringify!($place)),*]),
                "the sentence has other places"
            )
        };
        $crate::sentence::Sentence::new(
            $text,
            [$((::std::stringify!($place), $crate::sentence::Said::from($part))),*],
        )
    }};
    ($meaning:literal => $text:literal $(, $place:ident = $part:expr)* $(,)?) => {{
        const {
            ::std::assert!(
                $crate::languages::fits(&[$text], &[$(::std::stringify!($place)),*]),
                "the sentence has other places"
            )
        };
        $crate::sentence::Sentence::new(
            ::std::concat!($meaning, "\u{4}", $text),
            [$((::std::stringify!($place), $crate::sentence::Said::from($part))),*],
        )
    }};
}

/// What each case of an error says to a person, in one place: from it come its [`Display`](fmt::Display), and its way into
/// [`Sentence`].
#[macro_export]
macro_rules! says {
    ($error:ident { $($case:pat => $sentence:expr),+ $(,)? }) => {
        impl $error {
            /// What it says to a person.
            pub fn sentence(&self) -> $crate::sentence::Sentence {
                match self {
                    $($case => $sentence),+
                }
            }
        }
        impl ::std::fmt::Display for $error {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                ::std::fmt::Display::fmt(&self.sentence(), f)
            }
        }
        impl ::std::error::Error for $error {}
        impl ::std::convert::From<$error> for $crate::sentence::Sentence {
            fn from(error: $error) -> Self {
                error.sentence()
            }
        }
        impl ::std::convert::From<$error> for $crate::sentence::Said {
            fn from(error: $error) -> Self {
                Self::Sentence(error.sentence())
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A language that has the places in another order, three forms for a number, and two words for one English text.
    fn other() -> Words {
        Words::read(
            r#"msgid ""
msgstr ""
"Language: ro\n"
"Plural-Forms: nplurals=3; plural=(n==1 ? 0 : (n==0 || (n%100 > 0 && n%100 < 20)) ? 1 : 2);\n"

msgid "1,234,567.8"
msgstr "1.234.567,8"

msgid "{device} could not be reached: {reason}"
msgstr "{reason}, deci {device} nu a răspuns"

msgid "it sleeps"
msgstr "doarme"

msgid "Open"
msgstr "Deschide"

msgctxt "a state"
msgid "Open"
msgstr "Deschis"

msgid "{count} device"
msgid_plural "{count} devices"
msgstr[0] "un singur dispozitiv"
msgstr[1] "{count} dispozitive"
msgstr[2] "{count} de dispozitive"
"#,
        )
        .unwrap()
    }

    fn unreachable(device: &str) -> Sentence {
        sentence!(
            "{device} could not be reached: {reason}",
            device = device,
            reason = sentence!("it sleeps"),
        )
    }

    #[test]
    fn a_sentence_and_the_one_inside_it_are_in_the_language_of_the_reader() {
        let sentence = unreachable("Phone");
        assert_eq!(
            sentence.to_string(),
            "Phone could not be reached: it sleeps"
        );
        assert_eq!(sentence.said_in(other()), "doarme, deci Phone nu a răspuns");
        assert_eq!(sentence.text(), "{device} could not be reached: {reason}");
        let unknown = sentence!("nobody translated this");
        assert_eq!(unknown.said_in(other()), "nobody translated this");
    }

    #[test]
    fn one_english_text_may_mean_two_things() {
        let (does, is) = (sentence!("Open"), sentence!("a state" => "Open"));
        assert_eq!((does.text(), is.text()), ("Open", "Open"));
        assert_eq!(
            (does.to_string(), is.to_string()),
            ("Open".into(), "Open".into())
        );
        assert_eq!(does.said_in(other()), "Deschide");
        assert_eq!(is.said_in(other()), "Deschis");
    }

    #[test]
    fn an_error_says_the_same_wherever_it_goes() {
        #[derive(Debug)]
        enum Trouble {
            Asleep,
            Away(u16),
        }
        says!(Trouble {
            Self::Asleep => sentence!("it sleeps"),
            Self::Away(days) => sentence!("it is away for {days} days", days = *days),
        });
        assert_eq!(Trouble::Away(3).to_string(), "it is away for 3 days");
        assert_eq!(Sentence::from(Trouble::Asleep), sentence!("it sleeps"));
        let inside = sentence!(
            "{device} could not be reached: {reason}",
            device = "Phone",
            reason = Trouble::Asleep
        );
        assert_eq!(inside, unreachable("Phone"));
    }

    #[test]
    fn what_somebody_called_a_device_is_no_place_and_no_sentence() {
        let sentence = unreachable("{reason} it sleeps");
        assert_eq!(
            sentence.to_string(),
            "{reason} it sleeps could not be reached: it sleeps"
        );
        assert_eq!(
            Sentence::quoted("it sleeps {said}").said_in(other()),
            "it sleeps {said}"
        );
    }

    #[test]
    fn a_number_chooses_the_form() {
        let devices = |count| sentence!("{count} device", "{count} devices", count = count);
        assert_eq!(devices(1).to_string(), "1 device");
        assert_eq!(devices(0).to_string(), "0 devices");
        assert_eq!(devices(1).said_in(other()), "un singur dispozitiv");
        assert_eq!(devices(3).said_in(other()), "3 dispozitive");
        assert_eq!(devices(12_345).said_in(other()), "12.345 de dispozitive");
    }

    #[test]
    fn it_crosses_between_two_programs_whole() {
        let two = sentence!("{one} and {two}", two = "2", one = 1);
        for sentence in [
            unreachable("Phone"),
            two,
            sentence!("{count} device", "{count} devices", count = 3),
            sentence!("it sleeps"),
            sentence!("a state" => "Open"),
        ] {
            let there: Sentence =
                serde_json::from_str(&serde_json::to_string(&sentence).unwrap()).unwrap();
            assert_eq!(there, sentence);
            assert_eq!(there.to_string(), sentence.to_string());
            assert_eq!(there.said_in(other()), sentence.said_in(other()));
        }
        let written = |sentence: Sentence| serde_json::to_string(&Said::from(sentence)).unwrap();
        assert_eq!(written(sentence!("it sleeps")), r#"{"text":"it sleeps"}"#);
        assert_eq!(
            written(unreachable("Phone")),
            r#"{"text":"{device} could not be reached: {reason}","with":{"device":"Phone","reason":{"text":"it sleeps"}}}"#
        );
    }

    #[test]
    fn a_text_that_is_not_whole_is_shown_as_it_is() {
        let filled = fill("{device} {unknown} {", |place| {
            (place == "device").then(|| "Phone".into())
        });
        assert_eq!(filled, "Phone {unknown} {");
    }
}
