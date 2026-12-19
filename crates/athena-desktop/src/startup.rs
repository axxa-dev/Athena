//! User-session startup for the desktop owner, not the CLI's separate headless server.
//! No elevation, no global service and no changes until the person uses the switch.
#[cfg(any(test, unix))]
use std::path::Path;
use std::path::PathBuf;

pub(crate) fn program() -> Result<PathBuf, String> {
    let window = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(window.with_file_name(format!("athena-daemon{}", std::env::consts::EXE_SUFFIX)))
}

fn command() -> Result<String, String> {
    let path = program()?;
    if !path.is_file() {
        return Err("The background service is missing beside the window.".into());
    }
    let path = path.to_str().ok_or("The program path is not UTF-8.")?;
    if path.chars().any(char::is_control) {
        return Err("Invalid program path.".into());
    }
    Ok(path.to_owned())
}

#[cfg(unix)]
fn location() -> Result<PathBuf, String> {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("No home folder.")
    };
    #[cfg(target_os = "macos")]
    let path = home()?.join("Library/LaunchAgents/ro.athena.Desktop.plist");
    #[cfg(not(target_os = "macos"))]
    let path = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or(home()?.join(".config"))
        .join("autostart/ro.athena.Desktop.desktop");
    if !path.is_absolute() {
        return Err("The startup folder is not absolute.".into());
    }
    Ok(path)
}

#[cfg(any(test, unix))]
fn entry(path: &str, apple: bool) -> String {
    if apple {
        let xml = path
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        return format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>ro.athena.Desktop</string>
<key>ProgramArguments</key><array><string>{xml}</string><string>--login</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>
"#
        );
    }
    // Desktop Entry values are unescaped once before Exec quoting is interpreted.
    let quoted = path
        .replace('\\', r"\\\\")
        .replace('"', r#"\\""#)
        .replace('$', r"\\$")
        .replace('\x60', "\\\\\x60")
        .replace('%', "%%");
    // GLib checks the executable before expanding %% field codes. Only paths
    // containing a literal percent need the extra argv boundary; no shell is used.
    let prefix = if path.contains('%') {
        "/usr/bin/env -- "
    } else {
        ""
    };
    format!(
        "[Desktop Entry]\nType=Application\nName=Athena\nExec={prefix}\"{quoted}\" --login\nTerminal=false\n"
    )
}

#[cfg(any(test, unix))]
fn file_setting(path: &Path, expected: &str, change: Option<bool>) -> Result<bool, String> {
    use std::{fs, io::ErrorKind};
    let installed = match fs::symlink_metadata(path) {
        Ok(info) => {
            if !info.is_file() || fs::read_to_string(path).as_deref().ok() != Some(expected) {
                return Err(
                    "Another startup entry already uses this name. It was left unchanged.".into(),
                );
            }
            true
        }
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => return Err(format!("Cannot inspect login startup: {e}")),
    };
    match change {
        Some(true) if !installed => {
            use std::io::Write;
            let parent = path.parent().ok_or("No startup folder.")?;
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
            file.write_all(expected.as_bytes())
                .map_err(|e| e.to_string())?;
            file.persist_noclobber(path)
                .map_err(|e| e.error.to_string())?;
        }
        Some(false) if installed => fs::remove_file(path).map_err(|e| e.to_string())?,
        _ => return Ok(installed),
    }
    file_setting(path, expected, None)
}

#[cfg(unix)]
pub(crate) fn startup(change: Option<bool>) -> Result<bool, String> {
    file_setting(
        &location()?,
        &entry(&command()?, cfg!(target_os = "macos")),
        change,
    )
}

#[cfg(windows)]
pub(crate) fn startup(change: Option<bool>) -> Result<bool, String> {
    use windows_registry::CURRENT_USER;
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "AthenaDesktop";
    const NOT_FOUND: i32 = 0x80070002_u32 as i32;
    let expected = format!("\"{}\" --login", command()?);
    let installed = match CURRENT_USER.open(RUN).and_then(|key| key.get_string(NAME)) {
        Ok(value) if value == expected => true,
        Ok(_) => {
            return Err(
                "Another login entry already uses this name. It was left unchanged.".into(),
            );
        }
        Err(e) if e.code().0 == NOT_FOUND => false,
        Err(e) => return Err(e.to_string()),
    };
    match change {
        Some(true) if !installed => CURRENT_USER
            .create(RUN)
            .and_then(|key| key.set_string(NAME, expected)),
        Some(false) if installed => CURRENT_USER
            .options()
            .write()
            .open(RUN)
            .and_then(|key| key.remove_value(NAME)),
        _ => return Ok(installed),
    }
    .map_err(|e| e.to_string())?;
    startup(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_startup_never_replaces_or_removes_another_entry() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("session/athena.desktop");
        let wanted = entry("/opt/my apps/athena-daemon", false);
        assert!(!file_setting(&path, &wanted, None).unwrap());
        assert!(file_setting(&path, &wanted, Some(true)).unwrap());
        assert!(file_setting(&path, &wanted, Some(true)).unwrap());
        assert!(!file_setting(&path, &wanted, Some(false)).unwrap());
        std::fs::write(&path, "someone else's program").unwrap();
        for change in [Some(false), Some(true)] {
            assert!(file_setting(&path, &wanted, change).is_err());
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                "someone else's program"
            );
        }
    }
}
