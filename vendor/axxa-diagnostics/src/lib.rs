//! What is kept, on the device alone, of a program that ended by itself or stopped answering.
//!
//! | Part | For |
//! | --- | --- |
//! | [`Folder`] | The reports: private files, few and bounded, listed, read and removed |
//! | [`watch_panics`] | A report of every panic: where, on which thread, and what the application says it was doing |
//! | [`Watchdog`] | Says when one piece of work takes longer than it may. Without work it sleeps |
//! | [`leave_no_core`] | Linux: the system writes neither the memory of the program to the disk nor its environment to a journal when it ends badly |
//! | [`Capture`] | Linux: a helper beside the program, which writes a minidump when a signal ends it, or when it is asked |
//! | `helper`, a feature | That helper, for a small binary of the application's own |
//!
//! It knows no application and sends nothing anywhere. A report in text holds places in the code and words the application
//! chose, never what a person wrote or saw. A minidump holds more, whatever is left out of it: it is made only where a person
//! switched that on.
mod capture;
#[cfg(all(target_os = "linux", feature = "helper"))]
mod clean;
mod folder;
#[cfg(all(target_os = "linux", feature = "helper"))]
pub mod helper;
mod memory;
mod panics;
mod watchdog;

pub use capture::{Capture, Status, Unavailable, beside};
pub use folder::{Folder, Kind, Report};
pub use memory::{as_before, leave_no_core};
pub use panics::{Program, frames, said, watch_panics};
pub use watchdog::{Watchdog, Work};
