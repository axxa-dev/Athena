//! `cargo xtask <task>`: the one place the project's checks and builds are spelled out. The shell
//! helpers (`check.sh`, `build.sh`) call this and keep no second copy of the commands.
//!
//! No task installs a prerequisite, fixes a file, adds an audit exception, commits, publishes or
//! deploys. A missing tool is an error that names it, never a silent skip.
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

const TASKS: &[(&str, &str)] = &[
    (
        "fmt",
        "rustfmt check of the whole workspace (changes nothing)",
    ),
    (
        "check",
        "compile every target, no lints: the quick check while writing",
    ),
    ("clippy", "lint every target, warnings denied"),
    (
        "test",
        "every test in its own process (nextest), then the documentation tests",
    ),
    (
        "audit",
        "dependency advisories, warnings denied, no exceptions",
    ),
    (
        "gate",
        "fmt, clippy, test and audit in that order, stopping at the first failure",
    ),
    (
        "build",
        "optimized `athena` command line; installs and deploys nothing",
    ),
    (
        "dist",
        "the computer's programs, optimized, as one archive for this system; publishes nothing",
    ),
    (
        "android-check",
        "Android-only code linted for the phones (warnings denied) and the app's JUnit tests; builds no package",
    ),
    (
        "android-dev",
        "debuggable APK for the phones (arm64), built fresh; installs nothing",
    ),
    (
        "android-release",
        "the APK people install (arm64), signed with the application's key and checked",
    ),
    (
        "android-play",
        "the bundle Google Play takes, signed with the upload key and checked",
    ),
];

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    eprintln!("+ {program} {}", args.join(" "));
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|error| format!("cannot execute {program}: {error} (is it installed?)"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
    }
}

fn cargo(args: &[&str]) -> Result<(), String> {
    run("cargo", args)
}

/// What the Android builds use under `ANDROID_HOME`: the NDK version the Gradle module names and the build tools that
/// align, sign and inspect a package.
const NDK: &str = "ndk/27.2.12479018";
const BUILD_TOOLS: &str = "build-tools/36.0.0";
/// The one ABI built: the phones Athena is tested on.
const ABI: &str = "arm64-v8a";
const PACKAGE: &str = "ro.athena";
/// The version every artifact carries: the workspace's.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The installed SDK and the environment every Android step runs in.
struct Android {
    sdk: String,
    environment: Vec<(&'static str, String)>,
}

impl Android {
    fn find() -> Result<Android, String> {
        let sdk = env::var("ANDROID_HOME").map_err(|_| {
            "set ANDROID_HOME to the installed Android SDK; prerequisites are never installed"
                .to_owned()
        })?;
        let ndk = format!("{sdk}/{NDK}");
        let environment = vec![
            ("ANDROID_HOME", sdk.clone()),
            ("ANDROID_NDK_HOME", ndk.clone()),
            ("ANDROID_NDK", ndk),
            ("CARGO_TARGET_DIR", "target/android".to_owned()),
            // The version name Gradle writes into the package: the workspace's, never a second copy.
            ("ATHENA_VERSION", VERSION.to_owned()),
        ];
        Ok(Android { sdk, environment })
    }

    fn environment(&self) -> Vec<(&str, &str)> {
        self.environment
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect()
    }

    /// A program of the build tools (`apksigner`, `zipalign`, `aapt2`).
    fn tool(&self, name: &str) -> String {
        format!("{}/{BUILD_TOOLS}/{name}", self.sdk)
    }

    /// Rust for the phones, optimized, staged where Gradle packages it from. The library as it was linked, with its
    /// symbols: the packaged one is stripped, and a crash written as library+offset (athena-android/src/crash.rs) is read
    /// back into functions and lines with this one.
    fn native(&self) -> Result<PathBuf, String> {
        // cargo-ndk's -o copies unrelated .so files left by previous builds too. Stage only this target.
        // With its symbols, unlike the computer's programs (`strip = true` in the workspace's release profile).
        self.ndk(&[
            "build",
            "--locked",
            "--release",
            "--config",
            "profile.release.strip=\"debuginfo\"",
            "-p",
            "athena-android",
        ])?;
        // Gradle tracks this file as an input and strips symbols when packaging the library.
        let linked =
            PathBuf::from("target/android/aarch64-linux-android/release/libathena_android.so");
        let abi = Path::new("target/android/app-jni").join(ABI);
        std::fs::create_dir_all(&abi).map_err(|e| e.to_string())?;
        std::fs::copy(&linked, abi.join("libathena_android.so")).map_err(|e| e.to_string())?;
        stage_engine_java()?;
        Ok(linked)
    }

    /// `cargo <args>` for the phones' ABI through cargo-ndk, which names the NDK's compilers and linker.
    fn ndk(&self, args: &[&str]) -> Result<(), String> {
        let mut all = vec!["ndk", "--platform", "30", "-t", ABI];
        all.extend(args);
        run_with("cargo", &all, &self.environment())
    }

    fn gradle(&self, tasks: &[&str]) -> Result<(), String> {
        let mut args = vec!["android/gradlew", "--project-dir", "android", "--no-daemon"];
        args.extend(tasks);
        run_with("sh", &args, &self.environment())
    }
}

/// Gradle compiles the engine's activity class from the same `xen-ui` version the native library was built with: the
/// class is copied from the resolved package, never kept in this repository.
fn stage_engine_java() -> Result<(), String> {
    let metadata = output_of("cargo", &["metadata", "--format-version", "1", "--locked"])?;
    let metadata: serde_json::Value =
        serde_json::from_str(&metadata).map_err(|error| format!("cargo metadata: {error}"))?;
    let source = engine_package_directory(&metadata)?.join("android/java");
    let destination = Path::new("target/android/xen-java");
    if destination.exists() {
        std::fs::remove_dir_all(destination)
            .map_err(|error| format!("{}: {error}", destination.display()))?;
    }
    let mut pending = vec![source.clone()];
    let mut copied = 0;
    while let Some(folder) = pending.pop() {
        let entries =
            std::fs::read_dir(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        for entry in entries {
            let path = entry
                .map_err(|error| format!("{}: {error}", folder.display()))?
                .path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "java")
            {
                let relative = path
                    .strip_prefix(&source)
                    .map_err(|error| error.to_string())?;
                let target = destination.join(relative);
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| format!("{}: {error}", parent.display()))?;
                }
                std::fs::copy(&path, &target)
                    .map_err(|error| format!("{}: {error}", target.display()))?;
                copied += 1;
            }
        }
    }
    if copied == 0 {
        return Err(format!("no Java source in {}", source.display()));
    }
    Ok(())
}

/// The folder of the one `xen-ui` package in `cargo metadata`'s output.
fn engine_package_directory(metadata: &serde_json::Value) -> Result<PathBuf, String> {
    let mut manifests = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|package| package["name"] == "xen-ui")
        .filter_map(|package| package["manifest_path"].as_str());
    match (manifests.next(), manifests.next()) {
        (Some(manifest), None) => Path::new(manifest)
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| format!("xen-ui manifest has no folder: {manifest}")),
        (None, _) => Err("the build resolves no xen-ui package".into()),
        (Some(_), Some(_)) => Err("the build resolves more than one xen-ui package".into()),
    }
}

/// What the host gate cannot see: `athena-android` and the Android branches of `athena-ui` linted for the phones' target,
/// and the app's JUnit tests on the engine activity of the resolved `xen-ui`. Nothing is packaged or signed.
fn android_check() -> Result<(), String> {
    let android = Android::find()?;
    android.ndk(&[
        "clippy",
        "--locked",
        "-p",
        "athena-android",
        "--",
        "-D",
        "warnings",
    ])?;
    stage_engine_java()?;
    android.gradle(&[":app:testDebugUnitTest"])
}

/// A debuggable APK for the phones, from a fresh build. Rust is built optimized for arm64 (the phones Athena is tested
/// on); Gradle only packages what was just built and refuses to run without it. Nothing is installed or signed with a
/// release key: Gradle's own debug signer is used.
fn android_dev() -> Result<(), String> {
    let android = Android::find()?;
    let linked = android.native()?;
    let built = Path::new("target/android/gradle/app/outputs/apk/debug/app-debug.apk");
    android.gradle(&["assembleDebug", ":api:assembleRelease"])?;
    if !built.is_file() {
        return Err("the build returned success but produced no APK; nothing staged".into());
    }
    let output = Path::new("target/distribution/android/debug");
    std::fs::create_dir_all(output).map_err(|e| e.to_string())?;
    std::fs::copy(built, output.join("athena-debug.apk")).map_err(|e| e.to_string())?;
    let sdk = output.join("sdk");
    std::fs::create_dir_all(&sdk).map_err(|e| e.to_string())?;
    for (source, name) in [
        (
            "target/android/gradle/api/outputs/aar/api-release.aar",
            "athena-api.aar",
        ),
        ("LICENSE", "LICENSE"),
        ("NOTICE", "NOTICE"),
    ] {
        std::fs::copy(source, sdk.join(name)).map_err(|e| format!("{source}: {e}"))?;
    }
    // The probe is a development tool that knocks at the broker the way a foreign app would; it is staged beside the app.
    let probe = Path::new("target/android/gradle/probe/outputs/apk/debug/probe-debug.apk");
    std::fs::copy(probe, output.join("athena-probe-debug.apk")).map_err(|e| e.to_string())?;
    // The development clients of the Shizuku and Stellar APIs are built on the upstream libraries, unmodified, and staged the same way;
    // the one of Athena's own API on its client library (`android/api`).
    for (module, name) in [
        ("client-shizuku", "athena-client-shizuku-debug.apk"),
        ("client-stellar", "athena-client-stellar-debug.apk"),
        ("client-athena", "athena-client-athena-debug.apk"),
    ] {
        let built = format!("target/android/gradle/{module}/outputs/apk/debug/{module}-debug.apk");
        std::fs::copy(&built, output.join(name)).map_err(|e| format!("{built}: {e}"))?;
    }
    stage_symbols(&linked, output)?;
    eprintln!("APK: {}", output.join("athena-debug.apk").display());
    Ok(())
}

fn stage_symbols(linked: &Path, output: &Path) -> Result<(), String> {
    let symbols = output.join("symbols");
    std::fs::create_dir_all(&symbols).map_err(|e| e.to_string())?;
    std::fs::copy(linked, symbols.join("libathena_android.so")).map_err(|e| e.to_string())?;
    Ok(())
}

/// The value of an environment variable a release cannot be made without; `why` says what it is.
fn required(name: &str, why: &str) -> Result<String, String> {
    env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("set {name}: {why}"))
}

/// The build number of a release: the Android version code. Android installs a package only over a lower one, so every
/// release has a greater number than the one before.
fn build_number() -> Result<u32, String> {
    let text = required(
        "ATHENA_BUILD_NUMBER",
        "the release's build number (the Android version code), a whole number of at least 1",
    )?;
    match text.parse::<u32>() {
        Ok(number) if number >= 1 && number.to_string() == text => Ok(number),
        _ => Err(format!(
            "ATHENA_BUILD_NUMBER is `{text}`: a whole number of at least 1, written plainly"
        )),
    }
}

/// The lines of `text` that start with `prefix`, without it.
fn lines_after<'a>(text: &'a str, prefix: &str) -> Vec<&'a str> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix(prefix))
        .collect()
}

/// The SHA-256 of each certificate that signed the APK, as `apksigner verify --print-certs` says them.
fn apk_signers(printed: &str) -> Vec<String> {
    printed
        .lines()
        .filter_map(|line| {
            let (signer, digest) = line.split_once(" certificate SHA-256 digest: ")?;
            signer
                .starts_with("Signer #")
                .then(|| digest.trim().to_owned())
        })
        .collect()
}

/// The package people install: not debuggable, built fresh, signed here with the application's own key and checked before
/// it is staged. Gradle packages it unsigned and never sees a key.
///
/// The key is a keystore outside the repository, named by `ATHENA_ANDROID_KEYSTORE`; `apksigner` reads its password from
/// `ATHENA_ANDROID_KEYSTORE_PASSWORD` itself, so it is on no command line. `ATHENA_ANDROID_KEY_ALIAS` names the key when the
/// keystore holds several. `ATHENA_ANDROID_SIGNER_SHA256`, when set, is the certificate the package must be signed by: a
/// release made with any other key is refused.
fn android_release() -> Result<(), String> {
    let build = build_number()?;
    let keystore = required(
        "ATHENA_ANDROID_KEYSTORE",
        "the keystore that holds the application's signing key",
    )?;
    required(
        "ATHENA_ANDROID_KEYSTORE_PASSWORD",
        "the keystore's password (read by apksigner from the environment)",
    )?;
    if !Path::new(&keystore).is_file() {
        return Err("ATHENA_ANDROID_KEYSTORE does not name a file".into());
    }
    let android = Android::find()?;
    let linked = android.native()?;
    android.gradle(&[":app:assembleRelease"])?;
    let unsigned =
        "target/android/gradle/app/outputs/apk/release/app-release-unsigned.apk".to_owned();
    if !Path::new(&unsigned).is_file() {
        return Err("the build returned success but produced no APK; nothing staged".into());
    }
    let output = Path::new("target/distribution/android/release");
    std::fs::create_dir_all(output).map_err(|e| e.to_string())?;
    let apk = output.join(format!("athena-{VERSION}-{build}-{ABI}.apk"));
    let apk_text = apk.to_str().ok_or("the APK path is not UTF-8")?;
    let mut sign = vec![
        "sign",
        "--ks",
        keystore.as_str(),
        "--ks-pass",
        "env:ATHENA_ANDROID_KEYSTORE_PASSWORD",
        // The signature that travels beside the package (`.idsig`) is for incremental installs from a computer only.
        "--v4-signing-enabled",
        "false",
    ];
    let alias = env::var("ATHENA_ANDROID_KEY_ALIAS")
        .ok()
        .filter(|a| !a.is_empty());
    if let Some(alias) = &alias {
        sign.extend(["--ks-key-alias", alias.as_str()]);
    }
    sign.extend(["--out", apk_text, unsigned.as_str()]);
    run(&android.tool("apksigner"), &sign)?;

    // What was signed is what is published: checked as a stranger would check it.
    run(
        &android.tool("zipalign"),
        &["-c", "-P", "16", "4", apk_text],
    )?;
    let printed = output_of(
        &android.tool("apksigner"),
        &["verify", "--print-certs", apk_text],
    )?;
    let signers = apk_signers(&printed);
    let [signer] = signers.as_slice() else {
        return Err(format!(
            "the APK has {} signers, not one; nothing is published",
            signers.len()
        ));
    };
    if let Some(expected) = env::var("ATHENA_ANDROID_SIGNER_SHA256")
        .ok()
        .filter(|e| !e.is_empty())
        && !expected.eq_ignore_ascii_case(signer)
    {
        let _ = std::fs::remove_file(&apk);
        return Err(format!(
            "the APK is signed by {signer}, not by the application's key {expected}; it was removed"
        ));
    }
    let badging = output_of(&android.tool("aapt2"), &["dump", "badging", apk_text])?;
    let identity =
        format!("package: name='{PACKAGE}' versionCode='{build}' versionName='{VERSION}'");
    if !badging.starts_with(&identity) {
        return Err(format!(
            "the APK is not `{identity}`: {}",
            badging.lines().next().unwrap_or_default()
        ));
    }
    if badging.lines().any(|line| line == "application-debuggable") {
        return Err("the release APK is debuggable".into());
    }
    if lines_after(&badging, "native-code: ") != [format!("'{ABI}'")] {
        return Err(format!("the APK does not carry {ABI} alone"));
    }
    stage_symbols(&linked, output)?;
    eprintln!("signer SHA-256: {signer}");
    eprintln!("APK: {}", apk.display());
    Ok(())
}

/// The bundle Google Play takes, signed with the upload key: Google signs what phones install with the app signing key
/// it keeps (Play App Signing), so this key only proves who uploads.
///
/// The key is in the PKCS#12 keystore `ATHENA_PLAY_UPLOAD_KEYSTORE` under the alias `upload`; `jarsigner` reads its
/// password from `ATHENA_PLAY_UPLOAD_KEYSTORE_PASSWORD` itself. The bundle is not part of a GitHub release.
fn android_play() -> Result<(), String> {
    let build = build_number()?;
    let keystore = required(
        "ATHENA_PLAY_UPLOAD_KEYSTORE",
        "the PKCS#12 keystore that holds the Play upload key under the alias `upload`",
    )?;
    required(
        "ATHENA_PLAY_UPLOAD_KEYSTORE_PASSWORD",
        "the upload keystore's password (read by jarsigner from the environment)",
    )?;
    if !Path::new(&keystore).is_file() {
        return Err("ATHENA_PLAY_UPLOAD_KEYSTORE does not name a file".into());
    }
    let android = Android::find()?;
    let linked = android.native()?;
    android.gradle(&[":app:bundleRelease"])?;
    let built = Path::new("target/android/gradle/app/outputs/bundle/release/app-release.aab");
    if !built.is_file() {
        return Err("the build returned success but produced no bundle; nothing staged".into());
    }
    let output = Path::new("target/distribution/android/play");
    std::fs::create_dir_all(output).map_err(|e| e.to_string())?;
    let bundle = output.join(format!("athena-{VERSION}-{build}.aab"));
    std::fs::copy(built, &bundle).map_err(|e| e.to_string())?;
    let bundle_text = bundle.to_str().ok_or("the bundle path is not UTF-8")?;
    let store = [
        "-storetype",
        "PKCS12",
        "-keystore",
        keystore.as_str(),
        "-storepass:env",
        "ATHENA_PLAY_UPLOAD_KEYSTORE_PASSWORD",
    ];
    let mut sign = vec!["-sigalg", "SHA256withRSA", "-digestalg", "SHA-256"];
    sign.extend(store);
    sign.extend([bundle_text, "upload"]);
    // jarsigner prints the certificate chain it used; only what went wrong is of interest.
    output_of("jarsigner", &sign)?;
    // The upload key is self-signed, which `-strict` refuses: the signature is checked, then that its signer is that key.
    output_of("jarsigner", &["-verify", bundle_text])?;
    let mut list = vec!["-list"];
    list.extend(store);
    list.extend(["-alias", "upload"]);
    let listed = output_of("keytool", &list)?;
    let wanted = listed
        .split_once("(SHA-256): ")
        .map(|(_, digest)| digest.trim().to_owned())
        .ok_or("keytool did not say the upload key's SHA-256")?;
    let printed = output_of("keytool", &["-printcert", "-jarfile", bundle_text])?;
    let signed_by = lines_after(&printed, "SHA256: ");
    let expected = env::var("ATHENA_PLAY_UPLOAD_SHA256").unwrap_or_default();
    let pinned = expected.is_empty()
        || expected
            .replace(':', "")
            .eq_ignore_ascii_case(&wanted.replace(':', ""));
    if !pinned || signed_by != [wanted.as_str()] {
        let _ = std::fs::remove_file(&bundle);
        return Err(
            "the bundle does not have the expected Play upload signer alone; it was removed".into(),
        );
    }
    stage_symbols(&linked, output)?;
    eprintln!("bundle: {}", bundle.display());
    Ok(())
}

/// The programs a computer runs, optimized, with the licence and notice, as one archive named for this system: what a
/// release carries for it. The same on Linux, Windows and macOS; `tar` is each system's own.
fn dist() -> Result<(), String> {
    cargo(&[
        "build",
        "--release",
        "--locked",
        "-p",
        "athena-app",
        "-p",
        "athena-desktop",
        "--bins",
    ])?;
    let built = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "target".into())
        .join("release");
    let system = format!("{}-{}", env::consts::OS, env::consts::ARCH);
    let stage = Path::new("target/distribution").join(&system);
    let folder = format!("athena-{VERSION}-{system}");
    let inside = stage.join(&folder);
    if inside.exists() {
        std::fs::remove_dir_all(&inside).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&inside).map_err(|e| e.to_string())?;
    for program in ["athena", "athena-desktop", "athena-daemon"] {
        let name = format!("{program}{}", env::consts::EXE_SUFFIX);
        std::fs::copy(built.join(&name), inside.join(&name)).map_err(|e| format!("{name}: {e}"))?;
    }
    for name in ["LICENSE", "NOTICE"] {
        std::fs::copy(name, inside.join(name)).map_err(|e| format!("{name}: {e}"))?;
    }
    let archive = format!("{folder}.tar.gz");
    let stage_text = stage.to_str().ok_or("the staging path is not UTF-8")?;
    run(
        "tar",
        &[
            "-czf",
            &format!("{stage_text}/{archive}"),
            "-C",
            stage_text,
            &folder,
        ],
    )?;
    eprintln!("archive: {}", stage.join(archive).display());
    Ok(())
}

/// Run `program` and give what it printed; what it printed is shown only when it fails.
fn output_of(program: &str, args: &[&str]) -> Result<String, String> {
    eprintln!("+ {program} {}", args.join(" "));
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("cannot execute {program}: {error} (is it installed?)"))?;
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        Ok(printed)
    } else {
        Err(format!(
            "{program} exited with {}: {printed}{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

fn run_with(program: &str, args: &[&str], environment: &[(&str, &str)]) -> Result<(), String> {
    eprintln!("+ {program} {}", args.join(" "));
    let status = Command::new(program)
        .args(args)
        .envs(environment.iter().copied())
        .status()
        .map_err(|error| format!("cannot execute {program}: {error} (is it installed?)"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
    }
}
fn task(name: &str) -> Result<(), String> {
    match name {
        "fmt" => cargo(&["fmt", "--all", "--", "--check"]),
        "check" => cargo(&["check", "--workspace", "--all-targets", "--locked"]),
        "clippy" => cargo(&[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ]),
        "test" => {
            // A test must not lean on what another left in the process, and nextest gives each its own.
            cargo(&["nextest", "run", "--workspace", "--locked"])?;
            cargo(&["test", "--workspace", "--doc", "--locked"])
        }
        "audit" => cargo(&["audit", "--deny", "warnings"]),
        "gate" => {
            for step in ["fmt", "clippy", "test", "audit"] {
                eprintln!("== {step}");
                task(step)?;
            }
            Ok(())
        }
        "build" => cargo(&["build", "--release", "--locked", "-p", "athena-app"]),
        "dist" => dist(),
        "android-check" => android_check(),
        "android-dev" => android_dev(),
        "android-release" => android_release(),
        "android-play" => android_play(),
        _ => Err(format!("unknown task `{name}`; run `cargo xtask help`")),
    }
}

fn main() -> ExitCode {
    let name = env::args().nth(1).unwrap_or_else(|| "help".into());
    if matches!(name.as_str(), "help" | "--help" | "-h") {
        println!("Usage: cargo xtask <task>\n");
        for (task, what) in TASKS {
            println!("  {task:<16} {what}");
        }
        return ExitCode::SUCCESS;
    }
    match task(&name) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::engine_package_directory;
    use serde_json::json;

    fn package(name: &str, manifest: &str) -> serde_json::Value {
        json!({ "name": name, "manifest_path": manifest })
    }

    #[test]
    fn the_engine_activity_comes_from_the_one_resolved_package() {
        let metadata = json!({ "packages": [
            package("xen-kit", "/registry/xen-kit-1/Cargo.toml"),
            package("xen-ui", "/registry/xen-ui-1/Cargo.toml"),
        ]});
        assert_eq!(
            engine_package_directory(&metadata).unwrap(),
            std::path::PathBuf::from("/registry/xen-ui-1")
        );
    }

    #[test]
    fn a_build_without_or_with_two_engines_is_refused() {
        let none = json!({ "packages": [package("xen-kit", "/registry/xen-kit-1/Cargo.toml")] });
        assert!(engine_package_directory(&none).is_err());
        let two = json!({ "packages": [
            package("xen-ui", "/registry/xen-ui-1/Cargo.toml"),
            package("xen-ui", "/registry/xen-ui-2/Cargo.toml"),
        ]});
        assert!(engine_package_directory(&two).is_err());
    }
}
