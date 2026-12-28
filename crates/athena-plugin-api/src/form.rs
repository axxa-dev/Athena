//! A command as a manifest writes it. What a person allows is this and not the name of a program: `pm` lists what is on a
//! phone, and removes it.
//!
//! It is words with one space between them, each as it is run, or a gap in its place:
//!
//! | Gap | What the extension may put there |
//! | --- | --- |
//! | `{word}` | One word of letters, digits and `._:@+-` that begins with a letter, a digit or `_`: a name, and never an option, a path or a second word. |
//! | `{number}` | Up to 20 digits. |
//! | `{any}` | One word, whatever is in it. |
use std::fmt;

/// The most words of a command.
const MOST_WORDS: usize = 32;
/// The most letters of one, as it is written.
const MOST_LETTERS: usize = 200;

/// Commands with a gap of which it is known what they do, whatever stands in it. Each is here as a whole and not by its
/// program. Any other one with a gap may do anything: nobody can list all programs that run others.
const KNOWN: [&str; 7] = [
    "am force-stop --user current {word}",
    "cmd wifi forget-network {number}",
    "dumpsys package {word}",
    "pm clear --user current {word}",
    "pm disable-user --user current {word}",
    "pm enable --user current {word}",
    "pm uninstall --user current {word}",
];

/// A command, with a gap where the extension chooses.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Form(Vec<Word>);

#[derive(Clone, PartialEq, Eq, Debug)]
enum Word {
    As(String),
    Name,
    Number,
    Any,
}

impl Word {
    fn read(word: &str) -> Result<Self, String> {
        Ok(match word {
            "{word}" => Self::Name,
            "{number}" => Self::Number,
            "{any}" => Self::Any,
            _ if word.contains(['{', '}']) => {
                return Err(format!(
                    "`{word}` is none of {{word}}, {{number}} and {{any}}"
                ));
            }
            _ => Self::As(word.to_owned()),
        })
    }

    fn fits(&self, word: &str) -> bool {
        match self {
            Self::As(this) => this == word,
            Self::Name => {
                word.len() <= MOST_LETTERS
                    && word.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                    && word
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._:@+-".contains(&b))
            }
            Self::Number => {
                (1..=20).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_digit())
            }
            Self::Any => true,
        }
    }
}

impl Form {
    /// Reads one. What is wrong with it is for whoever wrote it.
    pub fn read(text: &str) -> Result<Self, String> {
        // Whatever a person could not see, or could take for something else, is no command to agree to.
        if text.len() > MOST_LETTERS || !text.bytes().all(|b| b == b' ' || b.is_ascii_graphic()) {
            return Err(format!(
                "`{text}` is not up to {MOST_LETTERS} plain letters"
            ));
        }
        let words: Vec<_> = text.split(' ').collect();
        if words.len() > MOST_WORDS {
            return Err(format!("`{text}` is more than {MOST_WORDS} words"));
        }
        if words.contains(&"") {
            return Err(format!("`{text}` is not words with one space between them"));
        }
        if !is_program(words[0]) {
            return Err(format!("`{}` is not the name of a program", words[0]));
        }
        words
            .into_iter()
            .map(Word::read)
            .collect::<Result<_, _>>()
            .map(Self)
    }

    /// Whether it is this command that is asked for.
    pub fn fits(&self, program: &str, arguments: &[String]) -> bool {
        let asked = std::iter::once(program).chain(arguments.iter().map(String::as_str));
        self.0.len() == arguments.len() + 1 && self.0.iter().zip(asked).all(|(a, b)| a.fits(b))
    }

    /// Whether nobody can say beforehand what it does: the extension fills a gap in it, and it is none of those that are
    /// [known](KNOWN).
    pub fn is_open(&self) -> bool {
        let gap = self.0.iter().any(|word| !matches!(word, Word::As(_)));
        gap && !KNOWN.contains(&self.to_string().as_str())
    }
}

/// As it is written in the manifest.
impl fmt::Display for Form {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (at, word) in self.0.iter().enumerate() {
            f.write_str(if at == 0 { "" } else { " " })?;
            f.write_str(match word {
                Word::As(word) => word,
                Word::Name => "{word}",
                Word::Number => "{number}",
                Word::Any => "{any}",
            })?;
        }
        Ok(())
    }
}

/// A program by its name alone, found where the device looks for programs.
fn is_program(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && !name.starts_with(['-', '.'])
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fits(form: &str, command: &[&str]) -> bool {
        let arguments: Vec<_> = command[1..].iter().map(|&word| word.to_owned()).collect();
        Form::read(form).unwrap().fits(command[0], &arguments)
    }

    #[test]
    fn a_command_is_this_one_and_no_other() {
        let list = "pm list packages -3";
        assert!(fits(list, &["pm", "list", "packages", "-3"]));
        for other in [
            &["pm", "uninstall", "com.example"][..],
            &["pm", "list", "packages"],
            &["pm", "list", "packages", "-3", "-f"],
            // The words as they are: what looks the same on a line is not the same.
            &["pm", "list packages", "-3"],
            &["pm list", "packages", "-3"],
        ] {
            assert!(!fits(list, other), "{other:?}");
        }
        assert_eq!(Form::read(list).unwrap().to_string(), list);
    }

    #[test]
    fn a_gap_takes_what_it_says_and_nothing_a_program_reads_as_more() {
        for (gap, good, bad) in [
            (
                "{word}",
                &["com.example.app", "wlan0", "a@b", "_x"][..],
                &[
                    "", "-r", "--user", ".", "..", "/data", "a/b", "a b", "a;b", "$HOME", "a\nb",
                    "ă", "a=b", "*",
                ][..],
            ),
            (
                "{number}",
                &["0", "10123"],
                &["", "-1", "1.5", "0x1f", "1 2", "٣"],
            ),
            ("{any}", &["", "-rf", "/data/a b", "a\nb"], &[]),
        ] {
            let form = format!("pm uninstall {gap}");
            for word in good {
                assert!(fits(&form, &["pm", "uninstall", word]), "{gap}: {word:?}");
            }
            for word in bad {
                assert!(!fits(&form, &["pm", "uninstall", word]), "{gap}: {word:?}");
            }
        }
        assert!(!fits("sleep {number}", &["sleep", &"1".repeat(21)]));
    }

    #[test]
    fn whoever_may_choose_everything_is_said_to() {
        for (form, open) in [
            ("pm uninstall --user current {word}", false),
            // The same program, and not the command that is known.
            ("pm grant {word} {word}", true),
            ("pm uninstall --user current {any}", true),
            ("nice {word}", true),
            ("some-program {word}", true),
            ("some-program {number}", true),
            ("some-program --version", false),
            ("reboot", false),
            ("sh /system/bin/bugreport", false),
            ("cat {any}", true),
            ("sh -c {any}", true),
            ("sh {word}", true),
            ("env {word}", true),
        ] {
            assert_eq!(Form::read(form).unwrap().is_open(), open, "{form}");
        }
        for known in KNOWN {
            assert_eq!(Form::read(known).unwrap().to_string(), known);
            assert!(!known.contains("{any}"), "{known}");
        }
    }

    #[test]
    fn what_nobody_could_agree_to_is_no_command() {
        for (form, why) in [
            ("", "one space"),
            ("pm  list", "one space"),
            (" pm", "one space"),
            ("pm list\n", "plain letters"),
            ("pm șterge", "plain letters"),
            ("/system/bin/pm list", "not the name of a program"),
            ("{word} list", "not the name of a program"),
            ("-c a", "not the name of a program"),
            ("pm {package}", "is none of"),
            ("pm --user={number}", "is none of"),
        ] {
            let said = Form::read(form).unwrap_err();
            assert!(said.contains(why), "{form:?}: {said}");
        }
        assert!(
            Form::read("a ".repeat(40).trim_end())
                .unwrap_err()
                .contains("more than")
        );
    }
}
