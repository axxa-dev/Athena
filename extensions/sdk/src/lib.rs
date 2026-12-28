//! What an extension of Athena in Rust is written with. `docs/extensions.md` says what an extension is.
//!
//! ```
//! use athena::{Call, Kind, Page, Part, Screen, sentence};
//!
//! struct Hello;
//!
//! impl Page for Hello {
//!     fn open(_page: &str, _device: Option<Kind>) -> Self {
//!         Self
//!     }
//!     fn heard(&mut self, _call: Call) {}
//!     fn screen(&self) -> Screen {
//!         let mut screen = Screen::default();
//!         screen.parts.push(Part::Text(sentence!("Hello.").into()));
//!         screen
//!     }
//! }
//!
//! athena::extension!(Hello);
//! ```
#![warn(missing_docs)]

mod line;
#[cfg(not(target_arch = "wasm32"))]
pub mod trial;

/// The example written for people is compiled as it stands there.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/extensions.md")]
struct Docs;

use athena_plugin_api::{Answer, Ask};
pub use athena_plugin_api::{
    Call, Denied, Kind, Said, Screen, Sentence, athena_api,
    screen::{Button, Choose, Does, Look, Part, Piece, Tone},
    sentence,
};
use std::{borrow::Cow, cell::RefCell};

/// A page of an extension while it is open. Another page, and the same one for another device, is another process.
pub trait Page: 'static {
    /// The page is opened: which, by its `id` in the manifest, and for what kind of device.
    fn open(page: &str, device: Option<Kind>) -> Self
    where
        Self: Sized;
    /// Something happened on it.
    fn heard(&mut self, call: Call);
    /// What stands on it now. Asked for whenever it was opened and whenever it heard something.
    fn screen(&self) -> Screen;
}

/// A program that ended.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Ran {
    /// Its exit code. `None` when it was ended, or when the device does not say.
    pub code: Option<i32>,
    /// What it wrote.
    pub output: Vec<u8>,
    /// What it says went wrong. A computer does not tell it apart: there it is in `output`.
    pub error: String,
    /// It wrote more, and only the beginning is here.
    pub cut: bool,
}

impl Ran {
    /// What it wrote, as a text.
    pub fn text(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.output)
    }

    /// Whether it did what it is for, as far as its code says.
    pub fn went_well(&self) -> bool {
        self.code.is_none_or(|code| code == 0)
    }

    /// What it said last when it did not do what it is for.
    pub fn complaint(&self) -> String {
        let text = self.text();
        let last = |text: &str| {
            text.lines()
                .rev()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(str::to_owned)
        };
        last(&self.error)
            .or_else(|| last(&text))
            .unwrap_or_default()
    }
}

/// Runs a program on the device the page is opened for and waits until it ends. A right `device.run` of the manifest has to
/// name this command, and the person has to have given it. They may be asked each time: this waits for them too.
///
/// # Errors
/// When it was not run: see [`why`] for what to say then.
pub fn run(program: &str, arguments: &[&str]) -> Result<Ran, Denied> {
    let arguments = arguments
        .iter()
        .map(|&argument| argument.to_owned())
        .collect();
    let ask = Ask::Run {
        program: program.to_owned(),
        arguments,
    };
    match line::ask(&ask, &[]) {
        (Answer::Ran { code, error, cut }, output) => Ok(Ran {
            code,
            output,
            error,
            cut,
        }),
        (Answer::Denied(denied), _) => Err(denied),
        _ => Err(Denied::Unknown),
    }
}

/// What a person is told when something was denied.
pub fn why(denied: Denied) -> Said {
    match denied {
        Denied::Right(_) => sentence!("You have not allowed this.").into(),
        Denied::Unasked => sentence!("This extension did not ask for the right to this.").into(),
        Denied::Unknown => sentence!("This needs a newer Athena.").into(),
        Denied::Failed(why) => why.into(),
    }
}

/// What the extension keeps under a name. It stays when the page is closed, and when the extension is updated.
pub fn kept(name: &str) -> Option<Vec<u8>> {
    match line::ask(
        &Ask::Read {
            name: name.to_owned(),
        },
        &[],
    ) {
        (Answer::Read(true), bytes) => Some(bytes),
        _ => None,
    }
}

/// Keeps something under a name: small letters, digits, `.`, `-` and `_`. With no bytes nothing is kept there any more.
///
/// # Errors
/// When it cannot be kept.
pub fn keep(name: &str, bytes: &[u8]) -> Result<(), Denied> {
    match line::ask(
        &Ask::Write {
            name: name.to_owned(),
        },
        bytes,
    ) {
        (Answer::Denied(denied), _) => Err(denied),
        _ => Ok(()),
    }
}

/// How large something is, for a person: `21.3 GB`.
pub fn size(bytes: u64) -> String {
    let units = ["B", "kB", "MB", "GB", "TB"];
    let (mut size, mut unit) = (bytes as f64, 0);
    while size >= 999.5 && unit + 1 < units.len() {
        (size, unit) = (size / 1000., unit + 1);
    }
    match unit {
        0 => format!("{bytes} B"),
        _ if size < 9.95 => format!("{size:.1} {}", units[unit]),
        _ => format!("{size:.0} {}", units[unit]),
    }
}

/// Shows something now, in the middle of what a [`Page`] does. When it is done its [`Page::screen`] is shown.
pub fn show(screen: &Screen) {
    line::show(screen);
}

/// Makes a [`Page`] an extension.
#[macro_export]
macro_rules! extension {
    ($page:ty) => {
        /// Called by Athena when something happened.
        #[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
        pub extern "C" fn athena_call(length: usize) {
            $crate::called::<$page>(length);
        }
    };
}

/// What [`extension!`] writes into an extension. Of no use by itself.
#[doc(hidden)]
pub fn called<P: Page>(length: usize) {
    thread_local! {
        static OPEN: RefCell<Option<Box<dyn Page>>> = const { RefCell::new(None) };
    }
    line::tell_why_it_fails();
    let call = line::input(length);
    OPEN.with_borrow_mut(|open| {
        let page = match call {
            Call::Open { page, device, .. } => open.insert(Box::new(P::open(&page, device))),
            call => {
                let page = open.as_mut().expect("a page is opened first");
                page.heard(call);
                page
            }
        };
        line::show(&page.screen());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_read_at_a_glance() {
        for (bytes, words) in [
            (0, "0 B"),
            (999, "999 B"),
            (1000, "1.0 kB"),
            (9_940, "9.9 kB"),
            (9_960, "10 kB"),
            (999_600, "1.0 MB"),
            (21_335_664_640, "21 GB"),
            (u64::MAX, "18446744 TB"),
        ] {
            assert_eq!(size(bytes), words);
        }
    }

    #[test]
    fn a_program_that_failed_says_why_wherever_it_said_it() {
        let ran = |output: &str, error: &str| Ran {
            code: Some(1),
            output: output.into(),
            error: error.into(),
            cut: false,
        };
        assert_eq!(ran("Failure [NO]\n\n", "").complaint(), "Failure [NO]");
        assert_eq!(
            ran("half", "a\nno such thing\n").complaint(),
            "no such thing"
        );
        assert!(!ran("", "").went_well() && ran("", "").complaint().is_empty());
    }
}
