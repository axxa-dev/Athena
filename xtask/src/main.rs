//! `cargo xtask <task>`: the one place the project's checks and builds are spelled out. The shell
//! helpers (`check.sh`, `build.sh`) call this and keep no second copy of the commands.
//!
//! No task installs a prerequisite, fixes a file, adds an audit exception, commits, publishes or
//! deploys. A missing tool is an error that names it, never a silent skip.
mod extensions;
mod package;
mod release;

use languages::collect::{Found, Mark, Place};
use package::Module;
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
        "languages",
        "the sentences of the code gathered into languages/, and every language file and the offer brought up to date",
    ),
    (
        "languages-check",
        "whether languages/ is up to date and every translation fits its sentence (changes nothing)",
    ),
    (
        "extensions",
        "Athena's own extensions built, put together in target/extensions/, and each opened once in the sandbox",
    ),
    (
        "extensions-check",
        "lint, test, build and open them: what the gate does with them",
    ),
    (
        "gate",
        "fmt, languages-check, clippy, test, extensions-check and audit in that order, stopping at the first failure",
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
        "release-files",
        "OUT SYSTEM:PROCESSOR:FILE…: the files of a release under their names, with their signed list; publishes nothing",
    ),
    (
        "update-key",
        "FILE: a new key that signs releases; the secret half goes to FILE, the public one is printed",
    ),
    (
        "android-check",
        "Android-only code linted for the phones (warnings denied) and the app's Java tests; builds no package",
    ),
    (
        "android-dev",
        "[x86_64]: debuggable APK for the phones (arm64) or for an emulator, built fresh; installs nothing",
    ),
    (
        "android-trial",
        "[x86_64]: the same as another application, `ro.athena.trial`, for a phone where somebody uses Athena, or for an emulator; installs nothing",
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

/// What the Android builds use under `ANDROID_HOME`: the NDK, and the build tools that make,
/// align, sign and inspect a package.
const NDK: &str = "ndk/27.2.12479018";
const BUILD_TOOLS: &str = "build-tools/36.0.0";
/// A processor that packages are built for: Android's name of it, and that of Rust's target.
#[derive(Clone, Copy)]
struct Processor {
    abi: &'static str,
    target: &'static str,
}
/// That of the phones Athena is tested on, and of the bundle for Google Play.
const PHONES: Processor = Processor {
    abi: "arm64-v8a",
    target: "aarch64-linux-android",
};
/// That of an emulator on a computer and of the few devices with such a processor.
const EMULATOR: Processor = Processor {
    abi: "x86_64",
    target: "x86_64-linux-android",
};

impl Processor {
    /// What a published file calls it, which is what Rust does: the updater looks for that name.
    fn name(self) -> &'static str {
        self.target
            .split_once('-')
            .map_or(self.target, |(name, _)| name)
    }
}

/// The native library as it was linked, with its symbols.
struct Linked {
    library: PathBuf,
    processor: Processor,
}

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

    /// Rust for `processor`, optimized, with the symbols: the packaged library is stripped, and a crash written as
    /// library+offset (athena-android/src/crash.rs) is read back into functions and lines with this one.
    fn native(&self, processor: Processor) -> Result<Linked, String> {
        // With its symbols, unlike the computer's programs (`strip = true` in the workspace's release profile).
        self.ndk(
            processor,
            &[
                "build",
                "--locked",
                "--release",
                "--config",
                "profile.release.strip=\"debuginfo\"",
                "-p",
                "athena-android",
            ],
        )?;
        let library = format!(
            "target/android/{}/release/{}",
            processor.target,
            package::LIBRARY
        );
        Ok(Linked {
            library: library.into(),
            processor,
        })
    }

    /// `cargo <args>` for `processor` through cargo-ndk, which names the NDK's compilers and linker.
    fn ndk(&self, processor: Processor, args: &[&str]) -> Result<(), String> {
        let mut all = vec!["ndk", "--platform", "30", "-t", processor.abi];
        all.extend(args);
        run_with("cargo", &all, &self.environment())
    }
}

/// The engine's activity class, compiled from the same `xen-ui` version the native library was built with: from the
/// resolved package itself, never kept in this repository.
fn engine_java() -> Result<String, String> {
    let metadata = output_of("cargo", &["metadata", "--format-version", "1", "--locked"])?;
    let metadata: serde_json::Value =
        serde_json::from_str(&metadata).map_err(|error| format!("cargo metadata: {error}"))?;
    let source = engine_package_directory(&metadata)?.join("android/java");
    source
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "the path of the xen-ui package is not UTF-8".into())
}

/// Who a package of the app is for.
#[derive(Clone, Copy, PartialEq)]
enum For {
    /// Whoever works on it: debuggable, with a few classes and declarations of its own.
    Its,
    /// Everybody, who installs it by hand and the newer ones from inside.
    All,
    /// Google Play, which installs the newer ones itself and wants nobody else to.
    Play,
}

/// The Athena app.
fn app<'a>(
    sources: &'a [&'a str],
    native: Option<&'a Linked>,
    version_code: u32,
    whose: For,
) -> Module<'a> {
    let debuggable = whose == For::Its;
    Module {
        name: if debuggable { "app-debug" } else { "app" },
        package: PACKAGE,
        beside: None,
        manifest: "android/app/src/main/AndroidManifest.xml",
        overlay: match whose {
            For::Its => Some("android/app/src/debug/AndroidManifest.xml"),
            For::All => Some("android/app/src/release/AndroidManifest.xml"),
            For::Play => None,
        },
        sources,
        resources: Some("android/app/src/main/res"),
        libraries: Vec::new(),
        stubs: Some("android/stubs/src/main"),
        native,
        version_code,
        debuggable,
    }
}

const APP: &str = "android/app/src/main";
/// Athena's own API: its interfaces, which the privileged process implements, and the client library made of them.
const API: &str = "android/api/src/main";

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
/// and the app's Java tests on the engine activity of the resolved `xen-ui`. Nothing is packaged or signed.
fn android_check() -> Result<(), String> {
    let android = Android::find()?;
    android.ndk(
        PHONES,
        &[
            "clippy",
            "--locked",
            "-p",
            "athena-android",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    let engine = engine_java()?;
    android.test(
        &Module {
            name: "app-test",
            ..app(
                &[APP, "android/app/src/debug", API, &engine],
                None,
                1,
                For::Its,
            )
        },
        &[
            "android/app/src/test/java",
            "android/app/src/testDebug/java",
        ],
    )
}

/// The processor that was said after the name of a task: none is that of the phones.
fn processor_asked() -> Result<Processor, String> {
    match arguments().as_slice() {
        [] => Ok(PHONES),
        [abi] if *abi == EMULATOR.abi => Ok(EMULATOR),
        other => Err(format!("nothing is built for {}", other.join(" "))),
    }
}

/// The debuggable APK as another application, for a phone where somebody uses Athena (Android has one code for a package,
/// whoever's profile it is in) or for an emulator, when its processor is said.
fn android_trial() -> Result<(), String> {
    let android = Android::find()?;
    let linked = android.native(processor_asked()?)?;
    let output = Path::new("target/distribution/android/trial");
    std::fs::create_dir_all(output).map_err(|e| e.to_string())?;
    let engine = engine_java()?;
    let apk = output.join("athena-trial.apk");
    android.debug(
        &Module {
            name: "app-trial",
            beside: Some((&format!("{PACKAGE}.trial"), "Athena trial")),
            ..app(
                &[APP, "android/app/src/debug", API, &engine],
                Some(&linked),
                1,
                For::Its,
            )
        },
        &apk,
    )?;
    eprintln!("APK: {}", apk.display());
    Ok(())
}

/// A debuggable APK for the phones, or for an emulator, from a fresh build with Rust optimized. Nothing is installed or
/// signed with a release key: the computer's own Android debug key signs it.
fn android_dev() -> Result<(), String> {
    let android = Android::find()?;
    let linked = android.native(processor_asked()?)?;
    let output = Path::new("target/distribution/android/debug");
    let sdk = output.join("sdk");
    std::fs::create_dir_all(&sdk).map_err(|e| e.to_string())?;
    let engine = engine_java()?;
    android.debug(
        &app(
            &[APP, "android/app/src/debug", API, &engine],
            Some(&linked),
            development_version_code()?,
            For::Its,
        ),
        &output.join("athena-debug.apk"),
    )?;
    android.archive("api", API, &sdk.join("athena-api.aar"))?;
    for name in ["LICENSE", "NOTICE"] {
        std::fs::copy(name, sdk.join(name)).map_err(|e| format!("{name}: {e}"))?;
    }
    // Development tools, staged beside the app. The probe knocks at the broker the way a foreign app would. The clients of
    // the Shizuku and Stellar APIs are built on the upstream libraries, unmodified; the one of Athena's own API on its
    // client library (`android/api`).
    for (module, package, api) in [
        ("probe", "ro.athena.probe", None),
        ("client-athena", "ro.athena.clientathena", Some(API)),
        ("client-shizuku", "ro.athena.clientshizuku", None),
        ("client-stellar", "ro.athena.clientstellar", None),
    ] {
        let source = format!("android/{module}/src/main");
        let folder = format!("android/{module}/libraries");
        let libraries = package::libraries(&folder)?;
        // Stellar's licence does not let this repository carry its library: only a computer that has it builds that client.
        if module == "client-stellar" && libraries.is_empty() {
            eprintln!("{module}: NOT built, {folder} is empty (docs/architecture.md)");
            continue;
        }
        let sources: Vec<&str> = [Some(source.as_str()), api].into_iter().flatten().collect();
        android.debug(
            &Module {
                name: module,
                package,
                beside: None,
                manifest: &format!("{source}/AndroidManifest.xml"),
                overlay: None,
                sources: &sources,
                resources: None,
                libraries,
                stubs: None,
                native: None,
                version_code: 1,
                debuggable: true,
            },
            &output.join(format!("athena-{module}-debug.apk")),
        )?;
    }
    stage_symbols(&linked, output)?;
    eprintln!("APK: {}", output.join("athena-debug.apk").display());
    Ok(())
}

/// A local development package has no build number: its version code only has to be accepted over what a phone holds, which
/// `./dev.sh deploy` says in ATHENA_ANDROID_VERSION_CODE.
fn development_version_code() -> Result<u32, String> {
    match env::var("ATHENA_ANDROID_VERSION_CODE") {
        Ok(text) => text
            .parse()
            .map_err(|_| format!("ATHENA_ANDROID_VERSION_CODE is `{text}`: not a version code")),
        Err(_) => Ok(1),
    }
}

fn stage_symbols(linked: &Linked, output: &Path) -> Result<(), String> {
    let symbols = output.join("symbols");
    std::fs::create_dir_all(&symbols).map_err(|e| e.to_string())?;
    std::fs::copy(&linked.library, symbols.join(package::LIBRARY)).map_err(|e| e.to_string())?;
    Ok(())
}

/// The value of an environment variable a release cannot be made without; `why` says what it is.
fn required(name: &str, why: &str) -> Result<String, String> {
    env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("set {name}: {why}"))
}

/// The number of the release that is built, which is the Android version code: Android installs a package only over a lower
/// one, so every release has a greater number than the one before.
fn build_number() -> Result<u32, String> {
    let number = release::required()?.number;
    u32::try_from(number).map_err(|_| format!("Android has no version code {number}"))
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

/// The packages people install, built fresh, signed here with the application's own key and checked before they are staged:
/// for each processor the usual one, and beside it a debuggable one (`-debug`) for whoever looks for a fault. One key and one
/// version code, so either installs over the other and keeps everything. The key is seen by `apksigner` alone.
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
    let engine = engine_java()?;
    let output = Path::new("target/distribution/android/release");
    // What another build left here would be published with this one.
    if output.exists() {
        std::fs::remove_dir_all(output).map_err(|e| e.to_string())?;
    }
    for processor in [PHONES, EMULATOR] {
        let linked = android.native(processor)?;
        let symbols = output.join(processor.name());
        stage_symbols(&linked, &symbols)?;
        let usual = release::name("android", processor.name(), updates::Kind::Package)?;
        let debug = usual.replace(".apk", "-debug.apk");
        for (whose, own, name) in [
            (For::All, "android/app/src/release", usual),
            (For::Its, "android/app/src/debug", debug),
        ] {
            let sources = [APP, own, API, &engine];
            let unsigned = android.unsigned(&app(&sources, Some(&linked), build, whose))?;
            let apk = output.join(name);
            sign_release(&android, &keystore, &unsigned, &apk)?;
            check_release(&android, &apk, build, processor, whose == For::Its)?;
            eprintln!("APK: {}", apk.display());
        }
    }
    Ok(())
}

/// Signs a package with the application's own key.
fn sign_release(
    android: &Android,
    keystore: &str,
    unsigned: &str,
    apk: &Path,
) -> Result<(), String> {
    let apk_text = apk.to_str().ok_or("the APK path is not UTF-8")?;
    let mut sign = vec![
        "sign",
        "--ks",
        keystore,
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
    sign.extend(["--out", apk_text, unsigned]);
    run(&android.tool("apksigner"), &sign)
}

/// What was signed is what is published: checked as a stranger would check it.
fn check_release(
    android: &Android,
    apk: &Path,
    build: u32,
    processor: Processor,
    debuggable: bool,
) -> Result<(), String> {
    let apk_text = apk.to_str().ok_or("the APK path is not UTF-8")?;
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
        let _ = std::fs::remove_file(apk);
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
    if badging.lines().any(|line| line == "application-debuggable") != debuggable {
        return Err(format!("{apk_text} must say debuggable: {debuggable}"));
    }
    let abi = processor.abi;
    if lines_after(&badging, "native-code: ") != [format!("'{abi}'")] {
        return Err(format!("the APK does not carry {abi} alone"));
    }
    eprintln!("signer SHA-256: {signer}");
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
    let mut android = Android::find()?;
    // Such an Athena looks for no newer one itself.
    android
        .environment
        .push(("ATHENA_STORE", "play".to_owned()));
    let linked = android.native(PHONES)?;
    let output = Path::new("target/distribution/android/play");
    std::fs::create_dir_all(output).map_err(|e| e.to_string())?;
    let bundle = output.join(format!("athena-{VERSION}-{build}.aab"));
    let engine = engine_java()?;
    android.bundle(
        &app(
            &[APP, "android/app/src/release", API, &engine],
            Some(&linked),
            build,
            For::Play,
        ),
        &bundle,
    )?;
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
/// release carries for it. The same on Linux, Windows and macOS.
fn dist() -> Result<(), String> {
    let mut packages = vec!["-p", "athena-app", "-p", "athena-desktop"];
    packages.extend(["-p", "athena-plugin-runtime"]);
    let mut programs = vec![
        "athena",
        "athena-desktop",
        "athena-daemon",
        "athena-wasm-host",
    ];
    // What watches the others for crashes, where that can be done.
    if cfg!(target_os = "linux") {
        packages.extend(["-p", "athena-diag"]);
        programs.push("athena-diag");
    }
    let mut build = vec!["build", "--release", "--locked"];
    build.extend(packages);
    build.push("--bins");
    cargo(&build)?;
    let built = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "target".into())
        .join("release");
    let archive = release::pack(&built, &programs)?;
    eprintln!("archive: {}", archive.display());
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

/// How the code writes a sentence: in Rust, with a short name in the interface, and in Java.
const MARKS: [Mark; 3] = [
    Mark {
        name: "sentence!",
        text: 0,
        several: Some(1),
    },
    Mark {
        name: "t!",
        text: 0,
        several: Some(1),
    },
    Mark {
        name: "Words.of",
        text: 1,
        several: None,
    },
];

/// The sentences of the Rust and Java code in these folders.
fn sentences(folders: &[PathBuf]) -> Result<Found, String> {
    let found = Found::read(Path::new(""), folders, &MARKS).map_err(|error| error.to_string())?;
    if !found.unread.is_empty() {
        let unread = found.unread.join("\n  ");
        return Err(format!(
            "these say no text where they stand, so nobody can translate it:\n  {unread}"
        ));
    }
    Ok(found)
}

/// Gathers what the code says to a person, and brings the files of the languages up to date with that. With `check` nothing
/// is written, and what would be is an error.
fn languages(check: bool) -> Result<(), String> {
    let said = |error: std::io::Error| error.to_string();
    let mut folders = vec![PathBuf::from("android/app/src/main/java")];
    for entry in std::fs::read_dir("crates").map_err(said)? {
        folders.push(entry.map_err(said)?.path().join("src"));
    }
    folders.sort();
    let found = sentences(&folders)?;
    let place = Place {
        template: PathBuf::from("languages/messages.pot"),
        files: Path::new("languages").join(VERSION),
        release: VERSION.to_owned(),
        made: "Gathered from the code by `cargo xtask languages`.".to_owned(),
        sums: true,
    };
    let report = place.update(&found, check)?;
    println!("{} sentences", found.sentences.len());
    for (language, translated, sentences) in report.languages {
        println!("{language}: {translated} of {sentences}");
    }
    if !report.wrong.is_empty() {
        return Err(report.wrong.join("\n"));
    }
    let mut written: Vec<_> = report
        .written
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    written.extend(extensions::languages(check)?);
    match (check, written.is_empty()) {
        (true, false) => Err(format!(
            "run `cargo xtask languages`: out of date are {}",
            written.join(", ")
        )),
        _ => Ok(()),
    }
}

/// What was said after the name of the task.
fn arguments() -> Vec<String> {
    env::args().skip(2).collect()
}

fn task(name: &str) -> Result<(), String> {
    match name {
        "fmt" => {
            cargo(&["fmt", "--all", "--", "--check"])?;
            extensions::cargo("fmt", &["--all", "--", "--check"])
        }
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
        "languages" => languages(false),
        "languages-check" => languages(true),
        "extensions" => extensions::make(),
        "extensions-check" => extensions::check(),
        "gate" => {
            for step in [
                "fmt",
                "languages-check",
                "clippy",
                "test",
                "extensions-check",
                "audit",
            ] {
                eprintln!("== {step}");
                task(step)?;
            }
            Ok(())
        }
        "build" => cargo(&["build", "--release", "--locked", "-p", "athena-app"]),
        "dist" => dist(),
        "release-files" => release::files(&arguments()),
        "update-key" => release::new_key(&arguments()),
        "android-check" => android_check(),
        "android-dev" => android_dev(),
        "android-trial" => android_trial(),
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
