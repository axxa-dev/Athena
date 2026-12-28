use super::*;
use athena::{Look, Ran, trial};
use std::{cell::RefCell, rc::Rc};

/// A phone with three apps, which notes everything it is asked to do beside listing them.
fn phone(asked: Rc<RefCell<Vec<String>>>) -> impl FnMut(&str, &[String]) -> Ran {
    let mut frozen = vec!["com.b"];
    move |program, arguments| {
        let line = format!("{program} {}", arguments.join(" "));
        let said = match line.as_str() {
            "pm list packages --user current -3" => "package:com.b\npackage:com.a\r\n".into(),
            "pm list packages --user current -s" => "package:android\n".into(),
            "pm list packages --user current -d" => frozen.iter().map(|name| format!("package:{name}\n")).collect(),
            "dumpsys diskstats" => concat!(
                "Latency: 1ms [512B Data Write]\n",
                "Package Names: [\"com.a\",\"com.b\",\"android\"]\n",
                "App Sizes: [1000,5000000,7]\nApp Data Sizes: [2000,0,0]\nCache Sizes: [300,0,0]\n"
            )
            .into(),
            "dumpsys package com.a" => concat!(
                "Packages:\n  Package [com.a] (1f):\n    versionCode=1 minSdk=30 targetSdk=36\n    versionName=2.0 beta\n",
                "    lastUpdateTime=2026-12-27 20:38:15\n    pkgFlags=[ SYSTEM HAS_CODE ]\n    User 0: installed=true\n",
                "      firstInstallTime=2026-01-02 02:14:06\n    User 11: installed=true\n",
                "      firstInstallTime=2026-05-05 02:14:06\n",
                "Hidden system packages:\n  Package [com.a] (2f):\n    versionName=1.0\n"
            )
            .into(),
            "dumpsys package com.gone" => "Unable to find package: com.gone\n".into(),
            _ => {
                asked.borrow_mut().push(line.clone());
                match line.as_str() {
                    "pm disable-user --user current com.a" => {
                        frozen.push("com.a");
                        "Package com.a new state: disabled-user\n".to_owned()
                    }
                    "pm uninstall --user current com.a" => "Failure [DELETE_FAILED_INTERNAL_ERROR]\n".to_owned(),
                    _ => String::new(),
                }
            }
        };
        Ran {
            code: Some(0),
            output: said.into_bytes(),
            ..Ran::default()
        }
    }
}

fn rows(screen: &Screen) -> Vec<(String, String)> {
    let row = |part: &Part| match part {
        Part::Row { title, detail, .. } => Some((
            title.to_string(),
            detail.as_ref().map(Said::to_string).unwrap_or_default(),
        )),
        _ => None,
    };
    screen.parts.iter().filter_map(row).collect()
}

fn note(screen: &Screen) -> Option<(Tone, String)> {
    match screen.parts.first() {
        Some(Part::Note { tone, text }) => Some((*tone, text.to_string())),
        _ => None,
    }
}

fn opened(asked: &Rc<RefCell<Vec<String>>>) -> Apps {
    trial::open::<Apps>("apps", Some(Kind::Phone), phone(asked.clone()))
}

fn row(name: &str, detail: &str) -> (String, String) {
    (name.into(), detail.into())
}

#[test]
fn the_apps_are_listed_found_and_put_in_order() {
    let mut page = opened(&Rc::default());
    assert_eq!(
        rows(&page.screen()),
        [row("com.a", "3.3 kB"), row("com.b", "5.0 MB, frozen")]
    );
    let turned = Call::Turned {
        id: LARGEST.into(),
        on: true,
    };
    assert_eq!(rows(&trial::tell(&mut page, turned))[0].0, "com.b");
    let written = |text: &str| Call::Written {
        id: "find".into(),
        text: text.into(),
    };
    assert_eq!(
        rows(&trial::tell(&mut page, written(" COM.A "))),
        [row("com.a", "3.3 kB")]
    );
    trial::tell(&mut page, written(""));
    let frozen = Call::Chosen {
        id: "which".into(),
        option: "frozen".into(),
    };
    assert_eq!(
        rows(&trial::tell(&mut page, frozen)),
        [row("com.b", "5.0 MB")]
    );
    // The order stays for the next time.
    assert_eq!(rows(&opened(&Rc::default()).screen())[0].0, "com.b");
}

#[test]
fn one_app_is_what_the_phone_says_of_the_version_that_is_used() {
    let mut page = opened(&Rc::default());
    let screen = trial::tell(&mut page, Call::Pressed("open:com.a".into()));
    let pairs: Vec<_> = (screen.parts.iter())
        .filter_map(|part| match part {
            Part::Pair { name, value } => Some(format!("{name}: {value}")),
            _ => None,
        })
        .collect();
    assert_eq!(
        pairs,
        [
            "Version: 2.0 beta",
            "Installed on: 2026-01-02",
            "Updated on: 2026-12-27",
            "Made for Android API: 36",
            "The app itself: 1.0 kB",
            "What it keeps: 2.0 kB",
            "What it can fetch again: 300 B"
        ]
    );
    assert!(screen.back && screen.check().is_ok());
    assert!(!trial::tell(&mut page, Call::Back).back);
    let gone = trial::tell(&mut page, Call::Pressed("open:com.gone".into()));
    assert_eq!(
        note(&gone),
        Some((Tone::Bad, "com.gone is not on the phone any more.".into()))
    );
}

#[test]
fn what_is_done_is_done_to_the_app_that_is_looked_at_and_its_outcome_is_the_phones() {
    let asked = Rc::default();
    let mut page = opened(&asked);
    trial::tell(&mut page, Call::Pressed("uninstall".into()));
    assert!(asked.borrow().is_empty());
    trial::tell(&mut page, Call::Pressed("open:com.a".into()));
    let frozen = trial::tell(
        &mut page,
        Call::Turned {
            id: "frozen".into(),
            on: true,
        },
    );
    assert_eq!(note(&frozen), Some((Tone::Good, "com.a is frozen.".into())));
    assert!(
        frozen
            .parts
            .iter()
            .any(|part| matches!(part, Part::Switch { on: true, .. }))
    );
    // `pm` ends well and says that it did not work.
    let kept = trial::tell(&mut page, Call::Pressed("uninstall".into()));
    assert_eq!(
        note(&kept),
        Some((
            Tone::Bad,
            "The phone says: Failure [DELETE_FAILED_INTERNAL_ERROR]".into()
        ))
    );
    assert!(kept.back);
    trial::tell(&mut page, Call::Pressed("stop".into()));
    assert_eq!(
        *asked.borrow(),
        [
            "pm disable-user --user current com.a",
            "pm uninstall --user current com.a",
            "am force-stop --user current com.a"
        ]
    );
    // Athena asks before whatever cannot be undone.
    let asks = |part: &Part| matches!(part, Part::Buttons(buttons) if buttons.iter().all(|button| button.look == Look::Danger));
    assert_eq!(kept.parts.iter().filter(|part| asks(part)).count(), 1);
}
