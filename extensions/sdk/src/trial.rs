//! An extension tried without Athena: in a test on a computer, where a function of the test stands for the device.
//!
//! It is allowed what its `extension.toml` asks for, and a test that needs anything else fails.
use crate::{Call, Kind, Page, Ran, Screen};
use athena_plugin_api::{Answer, Ask, manifest::Manifest};
use std::{cell::RefCell, collections::BTreeMap};

/// What a program does on the device.
type Device = Box<dyn FnMut(&str, &[String]) -> Ran>;

#[derive(Default)]
struct Trial {
    manifest: Option<Manifest>,
    kind: Option<Kind>,
    device: Option<Device>,
    kept: BTreeMap<String, Vec<u8>>,
    answer: (Vec<u8>, Vec<u8>),
    shown: Option<Screen>,
}

thread_local! {
    static TRIAL: RefCell<Trial> = RefCell::default();
}

/// Opens a page on a device where `device` does what programs do.
pub fn open<P: Page>(
    page: &str,
    kind: Option<Kind>,
    device: impl FnMut(&str, &[String]) -> Ran + 'static,
) -> P {
    // Cargo says where the package is whose tests it runs.
    let folder = std::env::var("CARGO_MANIFEST_DIR").expect("a trial is run by cargo test");
    let path = std::path::Path::new(&folder).join("extension.toml");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let manifest =
        Manifest::read(&text).unwrap_or_else(|refused| panic!("{}: {refused:?}", path.display()));
    TRIAL.with_borrow_mut(|trial| {
        (trial.manifest, trial.kind) = (Some(manifest), kind);
        trial.device = Some(Box::new(device));
    });
    P::open(page, kind)
}

/// Tells a page something, and gives what stands on it after that.
pub fn tell(page: &mut impl Page, call: Call) -> Screen {
    page.heard(call);
    page.screen()
}

/// What was shown in the middle of something last, if anything was since this was asked.
pub fn shown() -> Option<Screen> {
    TRIAL.with_borrow_mut(|trial| trial.shown.take())
}

fn answered(ask: &Ask, bytes: &[u8]) -> (Answer, Vec<u8>) {
    TRIAL.with_borrow_mut(|trial| match ask {
        Ask::Run { program, arguments } => {
            let manifest = trial.manifest.as_ref();
            let mut rights = manifest.iter().flat_map(|manifest| &manifest.rights);
            assert!(
                rights.any(|wish| {
                    trial.kind.is_some_and(|kind| wish.is_for(kind))
                        && wish.right.covers(program, arguments)
                }),
                "no right in extension.toml is for `{program} {}`",
                arguments.join(" ")
            );
            let device = trial
                .device
                .as_mut()
                .expect("the page is opened with a device");
            let Ran {
                code,
                output,
                error,
                cut,
            } = device(program, arguments);
            (Answer::Ran { code, error, cut }, output)
        }
        Ask::Read { name } => {
            let kept = trial.kept.get(name).cloned();
            (Answer::Read(kept.is_some()), kept.unwrap_or_default())
        }
        Ask::Write { name } => {
            trial.kept.remove(name);
            if !bytes.is_empty() {
                trial.kept.insert(name.clone(), bytes.to_vec());
            }
            (Answer::Written, Vec::new())
        }
    })
}

/// In place of Athena's functions, with the same names.
#[allow(clippy::missing_safety_doc)]
pub(crate) mod raw {
    use super::*;

    unsafe fn piece<'a>(at: *const u8, length: usize) -> &'a [u8] {
        // SAFETY: as whoever calls the function promises, which `line` does.
        unsafe { std::slice::from_raw_parts(at, length) }
    }

    pub unsafe fn input(_: *mut u8) {
        unreachable!("a page is told directly in a trial");
    }

    pub unsafe fn ask(at: *const u8, length: usize, bytes_at: *const u8, bytes: usize) -> u64 {
        // SAFETY: see `piece`.
        let (text, bytes) = unsafe { (piece(at, length), piece(bytes_at, bytes)) };
        let (answer, bytes) = answered(&serde_json::from_slice(text).unwrap(), bytes);
        let text = serde_json::to_vec(&answer).unwrap();
        let lengths = (text.len() as u64) << 32 | bytes.len() as u64;
        TRIAL.with_borrow_mut(|trial| trial.answer = (text, bytes));
        lengths
    }

    pub unsafe fn answer(at: *mut u8, bytes_at: *mut u8) {
        let (text, bytes) = TRIAL.with_borrow_mut(|trial| std::mem::take(&mut trial.answer));
        // SAFETY: whoever calls it has as much room at each as `ask` said.
        unsafe {
            at.copy_from_nonoverlapping(text.as_ptr(), text.len());
            bytes_at.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        }
    }

    pub unsafe fn show(at: *const u8, length: usize, bytes_at: *const u8, bytes: usize) {
        // SAFETY: see `piece`.
        let (text, bytes) = unsafe { (piece(at, length), piece(bytes_at, bytes)) };
        let mut screen: Screen = serde_json::from_slice(text).unwrap();
        screen.bytes = bytes.to_vec();
        TRIAL.with_borrow_mut(|trial| trial.shown = Some(screen));
    }
}
