//! The functions between an extension and what runs it. They take numbers only: whatever is longer is named by where it
//! begins in the extension's memory and how long it is.
//!
//! An extension exports its memory, as [`MEMORY`], and [`CALL`]`(length: i32)`: something happened. What it is lies ready as
//! a [`Call`](crate::Call) in JSON, `length` bytes of it. When the function comes back the extension is done with it.
//!
//! In the meantime, and at no other time, it may use these, which it imports from [`MODULE`]:
//!
//! | Function | What it does |
//! | --- | --- |
//! | `input(at)` | Writes the call to `at`. |
//! | `ask(at, length, bytes_at, bytes) -> i64` | Asks for an [`Ask`](crate::Ask), in JSON, with the bytes that go with it, and waits. What comes back is how long the [`Answer`](crate::Answer) is, times 2³², and how many bytes come with it. |
//! | `answer(at, bytes_at)` | Writes that answer to `at` and its bytes to `bytes_at`. |
//! | `show(at, length, bytes_at, bytes)` | Puts a [`Screen`](crate::Screen), in JSON, with its bytes, in place of what is on the page. |
//! | `say(at, length)` | Why it is about to fail, in words. |
//!
//! An extension that needs any other function is not started.

/// Where the functions are imported from.
pub const MODULE: &str = "athena";
/// The name of the extension's memory.
pub const MEMORY: &str = "memory";
/// The function that is called when something happened.
pub const CALL: &str = "athena_call";
