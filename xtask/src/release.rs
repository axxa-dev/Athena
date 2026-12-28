//! What a release is made of: which one it is, the programs of a computer in one archive, and the files of all systems under
//! their names, listed and signed. What an installed Athena believes of it is `athena-app`, `updates.rs`.
use std::{
    env,
    io::Write,
    path::{Path, PathBuf},
};
use updates::{
    Build, Kind,
    publish::{Built, archive, public_key, publish},
};

const PRODUCT: &str = "athena";
/// The key that signs the list of a release: 64 hexadecimal digits.
const KEY: &str = "ATHENA_UPDATE_KEY";

/// The release that is built: `ATHENA_RELEASE` is `dev.42`, its channel and its number, which counts all releases. Without
/// it a build is one made by hand, which has no newer ones.
pub fn which() -> Result<Option<Build>, String> {
    let Some(text) = env::var("ATHENA_RELEASE")
        .ok()
        .filter(|text| !text.is_empty())
    else {
        return Ok(None);
    };
    let build = Build::of(super::VERSION, Some(&text));
    let wrong = || {
        format!(
            "ATHENA_RELEASE is `{text}`: a channel (dev, pre, stable) and a number from 1, as `dev.42`"
        )
    };
    build.map(Some).ok_or_else(wrong)
}

/// The same for what cannot be made by hand.
pub fn required() -> Result<Build, String> {
    which()?.ok_or_else(|| "set ATHENA_RELEASE to the release this is, as `dev.42`".to_owned())
}

/// What the file of this build for a system is called.
pub fn name(system: &str, processor: &str, kind: Kind) -> Result<String, String> {
    Ok(match which()? {
        Some(build) => build.file(PRODUCT, system, processor, kind),
        None => format!(
            "{PRODUCT}-{}-{system}-{processor}{}",
            super::VERSION,
            kind.ending()
        ),
    })
}

/// The `programs` of this computer in `built`, with the licence and the notice, as one archive.
pub fn pack(built: &Path, programs: &[&str]) -> Result<PathBuf, String> {
    let (system, processor) = (env::consts::OS, env::consts::ARCH);
    let file = name(system, processor, Kind::Archive)?;
    let folder = file.trim_end_matches(Kind::Archive.ending());
    let read = |path: PathBuf| std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()));
    let mut files = Vec::new();
    for program in programs {
        let name = format!("{program}{}", env::consts::EXE_SUFFIX);
        files.push((name.clone(), read(built.join(name))?, true));
    }
    for name in ["LICENSE", "NOTICE"] {
        files.push((name.to_owned(), read(name.into())?, false));
    }
    let files = files
        .iter()
        .map(|(name, bytes, runs)| (name.as_str(), bytes.as_slice(), *runs));
    let packed = archive(folder, files).map_err(|e| e.to_string())?;
    let out = Path::new("target/distribution").join(format!("{system}-{processor}"));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    std::fs::write(out.join(&file), packed).map_err(|e| e.to_string())?;
    Ok(out.join(file))
}

/// `release-files OUT linux:x86_64:FILE…`: the files of a release in the folder `OUT`, under their names, with their list.
/// With the key in `ATHENA_UPDATE_KEY` the list is signed, and an installed Athena takes it.
pub fn files(arguments: &[String]) -> Result<(), String> {
    let usage = "release-files OUT SYSTEM:PROCESSOR:FILE…";
    let (out, files) = arguments.split_first().ok_or(usage)?;
    let files: Option<Vec<Built>> = files.iter().map(|file| Built::parse(file)).collect();
    let files = files.filter(|files| !files.is_empty()).ok_or(usage)?;
    let key = env::var(KEY).ok().filter(|key| !key.is_empty());
    let key = key.map(|key| read_key(&key)).transpose()?;
    publish(PRODUCT, required()?, key.as_ref(), &files, Path::new(out))
        .map_err(|e| e.to_string())?;
    if key.is_none() {
        eprintln!(
            "not signed: without {KEY} an installed Athena only says that this release is there"
        );
    }
    Ok(())
}

/// `update-key FILE`: a new key for one channel. The secret half goes to `FILE`, for this person alone; what is printed goes
/// into the program.
pub fn new_key(arguments: &[String]) -> Result<(), String> {
    let [path] = arguments else {
        return Err("update-key FILE".to_owned());
    };
    let mut secret = [0; 32];
    getrandom::fill(&mut secret).map_err(|e| e.to_string())?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let text: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
    let kept = options
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()));
    kept.map_err(|e| format!("{path}: {e}"))?;
    println!("{:?}", public_key(&secret));
    Ok(())
}

fn read_key(text: &str) -> Result<[u8; 32], String> {
    let text = text.trim();
    let digits = text.len() == 64 && text.bytes().all(|sign| sign.is_ascii_hexdigit());
    let mut key = [0; 32];
    for (n, byte) in key.iter_mut().enumerate().filter(|_| digits) {
        *byte = u8::from_str_radix(&text[2 * n..2 * n + 2], 16).map_err(|e| e.to_string())?;
    }
    digits
        .then_some(key)
        .ok_or_else(|| format!("{KEY} is no key: 64 hexadecimal digits"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_whole_or_not_at_all() {
        let text = "0f".repeat(32);
        assert_eq!(read_key(&format!("{text}\n")), Ok([15; 32]));
        for wrong in ["", &text[1..], &text.replace('f', "g")] {
            let refused = read_key(wrong).unwrap_err();
            assert!(!wrong.is_empty() || refused.contains("no key"));
            assert!(
                wrong.is_empty() || !refused.contains(wrong),
                "a secret is not repeated"
            );
        }
    }
}
