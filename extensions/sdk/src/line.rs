//! The five functions of Athena, and the memory they are given.
use athena_plugin_api::{Answer, Ask, Call, Screen};

/// The functions, as every extension in any language imports them.
#[cfg(target_arch = "wasm32")]
mod raw {
    #[link(wasm_import_module = "athena")]
    unsafe extern "C" {
        pub fn input(at: *mut u8);
        pub fn ask(at: *const u8, length: usize, bytes_at: *const u8, bytes: usize) -> u64;
        pub fn answer(at: *mut u8, bytes_at: *mut u8);
        pub fn show(at: *const u8, length: usize, bytes_at: *const u8, bytes: usize);
        pub fn say(at: *const u8, length: usize);
    }
}
/// Outside Athena whatever a trial says is what there is.
#[cfg(not(target_arch = "wasm32"))]
use crate::trial::raw;

fn write(value: &impl serde::Serialize) -> Vec<u8> {
    serde_json::to_vec(value).expect("everything said has a form")
}

/// What happened: `length` bytes of it.
pub fn input(length: usize) -> Call {
    let mut text = vec![0; length];
    // SAFETY: Athena writes `length` bytes, the number it called with, and the vector has them.
    unsafe { raw::input(text.as_mut_ptr()) };
    serde_json::from_slice(&text).expect("a call this version of Athena knows")
}

pub fn ask(ask: &Ask, bytes: &[u8]) -> (Answer, Vec<u8>) {
    let text = write(ask);
    // SAFETY: both are read before the function comes back.
    let lengths = unsafe { raw::ask(text.as_ptr(), text.len(), bytes.as_ptr(), bytes.len()) };
    let (mut text, mut bytes) = (
        vec![0; (lengths >> 32) as usize],
        vec![0; lengths as u32 as usize],
    );
    // SAFETY: Athena writes as many bytes to each as it said it has.
    unsafe { raw::answer(text.as_mut_ptr(), bytes.as_mut_ptr()) };
    (
        serde_json::from_slice(&text).expect("an answer to what was asked"),
        bytes,
    )
}

pub fn show(screen: &Screen) {
    let text = write(screen);
    // SAFETY: both are read before the function comes back.
    unsafe {
        raw::show(
            text.as_ptr(),
            text.len(),
            screen.bytes.as_ptr(),
            screen.bytes.len(),
        )
    };
}

/// Has the reason of a panic said, once and for all.
pub fn tell_why_it_fails() {
    #[cfg(target_arch = "wasm32")]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            std::panic::set_hook(Box::new(|panic| {
                let words = panic.to_string();
                // SAFETY: it is read before the function comes back.
                unsafe { raw::say(words.as_ptr(), words.len()) };
            }));
        });
    }
}
