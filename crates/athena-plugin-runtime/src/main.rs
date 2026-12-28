//! `athena-wasm-host`: the window starts this for each page of an extension that is open, and speaks with it over standard
//! input and output. On a phone a service that Android isolates does the same.
#[cfg(target_os = "linux")]
mod shut;

use std::{io, process::ExitCode};

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    if let Err(error) = shut::shut_in() {
        eprintln!("athena-wasm-host: Linux does not shut it in: {error}");
        return ExitCode::FAILURE;
    }
    match athena_plugin_runtime::serve(io::stdin(), io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("athena-wasm-host: {error}");
            ExitCode::FAILURE
        }
    }
}
