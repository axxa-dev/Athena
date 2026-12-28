//! A release from the files that were built to the programs in their place.
#![cfg(all(feature = "programs", feature = "publish", unix))]
use std::{fs, io, os::unix::fs::PermissionsExt, path::Path};
use updates::{
    Build, Channel, Kind, NotReplaced, Programs, Publisher, Release, Signed,
    publish::{Built, public_key, publish},
};

const SECRET: [u8; 32] = [3; 32];
const FOLDER: &str = "app-0.2.0-dev.7-linux-x86_64";

/// What an archive holds: its path, what is in it, and whether it runs.
type Member<'a> = (&'a str, &'a str, bool);
fn archive(members: &[Member<'_>]) -> Vec<u8> {
    let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (path, text, runs) in members {
        let mut header = tar::Header::new_gnu();
        header.set_mode(if *runs { 0o755 } else { 0o644 });
        header.set_size(text.len() as u64);
        // Written as it is given: `append_data` would refuse a way out of the folder.
        header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
        header.set_cksum();
        archive.append(&header, text.as_bytes()).unwrap();
    }
    archive.into_inner().unwrap().finish().unwrap()
}
fn good() -> Vec<u8> {
    let path = |name: &str| format!("{FOLDER}/{name}");
    let (app, window, licence) = (path("app"), path("app-window"), path("LICENSE"));
    archive(&[(&app, "new app", true), (&window, "new window", true), (&licence, "new licence", false)])
}
/// The release that has these programs, as an application reads it.
fn released(home: &Path) -> Release {
    let built = home.join("built.tar.gz");
    fs::write(&built, good()).unwrap();
    let build = Build::parse("0.2.0-dev.7").unwrap();
    let out = home.join("out");
    let built = Built::parse(&format!("linux:x86_64:{}", built.display())).unwrap();
    publish("app", build, Some(&SECRET), &[built], &out).unwrap();
    let read = |name: &str| fs::read(out.join(name)).unwrap();
    assert_eq!(read(&format!("{FOLDER}.tar.gz")), good());
    let keys = vec![(Channel::Dev, public_key(&SECRET))].leak();
    let signed = Signed { list: read(updates::LIST), signature: read(updates::SIGNATURE) };
    Publisher { product: "app", keys }.open(&signed).unwrap()
}
/// A folder with the programs that run and something of another application.
fn installed(home: &Path) -> Programs {
    let folder = home.join("bin");
    fs::create_dir(&folder).unwrap();
    for (name, text) in [("app", "old app"), ("app-window", "old window"), ("other", "another's")] {
        fs::write(folder.join(name), text).unwrap();
    }
    Programs::beside(&folder.join("app")).unwrap()
}
fn there(home: &Path) -> Vec<(String, String)> {
    let files = fs::read_dir(home.join("bin")).unwrap().map(|file| file.unwrap().path());
    let mut files: Vec<_> = files
        .map(|path| (path.file_name().unwrap().to_str().unwrap().to_owned(), fs::read_to_string(&path).unwrap()))
        .collect();
    files.sort();
    files
}
fn as_text(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files.iter().map(|(name, text)| (name.to_string(), text.to_string())).collect()
}
const OLD: &[(&str, &str)] = &[("app", "old app"), ("app-window", "old window"), ("other", "another's")];

#[test]
fn the_programs_of_a_release_take_the_place_of_those_that_run() {
    let home = tempfile::tempdir().unwrap();
    let release = released(home.path());
    let programs = installed(home.path());
    assert_eq!(programs.kept_by(), None);
    assert_eq!(there(home.path()), as_text(OLD), "asking leaves nothing behind");
    let artifact = release.artifact("linux", "x86_64", Kind::Archive).unwrap();
    let running = fs::File::open(home.path().join("bin/app")).unwrap();
    programs.replace(good().as_slice(), artifact).unwrap();
    // The licence was not there, and the folder is another's too.
    assert_eq!(
        there(home.path()),
        as_text(&[("app", "new app"), ("app-window", "new window"), ("other", "another's")])
    );
    assert_eq!(io::read_to_string(running).unwrap(), "old app", "what runs goes on as it was started");
    let mode = fs::metadata(home.path().join("bin/app")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}

#[test]
fn an_archive_that_is_not_what_was_signed_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let release = released(home.path());
    let programs = installed(home.path());
    let artifact = release.artifact("linux", "x86_64", Kind::Archive).unwrap();
    let whole = [("app", "new app", true), ("app-window", "new window", true), ("LICENSE", "new licence", false)];
    let with = |more: Member<'static>| [whole.as_slice(), &[more]].concat();
    for (why, members) in [
        ("another program", vec![("app", "bad app", true), whole[1], whole[2]]),
        ("one is missing", vec![whole[0], whole[2]]),
        ("one more", with(("app-extra", "x", true))),
        ("one twice", with(("app", "new app", true))),
        ("a way out", with(("../app", "new app", true))),
        ("deeper", with(("a/b/app", "new app", true))),
        ("another's", with(("other", "mine", true))),
    ] {
        let refused = programs.replace(archive(&members).as_slice(), artifact);
        assert!(matches!(refused, Err(NotReplaced::Another)), "{why}: {refused:?}");
        assert_eq!(there(home.path()), as_text(OLD), "{why}");
    }
    let half = good();
    let refused = programs.replace(&half[..half.len() / 2], artifact);
    assert!(matches!(refused, Err(NotReplaced::Another)));
    assert_eq!(there(home.path()), as_text(OLD));
    // Without folders it is the same archive.
    programs.replace(archive(&whole).as_slice(), artifact).unwrap();
}

#[test]
fn what_cannot_take_its_place_puts_the_others_back() {
    let home = tempfile::tempdir().unwrap();
    let release = released(home.path());
    let programs = installed(home.path());
    // A folder stands where the second program goes.
    let window = home.path().join("bin/app-window");
    fs::remove_file(&window).unwrap();
    fs::create_dir(&window).unwrap();
    fs::write(window.join("inside"), "").unwrap();
    let artifact = release.artifact("linux", "x86_64", Kind::Archive).unwrap();
    let refused = programs.replace(good().as_slice(), artifact);
    assert!(matches!(refused, Err(NotReplaced::NotWritten(_))), "{refused:?}");
    assert_eq!(fs::read_to_string(home.path().join("bin/app")).unwrap(), "old app");
    assert!(window.join("inside").exists());
    let names = fs::read_dir(home.path().join("bin")).unwrap().map(|file| file.unwrap().file_name());
    assert_eq!(names.count(), 3, "nothing is left beside them");
}

#[test]
fn what_an_earlier_update_left_goes_and_nothing_of_another() {
    let home = tempfile::tempdir().unwrap();
    let programs = installed(home.path());
    let bin = home.path().join("bin");
    for name in [".app.before", ".app-window.new", ".other.before", ".apple"] {
        fs::write(bin.join(name), "").unwrap();
    }
    programs.tidy("app");
    assert_eq!(there(home.path()).len(), 5);
    assert!(bin.join(".other.before").exists() && bin.join(".apple").exists());
}

#[test]
fn a_folder_that_is_only_read_is_kept_by_somebody_else() {
    let home = tempfile::tempdir().unwrap();
    let programs = installed(home.path());
    let bin = home.path().join("bin");
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o555)).unwrap();
    let kept = programs.kept_by();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    // The administrator writes there all the same.
    if fs::metadata("/proc/self").is_ok_and(|own| std::os::unix::fs::MetadataExt::uid(&own) != 0) {
        assert_eq!(kept, Some(updates::Kept::System));
    }
}

#[test]
fn a_release_is_not_made_of_an_archive_that_would_be_refused() {
    let home = tempfile::tempdir().unwrap();
    let built = home.path().join("built.tar.gz");
    fs::write(&built, archive(&[("another-folder/app", "app", true)])).unwrap();
    let built = Built { system: "linux".into(), processor: "x86_64".into(), path: built };
    let build = Build::parse("0.2.0-dev.7").unwrap();
    let refused = publish("app", build, None, &[built], &home.path().join("out")).unwrap_err();
    assert!(refused.to_string().contains("only files in the folder"), "{refused}");
}
