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

pub fn socket(home: &Path) -> PathBuf {
    home.join("daemon.sock")
}

/// The socket of a host with no window (`athena serve`): it only lends its connections, and answers nothing a window asks.
pub fn serve_socket(home: &Path) -> PathBuf {
    home.join("serve.sock")
}
