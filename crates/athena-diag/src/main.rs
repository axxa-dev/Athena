//! `athena-diag`: started by a program of Athena's to watch it, it writes a minidump when that program crashes. It runs only
//! while its person has crash capture on, and does nothing by itself. What it is made of is `vendor/axxa-diagnostics`.
use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    incidents::helper::main("Athena", env!("CARGO_PKG_VERSION"))
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    eprintln!("Crash capture is only on Linux.");
    ExitCode::FAILURE
}
