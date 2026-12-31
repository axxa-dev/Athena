use std::path::{Path, PathBuf};

/// The sockets of the state folder, on every system.
#[cfg(unix)]
pub use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
pub use uds_windows::{UnixListener, UnixStream};

/// Where this computer keeps its key and permissions: `--home`, else `ATHENA_HOME`, else the
/// platform's data folder.
pub fn state_dir(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit.or_else(|| std::env::var_os("ATHENA_HOME").map(PathBuf::from)) {
        return path;
    }
    if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(data).join("athena");
    }
    if let Some(data) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(data).join("athena");
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".local/share/athena"))
        .unwrap_or_else(|| PathBuf::from(".athena"))
}

/// Whether this program came from the Microsoft Store: Windows keeps those in a folder of its own, where nothing else may
/// write.
pub fn from_the_store() -> bool {
    cfg!(windows) && std::env::current_exe().is_ok_and(|own| in_a_package(&own.to_string_lossy()))
}

fn in_a_package(program: &str) -> bool {
    let mut folders = program.split(['\\', '/']);
    folders.any(|folder| folder.eq_ignore_ascii_case("WindowsApps"))
}

pub fn socket(home: &Path) -> PathBuf {
    home.join("daemon.sock")
}

/// The socket of a host with no window (`athena serve`): it only lends its connections, and answers nothing a window asks.
pub fn serve_socket(home: &Path) -> PathBuf {
    home.join("serve.sock")
}

#[cfg(test)]
mod tests {
    use super::in_a_package;

    #[test]
    fn a_program_of_the_store_is_known_by_its_folder() {
        let store = r"C:\Program Files\WindowsApps\Athena_0.1.15.0_x64__abc\athena.exe";
        assert!(in_a_package(store));
        assert!(!in_a_package(r"C:\Users\a\WindowsApps-old\athena.exe"));
    }
}
