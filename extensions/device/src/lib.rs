//! How a device is doing, as its own programs say it. Whatever one does not say is left out.
use athena::{
    Button, Call, Denied, Does, Kind, Page, Part, Said, Screen, Sentence, Tone, run, sentence, size,
};

struct Overview {
    kind: Kind,
    parts: Vec<Part>,
}

athena::extension!(Overview);

impl Page for Overview {
    fn open(_: &str, device: Option<Kind>) -> Self {
        let mut page = Self {
            kind: device.unwrap_or(Kind::Computer),
            parts: Vec::new(),
        };
        page.look();
        page
    }

    fn heard(&mut self, _: Call) {
        self.look();
    }

    fn screen(&self) -> Screen {
        let mut parts = self.parts.clone();
        parts.push(Part::Buttons(vec![
            Button::new(sentence!("Look again"), Does::Tell("again".into())).main(),
            Button::new(sentence!("Copy it all"), Does::Copy(as_text(&self.parts))),
        ]));
        Screen {
            parts,
            ..Screen::default()
        }
    }
}

impl Overview {
    fn look(&mut self) {
        self.parts = match self.kind {
            Kind::Phone => phone(),
            Kind::Computer => computer(),
        }
        .unwrap_or_else(|denied| {
            vec![Part::Note {
                tone: Tone::Bad,
                text: athena::why(denied),
            }]
        });
        if self.parts.is_empty() {
            // Each question may have no answer on some device. None at all has a reason, when it cannot be asked.
            let asked = match self.kind {
                Kind::Phone => run("getprop", &[]),
                Kind::Computer => run("uname", &[]),
            };
            self.parts.push(match asked {
                Err(why) => Part::Note {
                    tone: Tone::Bad,
                    text: athena::why(why),
                },
                Ok(_) => Part::Note {
                    tone: Tone::Warn,
                    text: sentence!("This device does not say anything of itself this way.").into(),
                },
            });
        }
    }
}

/// What a program wrote, or nothing when the device has no such.
fn told(program: &str, arguments: &[&str]) -> Result<String, Denied> {
    match run(program, arguments) {
        Ok(ran) => Ok(ran.text().into_owned()),
        // The right is for all of them, so without it there is nothing more to ask.
        Err(right @ Denied::Right(_)) => Err(right),
        Err(_) => Ok(String::new()),
    }
}

/// Adds what is known, under a title.
fn add(
    parts: &mut Vec<Part>,
    title: Option<Sentence>,
    known: impl IntoIterator<Item = Option<Part>>,
) {
    let known: Vec<_> = known.into_iter().flatten().collect();
    if !known.is_empty() {
        parts.extend(title.map(|title| Part::Heading(title.into())));
        parts.extend(known);
    }
}

fn pair(name: Sentence, value: impl Into<Said>) -> Option<Part> {
    let value = value.into();
    (value != Said::default()).then(|| Part::Pair {
        name: name.into(),
        value,
    })
}

fn phone() -> Result<Vec<Part>, Denied> {
    let properties = told("getprop", &[])?;
    let property = |name: &str| {
        let line = properties.lines().find_map(|line| {
            line.strip_prefix('[')?
                .strip_prefix(name)?
                .strip_prefix("]: [")
        });
        line.and_then(|value| value.trim_end().strip_suffix(']'))
            .unwrap_or_default()
    };
    let (maker, model) = (
        property("ro.product.manufacturer"),
        property("ro.product.model"),
    );
    // Some put their own name before every model.
    let model = match model.to_lowercase().starts_with(&maker.to_lowercase()) {
        true => model.to_owned(),
        false => format!("{maker} {model}"),
    };
    let android = match (
        property("ro.build.version.release"),
        property("ro.build.version.sdk"),
    ) {
        ("", _) => Said::default(),
        (release, level) => {
            sentence!("{version}, API {level}", version = release, level = level).into()
        }
    };
    let (battery, storage) = (
        told("dumpsys", &["battery"])?,
        told("df", &["-k", "/data"])?,
    );
    let mut parts = Vec::new();
    add(
        &mut parts,
        None,
        [
            pair(sentence!("Model"), model.trim()),
            pair(sentence!("Android"), android),
            pair(
                sentence!("Security update"),
                property("ro.build.version.security_patch"),
            ),
            pair(sentence!("Chip"), property("ro.soc.model")),
            pair(
                sentence!("On for"),
                on_for(&told("cat", &["/proc/uptime"])?),
            ),
        ],
    );
    add(&mut parts, Some(sentence!("Battery")), power(&battery));
    add(
        &mut parts,
        Some(sentence!("Storage and memory")),
        [disk(sentence!("Storage"), &storage), memory()?],
    );
    Ok(parts)
}

fn computer() -> Result<Vec<Part>, Denied> {
    let system = told("uname", &["-sr"])?;
    let release = told("cat", &["/etc/os-release"])?;
    let name = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .unwrap_or_default();
    // A program begins in the home folder. That is the disk that fills up; `/` is a small image on some systems, always full.
    let storage = told("df", &["-Pk", "."])?;
    let mut parts = Vec::new();
    add(
        &mut parts,
        None,
        [
            pair(sentence!("System"), name.trim_matches('"')),
            pair(
                sentence!("Kernel"),
                if is_word(&system) { system.trim() } else { "" },
            ),
            pair(
                sentence!("On for"),
                on_for(&told("cat", &["/proc/uptime"])?),
            ),
        ],
    );
    add(
        &mut parts,
        Some(sentence!("Storage and memory")),
        [disk(sentence!("Storage"), &storage), memory()?],
    );
    Ok(parts)
}

/// Whether this is what a program says of the system, and not that there is no such program.
fn is_word(text: &str) -> bool {
    text.lines().count() == 1 && text.len() < 100 && !text.contains(':')
}

/// What `dumpsys battery` says.
fn power(text: &str) -> [Option<Part>; 4] {
    let value = |name: &str| {
        let mut lines = text.lines().filter_map(|line| line.trim().split_once(": "));
        lines
            .find(|(what, _)| *what == name)?
            .1
            .trim()
            .parse::<i64>()
            .ok()
    };
    let level = value("level")
        .zip(value("scale"))
        .filter(|(_, scale)| *scale > 0);
    let percent = level.map(|(level, scale)| (level * 100 / scale).clamp(0, 100) as u8);
    let state = match value("status") {
        Some(2) => sentence!("Charging").into(),
        Some(3 | 4) => sentence!("Not charging").into(),
        Some(5) => sentence!("Full").into(),
        _ => Said::default(),
    };
    let health = match value("health") {
        Some(2) => sentence!("Good").into(),
        Some(3) => sentence!("Too hot").into(),
        Some(4) => sentence!("Worn out").into(),
        Some(5) => sentence!("Its voltage is too high").into(),
        Some(7) => sentence!("Too cold").into(),
        _ => Said::default(),
    };
    let warmth = value("temperature").map(|tenths| format!("{:.1} °C", tenths as f64 / 10.));
    [
        percent.map(|percent| Part::Meter {
            name: sentence!("Charge").into(),
            value: format!("{percent}%").into(),
            percent,
        }),
        pair(sentence!("State"), state),
        pair(sentence!("Health"), health),
        pair(sentence!("Temperature"), warmth.unwrap_or_default()),
    ]
}

/// How full something is.
fn filled(name: Sentence, used: u64, all: u64) -> Option<Part> {
    let percent = used.checked_mul(100)?.checked_div(all)?.min(100) as u8;
    let value = sentence!("{used} of {all}", used = size(used), all = size(all)).into();
    Some(Part::Meter {
        name: name.into(),
        value,
        percent,
    })
}

/// The first disk `df` tells of, in blocks of a kibibyte. What nobody may use any more counts as used.
fn disk(name: Sentence, text: &str) -> Option<Part> {
    let mut numbers = text
        .lines()
        .nth(1)?
        .split_whitespace()
        .skip(1)
        .map(str::parse::<u64>);
    let (all, _, free) = (
        numbers.next()?.ok()?,
        numbers.next()?.ok()?,
        numbers.next()?.ok()?,
    );
    filled(
        name,
        all.checked_sub(free)?.checked_mul(1024)?,
        all.checked_mul(1024)?,
    )
}

fn memory() -> Result<Option<Part>, Denied> {
    let text = told("cat", &["/proc/meminfo"])?;
    let value = |name: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(name))?;
        line.trim()
            .strip_suffix(" kB")?
            .trim()
            .parse::<u64>()
            .ok()?
            .checked_mul(1024)
    };
    let (all, free) = (value("MemTotal:"), value("MemAvailable:"));
    Ok(all
        .zip(free)
        .and_then(|(all, free)| filled(sentence!("Memory"), all.checked_sub(free)?, all)))
}

/// Since when it is on, out of `/proc/uptime`: seconds.
fn on_for(text: &str) -> Said {
    let seconds = text
        .split('.')
        .next()
        .and_then(|seconds| seconds.trim().parse::<u64>().ok());
    match seconds {
        None => Said::default(),
        Some(seconds) if seconds >= 2 * 86_400 => {
            sentence!("{count} day", "{count} days", count = seconds / 86_400).into()
        }
        Some(seconds) if seconds >= 2 * 3600 => {
            sentence!("{count} hour", "{count} hours", count = seconds / 3600).into()
        }
        Some(seconds) => {
            sentence!("{count} minute", "{count} minutes", count = seconds / 60).into()
        }
    }
}

/// The same for somebody else to read: in English, as whoever helps with a device mostly does.
fn as_text(parts: &[Part]) -> String {
    let line = |part: &Part| match part {
        Part::Heading(title) => Some(format!("\n{title}\n")),
        Part::Pair { name, value } | Part::Meter { name, value, .. } => {
            Some(format!("{name}: {value}\n"))
        }
        _ => None,
    };
    parts.iter().filter_map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena::{Ran, trial};

    fn lines(screen: &Screen) -> String {
        as_text(&screen.parts)
    }

    fn on(kind: Kind, said: impl Fn(&str) -> Option<&'static str> + 'static) -> Overview {
        trial::open("overview", Some(kind), move |program, arguments| {
            let text = said(&format!("{program} {}", arguments.join(" ")));
            Ran {
                code: Some(if text.is_some() { 0 } else { 127 }),
                output: text.unwrap_or_default().into(),
                ..Ran::default()
            }
        })
    }

    #[test]
    fn a_phone_says_how_it_is() {
        let page = on(Kind::Phone, |line| {
            Some(match line {
                "getprop " => concat!(
                    "[ro.build.version.release]: [16]\n[ro.build.version.release_or_codename]: [no]\n",
                    "[ro.build.version.sdk]: [36]\n[ro.build.version.security_patch]: [2026-06-01]\n",
                    "[ro.product.manufacturer]: [Google]\n[ro.product.model]: [Pixel 8]\n[ro.soc.model]: [Tensor G3]\n"
                ),
                "dumpsys battery" => concat!(
                    "Current Battery Service state:\n  AC powered: false\n",
                    " Time when the latest updated value of the level was sent: +12d12h\n",
                    "  status: 3\n  health: 2\n  level: 20\n  scale: 100\n  temperature: 316\n"
                ),
                "df -k /data" => concat!(
                    "Filesystem       1K-blocks     Used Available Use% Mounted on\n",
                    "/dev/block/dm-55 232876876 92473136 140272668  40% /data/user/0\n"
                ),
                "cat /proc/meminfo" => {
                    "MemTotal:       11543760 kB\nMemFree:  382312 kB\nMemAvailable:    4232524 kB\n"
                }
                "cat /proc/uptime" => "1174319.00 6754262.15\n",
                _ => return None,
            })
        });
        assert_eq!(
            lines(&page.screen()),
            concat!(
                "Model: Google Pixel 8\nAndroid: 16, API 36\nSecurity update: 2026-06-01\nChip: Tensor G3\nOn for: 13 days\n",
                "\nBattery\nCharge: 20%\nState: Not charging\nHealth: Good\nTemperature: 31.6 °C\n",
                "\nStorage and memory\nStorage: 95 GB of 238 GB\nMemory: 7.5 GB of 12 GB\n"
            )
        );
        assert_eq!(page.screen().check(), Ok(()));
    }

    #[test]
    fn a_computer_says_what_it_can_and_one_that_says_nothing_is_told_of() {
        let linux = on(Kind::Computer, |line| {
            Some(match line {
                "uname -sr" => "Linux 7.3.8\n",
                "cat /etc/os-release" => "NAME=Fedora\nPRETTY_NAME=\"Fedora Linux 45\"\n",
                "df -Pk ." => {
                    "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda1 1000000 400000 500000 45% /\n"
                }
                "cat /proc/uptime" => "7300.5 1.0\n",
                _ => return None,
            })
        });
        assert_eq!(
            lines(&linux.screen()),
            "System: Fedora Linux 45\nKernel: Linux 7.3.8\nOn for: 2 hours\n\nStorage and memory\nStorage: 512 MB of 1.0 GB\n"
        );
        let silent = on(Kind::Computer, |_| None).screen();
        assert!(matches!(
            silent.parts[0],
            Part::Note {
                tone: Tone::Warn,
                ..
            }
        ));
    }
}
