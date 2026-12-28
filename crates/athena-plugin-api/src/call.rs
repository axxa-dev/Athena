//! What an extension is told, what it asks for and how it is answered.
use serde::{Deserialize, Serialize};

/// The longest name of something an extension keeps, in bytes.
pub const MOST_NAME: usize = 64;
/// The most an extension keeps, all of it together.
pub const MOST_KEPT: usize = 1024 * 1024;
/// The most of a program's output that comes back.
pub const MOST_OUTPUT: usize = 16 * 1024 * 1024;
/// The most of what a program says went wrong that comes back.
pub const MOST_ERROR: usize = 64 * 1024;

/// What a device is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// It runs Android.
    Phone,
    /// It runs Linux, Windows or macOS.
    Computer,
}

/// Something that happened. An extension hears of one thing at a time.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Call {
    /// A page of it is opened. This is the first it hears, and it hears it once: another page is another process.
    Open {
        /// Which, by its `id` in the manifest.
        page: String,
        /// What it is opened for. `None` for a page that is for no device.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Kind>,
        /// The language of the person, as `ro` or `pt-BR`. Its sentences are put in it by Athena.
        language: String,
    },
    /// A button or a row was pressed that [tells](crate::screen::Does::Tell) this.
    Pressed(String),
    /// A switch was turned.
    Turned {
        /// Which.
        id: String,
        /// How it stands now.
        on: bool,
    },
    /// One of several was chosen.
    Chosen {
        /// Among which.
        id: String,
        /// Which.
        option: String,
    },
    /// Something was written in a field. Not each letter is told of: the last one always is.
    Written {
        /// In which.
        id: String,
        /// All of what is in it.
        text: String,
    },
    /// The person goes back, from a [screen](crate::Screen::back) that has a way back.
    Back,
}

/// What an extension may ask for. The names are the services, each with its version.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Ask {
    /// Runs a program on the device the page is opened for, and waits until it ends. Needs a right `device.run` that names
    /// this command, and may wait until the person agrees to it. The program gets its arguments as they are, there is no
    /// shell between, and nothing on its input. It begins in the person's home folder on a computer, and in `/` on a phone.
    #[serde(rename = "device.run/1")]
    Run {
        /// By its name alone.
        program: String,
        /// Each as it is.
        #[serde(default)]
        arguments: Vec<String>,
    },
    /// Reads what the extension keeps under a name.
    #[serde(rename = "kept.read/1")]
    Read {
        /// Small letters, digits, `.`, `-` and `_`.
        name: String,
    },
    /// Keeps the bytes that go with this under a name. With none, nothing is kept under it any more.
    #[serde(rename = "kept.write/1")]
    Write {
        /// As in [`Ask::Read`].
        name: String,
    },
}

/// How it was answered.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// The program ended. What it wrote are the bytes that come with this.
    Ran {
        /// Its exit code. `None` when it was ended, or when the device does not say.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<i32>,
        /// What it says went wrong. A computer does not tell it apart from the rest: there it is among the bytes.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        error: String,
        /// It wrote more than [`MOST_OUTPUT`], and only the beginning is here.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cut: bool,
    },
    /// Whether something is kept under that name. It is the bytes that come with this.
    Read(bool),
    /// It is kept.
    Written,
    /// Nothing was done.
    Denied(Denied),
}

/// Why nothing was done.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Denied {
    /// The person did not give this right, one of the manifest's by its `id`, for this device; or they were asked, and said
    /// no.
    Right(String),
    /// No right of the manifest is for this.
    Unasked,
    /// This Athena has no such service.
    Unknown,
    /// It did not work: why, in the language of the person.
    Failed(String),
}

/// Whether something can be kept under this name.
pub fn is_name(name: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b);
    (1..=MOST_NAME).contains(&name.len()) && !name.starts_with('.') && name.bytes().all(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an extension in any language reads and writes. A change here ends every one that is out there.
    #[test]
    fn the_words_between_athena_and_an_extension_stay() {
        fn is<T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(
            it: T,
            text: &str,
        ) {
            assert_eq!(serde_json::to_string(&it).unwrap(), text);
            assert_eq!(serde_json::from_str::<T>(text).unwrap(), it);
        }
        let (page, language) = ("apps".to_owned(), "ro".to_owned());
        is(
            Call::Open {
                page,
                device: Some(Kind::Phone),
                language,
            },
            r#"{"open":{"page":"apps","device":"phone","language":"ro"}}"#,
        );
        is(Call::Pressed("stop".into()), r#"{"pressed":"stop"}"#);
        is(
            Call::Turned {
                id: "a".into(),
                on: true,
            },
            r#"{"turned":{"id":"a","on":true}}"#,
        );
        is(
            Call::Chosen {
                id: "a".into(),
                option: "b".into(),
            },
            r#"{"chosen":{"id":"a","option":"b"}}"#,
        );
        is(
            Call::Written {
                id: "a".into(),
                text: "b".into(),
            },
            r#"{"written":{"id":"a","text":"b"}}"#,
        );
        is(Call::Back, r#""back""#);
        is(
            Ask::Run {
                program: "pm".into(),
                arguments: vec!["list".into()],
            },
            r#"{"device.run/1":{"program":"pm","arguments":["list"]}}"#,
        );
        is(
            Ask::Read { name: "a".into() },
            r#"{"kept.read/1":{"name":"a"}}"#,
        );
        is(
            Ask::Write { name: "a".into() },
            r#"{"kept.write/1":{"name":"a"}}"#,
        );
        is(
            Answer::Ran {
                code: Some(0),
                error: String::new(),
                cut: false,
            },
            r#"{"ran":{"code":0}}"#,
        );
        is(Answer::Read(true), r#"{"read":true}"#);
        is(Answer::Written, r#""written""#);
        is(
            Answer::Denied(Denied::Right("list".into())),
            r#"{"denied":{"right":"list"}}"#,
        );
        is(Answer::Denied(Denied::Unasked), r#"{"denied":"unasked"}"#);
        is(Answer::Denied(Denied::Unknown), r#"{"denied":"unknown"}"#);
        is(
            Answer::Denied(Denied::Failed("it sleeps".into())),
            r#"{"denied":{"failed":"it sleeps"}}"#,
        );
    }

    #[test]
    fn a_name_of_something_kept_is_never_a_way_out_of_its_folder() {
        for good in ["a", "last-shown", "apps.sort", "a_1"] {
            assert!(is_name(good), "{good}");
        }
        for bad in [
            "",
            ".",
            "..",
            ".a",
            "a/b",
            "a\\b",
            "A",
            "ă",
            "a b",
            &"a".repeat(MOST_NAME + 1),
        ] {
            assert!(!is_name(bad), "{bad}");
        }
    }
}
