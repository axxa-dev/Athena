//! The helper under its own name, for the tests of this crate. An application has one named after itself.
use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    incidents::helper::main("Test", env!("CARGO_PKG_VERSION"))
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    ExitCode::from(1)
}
