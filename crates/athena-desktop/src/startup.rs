//! User-session startup for the desktop owner, not the CLI's separate headless server.
//! No elevation, no global service and no changes until the person uses the switch.
use athena_api::{Sentence, sentence};
#[cfg(any(test, unix))]
use std::path::Path;
use std::path::PathBuf;

/// What Athena called itself to the desktop until its first releases.
#[cfg(unix)]
const BEFORE: &str = "ro.athena.Desktop";

pub(crate) fn program() -> Result<PathBuf, Sentence> {
    let window = std::env::current_exe().map_err(Sentence::quoted)?;
    Ok(window.with_file_name(format!("athena-daemon{}", std::env::consts::EXE_SUFFIX)))
}

/// What starts the service when the person signs in. From an AppImage that is the image itself: its programs are in place
/// only while it runs, and it hands `--login` to the service.
fn starts() -> Result<PathBuf, Sentence> {
    match std::env::var_os("APPIMAGE").map(PathBuf::from) {
        Some(image) if image.is_absolute() => Ok(image),
        _ => program(),
    }
}

fn command() -> Result<String, Sentence> {
    let path = starts()?;
    if !path.is_file() {
        return Err(sentence!(
            "The background service is missing beside the window."
        ));
    }
    let path = path
        .to_str()
        .ok_or(sentence!("The program path is not UTF-8."))?;
    if path.chars().any(char::is_control) {
        return Err(sentence!("Invalid program path."));
    }
    Ok(path.to_owned())
}

/// Where the entry `name` is.
#[cfg(unix)]
fn location(name: &str) -> Result<PathBuf, Sentence> {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or(sentence!("No home folder."))
    };
    #[cfg(target_os = "macos")]
    let path = home()?.join(format!("Library/LaunchAgents/{name}.plist"));
    #[cfg(not(target_os = "macos"))]
    let path = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or(home()?.join(".config"))
        .join(format!("autostart/{name}.desktop"));
    if !path.is_absolute() {
        return Err(sentence!("The startup folder is not absolute."));
    }
    Ok(path)
}

#[cfg(any(test, unix))]
fn entry(name: &str, path: &str, apple: bool) -> String {
    if apple {
        let xml = path
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        return format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>{name}</string>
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
fn file_setting(path: &Path, expected: &str, change: Option<bool>) -> Result<bool, Sentence> {
    use std::{fs, io::ErrorKind};
    let installed = match fs::symlink_metadata(path) {
        Ok(info) => {
            if !info.is_file() || fs::read_to_string(path).as_deref().ok() != Some(expected) {
                return Err(sentence!(
                    "Another startup entry already uses this name. It was left unchanged."
                ));
            }
            true
        }
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => {
            return Err(sentence!(
                "Cannot inspect login startup: {reason}",
                reason = e
            ));
        }
    };
    match change {
        Some(true) if !installed => {
            use std::io::Write;
            let parent = path.parent().ok_or(sentence!("No startup folder."))?;
            fs::create_dir_all(parent).map_err(Sentence::quoted)?;
            let mut file = tempfile::NamedTempFile::new_in(parent).map_err(Sentence::quoted)?;
            file.write_all(expected.as_bytes())
                .map_err(Sentence::quoted)?;
            file.persist_noclobber(path)
                .map_err(|e| Sentence::quoted(e.error))?;
        }
        Some(false) if installed => fs::remove_file(path).map_err(Sentence::quoted)?,
        _ => return Ok(installed),
    }
    file_setting(path, expected, None)
}

/// The entry an older Athena made, of another name, becomes this one: with both, the service would start twice. Each is where
/// it is and what it says.
#[cfg(any(test, unix))]
fn take_over(before: (&Path, &str), now: (&Path, &str)) -> Result<(), Sentence> {
    // One that is not as Athena wrote it is somebody else's.
    if let Ok(true) = file_setting(before.0, before.1, None) {
        file_setting(now.0, now.1, Some(true))?;
        file_setting(before.0, before.1, Some(false))?;
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn startup(change: Option<bool>) -> Result<bool, Sentence> {
    use athena_ui::native::DESKTOP_ID;
    if athena_net::outside::closed_in() {
        return match change {
            Some(true) => Err(sentence!(
                "From a Flatpak, Athena cannot start with your session. The AppImage and the archive can."
            )),
            _ => Ok(false),
        };
    }
    let command = command()?;
    let of = |name| {
        let entry = entry(name, &command, cfg!(target_os = "macos"));
        Ok::<_, Sentence>((location(name)?, entry))
    };
    let (before, now) = (of(BEFORE)?, of(DESKTOP_ID)?);
    take_over((&before.0, &before.1), (&now.0, &now.1))?;
    file_setting(&now.0, &now.1, change)
}

#[cfg(windows)]
pub(crate) fn startup(change: Option<bool>) -> Result<bool, Sentence> {
    use windows_registry::CURRENT_USER;
    // What a packaged program writes there only it can see, so Windows would start nothing.
    if athena_app::paths::from_the_store() {
        return match change {
            Some(true) => Err(sentence!(
                "From the Microsoft Store, Athena cannot start with your session. The archive can."
            )),
            _ => Ok(false),
        };
    }
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "AthenaDesktop";
    const NOT_FOUND: i32 = 0x80070002_u32 as i32;
    let expected = format!("\"{}\" --login", command()?);
    let installed = match CURRENT_USER.open(RUN).and_then(|key| key.get_string(NAME)) {
        Ok(value) if value == expected => true,
        Ok(_) => {
            return Err(sentence!(
                "Another login entry already uses this name. It was left unchanged."
            ));
        }
        Err(e) if e.code().0 == NOT_FOUND => false,
        Err(e) => return Err(Sentence::quoted(e)),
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
    .map_err(Sentence::quoted)?;
    startup(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_startup_never_replaces_or_removes_another_entry() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("session/athena.desktop");
        let wanted = entry("dev.axxa.Athena", "/opt/my apps/athena-daemon", false);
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

    #[test]
    fn an_entry_of_the_name_before_starts_it_under_the_new_one_only() {
        let temp = tempfile::tempdir().unwrap();
        let of = |name: &str| {
            let place = temp.path().join(format!("{name}.plist"));
            (place, entry(name, "/opt/athena-daemon", true))
        };
        let (before, now) = (of("ro.athena.Desktop"), of("dev.axxa.Athena"));
        let take_over = || take_over((&before.0, &before.1), (&now.0, &now.1)).unwrap();
        // Nothing was switched on: nothing is.
        take_over();
        assert!(!now.0.exists());
        std::fs::write(&before.0, &before.1).unwrap();
        take_over();
        assert!(!before.0.exists());
        assert_eq!(std::fs::read_to_string(&now.0).unwrap(), now.1);
        // One that somebody changed is theirs.
        std::fs::write(&before.0, "changed").unwrap();
        take_over();
        assert_eq!(std::fs::read_to_string(&before.0).unwrap(), "changed");
    }
}
