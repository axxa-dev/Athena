//! The report of a panic. Alone in its program: what is done at a panic belongs to the whole of it.
use incidents::{Folder, Kind, Program, watch_panics};

#[test]
fn a_report_has_the_place_and_the_fixed_words_and_never_the_others() {
    let data = tempfile::tempdir().unwrap();
    let folder = Folder::of(data.path());
    std::panic::set_hook(Box::new(|_| ()));
    watch_panics(Program { name: "window", version: "1.2.3" }, folder.clone(), |text| {
        text.push_str("Devices opened\n")
    });
    let of = |with: fn()| {
        std::thread::Builder::new().name("painter".into()).spawn(with).unwrap().join().unwrap_err();
        let newest = folder.reports().unwrap().remove(0);
        assert_eq!((newest.kind, newest.program.as_str()), (Kind::Panic, "window"));
        folder.read(&newest.name).unwrap()
    };
    let fixed = of(|| panic!("the list is empty"));
    let made = of(|| panic!("{} is not paired", std::hint::black_box("Ana's phone")));
    let _ = std::panic::take_hook();
    for text in [&fixed, &made] {
        assert!(text.contains("window 1.2.3") && text.contains("thread: painter"), "{text}");
        assert!(text.contains("panics.rs:") && text.contains("Devices opened"), "{text}");
    }
    assert!(fixed.contains("the list is empty"), "{fixed}");
    assert!(!made.contains("Ana") && !made.contains("paired"), "{made}");
    #[cfg(target_os = "linux")]
    assert!(fixed.lines().any(|line| line.contains("+0x") && line.contains("panics::")), "{fixed}");
}
