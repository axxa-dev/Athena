//! This computer kept as a host by the system: a service of the person signed in, started with the computer and
//! brought back when it fails. What `athena service install` writes and starts, so that nobody writes a unit by hand.
//!
//! Linux with systemd only. The service is the person's own (`systemctl --user`), never the system's: the host runs
//! commands as that person and needs nothing more. It lives past their last session only when the system lets their
//! services linger, which is asked for and, when refused, said.
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// The unit's name.
pub const UNIT: &str = "athena.service";

/// What the host started by the service offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The arguments of `athena serve`: `--shell`, or `--adb` and its address.
    pub serve: Vec<String>,
    /// Reachable from anywhere, not on this network only.
    pub internet: bool,
    /// Another folder than the default for the key and the permissions.
    pub home: Option<PathBuf>,
}

/// The unit that runs `program` as `offer` says. Paths are quoted as systemd reads them.
pub fn unit(program: &Path, offer: &Offer) -> String {
    let mut command = vec![quoted(&program.to_string_lossy())];
    if let Some(home) = &offer.home {
        command.push("--home".into());
        command.push(quoted(&home.to_string_lossy()));
    }
    command.push("serve".into());
    command.extend(offer.serve.iter().cloned());
    if offer.internet {
        command.push("--internet".into());
    }
    format!(
        "# Written by `athena service install`; `athena service remove` takes it away.\n\
         [Unit]\n\
         Description=Athena host\n\
         After=network-online.target\n\
         Wants=network-online.target\n\
         \n\
         [Service]\n\
         ExecStart={}\n\
         ExecReload=/bin/kill -HUP $MAINPID\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        command.join(" ")
    )
}

/// `text` as one word of a unit's command line: in double quotes, with what systemd would read inside them escaped.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            // A `%` starts a specifier and a `$` a variable.
            '%' => out.push_str("%%"),
            '$' => out.push_str("$$"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Where the person's units are kept.
fn unit_path() -> Result<PathBuf, String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))
        .ok_or("neither XDG_CONFIG_HOME nor HOME is set")?;
    Ok(config.join("systemd/user").join(UNIT))
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|error| {
            format!("systemctl could not be run: {error}. This needs Linux with systemd.")
        })?;
    let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if output.status.success() {
        Ok(said)
    } else {
        let why = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(format!("systemctl --user {}: {why}", args.join(" ")))
    }
}

/// Whether the person's services outlive their last session, asking the system for it when they do not. `None` when
/// the system does not say.
fn lingering() -> Option<bool> {
    let lingers = || {
        let user = std::env::var("USER").ok()?;
        let output = Command::new("loginctl")
            .args(["show-user", &user, "-p", "Linger", "--value"])
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&output.stdout).trim() == "yes")
    };
    if lingers()? {
        return Some(true);
    }
    let _ = Command::new("loginctl").arg("enable-linger").status();
    lingers()
}

/// Write the unit for this program, have it started now and with the computer, and say what was done. Installing again
/// replaces what the host offers and starts it again.
pub fn install(offer: &Offer) -> Result<Vec<String>, String> {
    if athena_net::outside::closed_in() {
        return Err(
            "a Flatpak cannot install a service: use the archive or the AppImage for that".into(),
        );
    }
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = unit_path()?;
    let folder = path.parent().ok_or("the unit has no folder")?;
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    std::fs::write(&path, unit(&program, offer)).map_err(|e| format!("{}: {e}", path.display()))?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", UNIT])?;
    systemctl(&["restart", UNIT])?;
    let mut said = vec![
        format!("written {}", path.display()),
        format!("the host is {}", status()),
    ];
    match lingering() {
        Some(true) => said.push("it starts with the computer, signed in or not".into()),
        Some(false) => said.push(
            "it stops when you sign out: the system did not let your services linger; an administrator runs \
             `loginctl enable-linger` for you"
                .into(),
        ),
        None => {}
    }
    Ok(said)
}

/// Stop the service and take the unit away. The key and the permissions stay.
pub fn remove() -> Result<Vec<String>, String> {
    let path = unit_path()?;
    if !path.exists() {
        return Ok(vec!["no service was installed".into()]);
    }
    systemctl(&["disable", "--now", UNIT])?;
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    systemctl(&["daemon-reload"])?;
    Ok(vec![format!("removed {}", path.display())])
}

/// What the system says the service is: `active`, `inactive`, `failed`, or that there is none.
pub fn status() -> String {
    match unit_path() {
        Ok(path) if !path.exists() => "not installed".into(),
        _ => Command::new("systemctl")
            .args(["--user", "is-active", UNIT])
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .ok()
            .filter(|said| !said.is_empty())
            .unwrap_or_else(|| "unknown: systemctl did not answer".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Offer, Path, quoted, unit};

    #[test]
    fn the_unit_starts_this_program_as_asked_and_comes_back_when_it_fails() {
        let text = unit(
            Path::new("/home/someone/.local/bin/athena"),
            &Offer {
                serve: vec!["--shell".into()],
                internet: true,
                home: None,
            },
        );
        assert!(text.contains(
            "\nExecStart=\"/home/someone/.local/bin/athena\" serve --shell --internet\n"
        ));
        assert!(text.contains("\nRestart=on-failure\n"));
        assert!(text.contains("\nWantedBy=default.target\n"));

        let text = unit(
            Path::new("/opt/athena"),
            &Offer {
                serve: vec!["--adb".into(), "127.0.0.1:5555".into()],
                internet: false,
                home: Some("/srv/athena home".into()),
            },
        );
        assert!(text.contains(
            "\nExecStart=\"/opt/athena\" --home \"/srv/athena home\" serve --adb 127.0.0.1:5555\n"
        ));
    }

    /// A path is one word to systemd whatever it holds, and nothing in it is read as a specifier or a variable.
    #[test]
    fn a_path_is_one_word_and_nothing_in_it_is_expanded() {
        assert_eq!(quoted("/a b/c"), "\"/a b/c\"");
        assert_eq!(quoted("/a\"b\\c"), "\"/a\\\"b\\\\c\"");
        assert_eq!(quoted("/100%/$HOME"), "\"/100%%/$$HOME\"");
    }
}
