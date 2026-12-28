//! What Athena and an extension of it agree on. `docs/extensions.md` says the same for people.
//!
//! An extension is one file of WebAssembly, with its [manifest], its languages and its picture inside. It runs while a page
//! of it is open, in a process of its own that reaches nothing. It is [told](call) what happens on its page, answers with
//! what [stands](screen) there, and [asks](call::Ask) for whatever it needs. There is one number for all of it, [`VERSION`]:
//! what is here once stays as it is, and something else is another name beside it.
//!
//! Everything here is data and its bounds. Who runs an extension is `athena-plugin-runtime`, who answers it is
//! `athena-app`, and what one in Rust is written with is `extensions/sdk`.
#![warn(missing_docs)]

pub mod abi;
pub mod call;
#[cfg(feature = "host")]
pub mod file;
#[cfg(feature = "pack")]
pub mod folder;
#[cfg(feature = "host")]
pub mod form;
#[cfg(feature = "host")]
pub mod manifest;
pub mod screen;
pub mod wire;

pub use athena_api::{self, Said, Sentence, sentence};
pub use call::{Answer, Ask, Call, Denied, Kind};
pub use screen::Screen;

/// The version of the agreement: `extension = 1` in the manifest.
pub const VERSION: i64 = 1;

/// Whoever makes an extension without this crate has only what is written for them: all of it is as it says.
#[cfg(all(test, feature = "host"))]
mod docs {
    use super::*;

    const DOCS: &str = include_str!("../../../docs/extensions.md");

    /// What stands between the lines that open and close a block of this kind.
    fn blocks(kind: &str) -> Vec<&'static str> {
        let open = format!("```{kind}\n");
        let after = DOCS.split(&open).skip(1);
        after
            .map(|rest| rest.split("```").next().unwrap())
            .collect()
    }

    #[test]
    fn every_example_is_what_athena_reads() {
        let [manifest] = blocks("toml")[..] else {
            panic!("one manifest")
        };
        manifest::Manifest::read(manifest).unwrap();
        let [calls, screen, texts] = blocks("json")[..] else {
            panic!("the calls, a screen and the texts")
        };
        for call in calls.lines() {
            serde_json::from_str::<Call>(call).unwrap_or_else(|error| panic!("{call}: {error}"));
        }
        let screen: Screen = serde_json::from_str(screen).unwrap();
        assert_eq!(screen.parts.len(), 11);
        let said: Vec<_> = texts
            .lines()
            .map(|text| serde_json::from_str::<Said>(text).unwrap().to_string())
            .collect();
        assert_eq!(said, ["com.example is frozen.", "8 apps"]);
        // The first column of the table of what may be asked for.
        let rows = DOCS.lines().filter_map(|line| line.strip_prefix("| `{\""));
        let asks: Vec<_> = rows
            .map(|row| format!("{{\"{}", row.split('`').next().unwrap()))
            .collect();
        assert_eq!(asks.len(), 3);
        for ask in asks {
            serde_json::from_str::<Ask>(&ask).unwrap_or_else(|error| panic!("{ask}: {error}"));
        }
        for answer in [
            r#"{"ran": {"code": 0, "error": "", "cut": false}}"#,
            r#"{"read": true}"#,
            r#"{"read": false}"#,
            r#""written""#,
            r#"{"denied": {"right": "list"}}"#,
            r#"{"denied": {"failed": "why, for the person"}}"#,
            r#"{"denied": "unasked"}"#,
            r#"{"denied": "unknown"}"#,
        ] {
            assert!(DOCS.contains(answer), "{answer}");
            serde_json::from_str::<Answer>(answer).unwrap();
        }
    }
}
