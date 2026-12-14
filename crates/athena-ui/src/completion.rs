//! Completions for a line of the terminal, offline: Android shell commands and the adb commands for one phone, after the
//! commands already run here. A completion replaces only the command being written: what comes before the last `|`, `&&`,
//! `;` or new line stays as it is. Choosing one never runs it.
//!
//! The rule and the shell list are AdbBridge's (`bridge-core/src/completion.rs`, Apache-2.0, the same author); the adb
//! commands are Athena's, since a line starting with `adb` is an adb command here.

/// The most completions offered at once.
const LIMIT: usize = 8;
const COMMANDS: &[&str] = &[
    "id",
    "getprop",
    "ls",
    "pm list packages",
    "dumpsys battery",
    "settings list global",
    "pwd",
    "whoami",
    "id -u",
    "id -g",
    "id -un",
    "ls -l",
    "ls -la",
    "ls -a",
    "ls -d",
    "ls /sdcard",
    "ls /system/bin",
    "getprop ro.build.version.release",
    "getprop ro.build.version.sdk",
    "getprop ro.product.model",
    "getprop ro.product.manufacturer",
    "getprop ro.build.fingerprint",
    "pm",
    "pm list packages -3",
    "pm list packages -s",
    "pm list packages -f",
    "pm list packages -U",
    "pm list packages -d",
    "pm list packages -e",
    "pm list permissions",
    "pm list users",
    "pm list features",
    "pm list libraries",
    "pm path",
    "pm dump",
    "pm grant",
    "pm revoke",
    "pm enable",
    "pm disable-user --user 0",
    "pm uninstall --user 0",
    "pm clear",
    "pm install-existing",
    "pm resolve-activity",
    "pm help",
    "cmd",
    "cmd -l",
    "cmd package",
    "cmd activity",
    "cmd notification",
    "cmd wifi",
    "cmd power",
    "cmd appops",
    "dumpsys",
    "dumpsys -l",
    "dumpsys wifi",
    "dumpsys package",
    "dumpsys activity",
    "dumpsys window",
    "dumpsys display",
    "dumpsys meminfo",
    "dumpsys cpuinfo",
    "dumpsys power",
    "dumpsys connectivity",
    "dumpsys notification",
    "dumpsys input",
    "dumpsys audio",
    "dumpsys diskstats",
    "dumpsys thermalservice",
    "settings",
    "settings list system",
    "settings list secure",
    "settings get global",
    "settings get system",
    "settings get secure",
    "settings put global",
    "settings put system",
    "settings put secure",
    "settings delete global",
    "settings delete system",
    "settings delete secure",
    "am",
    "am start",
    "am force-stop",
    "am broadcast",
    "am get-current-user",
    "am help",
    "wm",
    "wm size",
    "wm density",
    "wm size reset",
    "wm density reset",
    "wm help",
    "input",
    "input keyevent",
    "input tap",
    "input swipe",
    "input text",
    "input help",
    "svc",
    "svc wifi",
    "svc wifi enable",
    "svc wifi disable",
    "svc data",
    "svc bluetooth",
    "svc power",
    "appops",
    "appops get",
    "appops set",
    "appops reset",
    "appops query-op",
    "logcat",
    "logcat -d",
    "logcat -b all -d",
    "logcat -c",
    "logcat --help",
    "ps",
    "ps -A",
    "ps -ef",
    "top",
    "top -b -n 1",
    "pidof",
    "kill",
    "killall",
    "uptime",
    "uname -a",
    "df",
    "df -h",
    "du",
    "du -h",
    "free",
    "free -h",
    "mount",
    "stat",
    "find",
    "which",
    "env",
    "printenv",
    "cat",
    "head",
    "tail",
    "tail -f",
    "grep",
    "grep -n",
    "sed",
    "awk",
    "sort",
    "uniq",
    "wc",
    "cut",
    "tr",
    "echo",
    "printf",
    "date",
    "sleep",
    "true",
    "false",
    "test",
    "expr",
    "readlink",
    "realpath",
    "basename",
    "dirname",
    "cd",
    "cd /sdcard",
    "cd /data/local/tmp",
    "mkdir",
    "rmdir",
    "touch",
    "cp",
    "mv",
    "rm",
    "chmod",
    "chown",
    "ln",
    "sync",
    "tar",
    "gzip",
    "gunzip",
    "unzip",
    "zipinfo",
    "sha256sum",
    "md5sum",
    "base64",
    "xxd",
    "ip",
    "ip addr",
    "ip route",
    "ip link",
    "ifconfig",
    "netstat",
    "ss",
    "ping",
    "ping -c 4",
    "curl",
    "wget",
    "screencap",
    "screencap -p",
    "screenrecord",
    "monkey",
    "service",
    "service list",
    "toybox",
    "sh",
    "sh -c",
    "adb devices",
    "adb get-state",
    "adb install ",
    "adb install -r ",
    "adb install -r -d ",
    "adb uninstall ",
    "adb push ",
    "adb pull ",
    "adb reboot",
    "adb reboot bootloader",
    "adb reboot recovery",
    "adb logcat -d",
    "adb logcat -c",
    "adb bugreport ",
    "adb shell",
    "adb forward tcp:",
    "adb reverse tcp:",
    "adb tcpip 5555",
    "adb root",
    "adb sideload ",
];

/// Whole replacement lines for `input`, the commands run before (`recent`, newest first) ahead of the known ones.
pub fn suggest(input: &str, recent: &[String]) -> Vec<String> {
    let Some(start) = segment_start(input) else {
        return Vec::new();
    };
    let segment = &input[start..];
    let leading = segment.len() - segment.trim_start().len();
    let prefix = &input[..start + leading];
    let query = segment.trim_start();
    let mut result: Vec<String> = Vec::new();
    let add = |candidate: &str, result: &mut Vec<String>| {
        let replacement = format!("{prefix}{candidate}");
        if result.len() < LIMIT
            && replacement.trim() != input.trim()
            && !result.contains(&replacement)
        {
            result.push(replacement);
        }
    };
    for candidate in recent
        .iter()
        .map(String::as_str)
        .chain(COMMANDS.iter().copied())
    {
        if candidate.starts_with(query) {
            add(candidate, &mut result);
        }
    }
    // Nothing starts so: a single word may still name a command by one of its later words (`battery`).
    if result.is_empty() && !query.is_empty() && !query.contains(char::is_whitespace) {
        for candidate in COMMANDS {
            if candidate
                .split_whitespace()
                .any(|word| word.starts_with(query))
            {
                add(candidate, &mut result);
            }
        }
    }
    result
}

/// Where the command being written starts: after the last `|`, `&`, `;` or new line outside quotes. `None` inside an open
/// quote or after a lone backslash, where nothing is offered.
fn segment_start(input: &str) -> Option<usize> {
    let mut start = 0;
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' && quote != Some('\'') {
            escaped = true;
            continue;
        }
        if let Some(active) = quote {
            if character == active {
                quote = None;
            }
        } else if matches!(character, '\'' | '"') {
            quote = Some(character);
        } else if matches!(character, '|' | '&' | ';' | '\n') {
            start = index + character.len_utf8();
        }
    }
    if quote.is_some() || escaped {
        None
    } else {
        Some(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_completion_replaces_only_the_command_being_written() {
        let offered = suggest("ls /sdcard | gre", &[]);
        assert!(
            offered
                .iter()
                .all(|line| line.starts_with("ls /sdcard | gre"))
        );
        assert!(
            suggest("getprop ro.product.m", &[]).contains(&"getprop ro.product.model".to_owned())
        );
    }

    #[test]
    fn commands_run_before_come_first_and_nothing_is_offered_inside_a_quote() {
        let recent = vec!["getprop persist.sys.locale".to_owned()];
        assert_eq!(
            suggest("getprop p", &recent)[0],
            "getprop persist.sys.locale"
        );
        assert!(suggest("echo 'unfinished", &[]).is_empty());
        assert!(suggest("adb ins", &[]).contains(&"adb install ".to_owned()));
    }

    #[test]
    fn a_later_word_finds_a_command_and_the_list_is_bounded() {
        assert!(
            suggest("battery", &[])
                .iter()
                .any(|line| line.contains("battery"))
        );
        assert!(suggest("", &[]).len() <= LIMIT);
    }
}
