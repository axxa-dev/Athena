//! Android packages from the Android SDK's own programs and the JDK, with no build system and nothing downloaded:
//! `aapt2` for resources and the manifest, `aidl` for the interfaces, `javac` and `d8` for the Java, `jar` for the archive,
//! `zipalign` and `apksigner` for the finished package.
use crate::{Android, output_of, run};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// The platform everything is compiled against, and the oldest Android it runs on (30 is also what `Android::ndk` names).
const PLATFORM: &str = "platforms/android-36";
const TARGET_SDK: &str = "36";
const MIN_SDK: &str = "30";
/// Every file inside a package carries the same time, so that the same sources make the same package.
const DATE: &str = "--date=1981-01-01T01:01:02Z";
pub const LIBRARY: &str = "libathena_android.so";

/// One package: an app, or its variant.
pub struct Module<'a> {
    /// The folder of its intermediate files, under `target/android/package`.
    pub name: &'a str,
    /// The application id, which is also the namespace of its classes and resources.
    pub package: &'a str,
    /// Another application id and name, for a phone where the person uses the application itself.
    pub beside: Option<(&'a str, &'a str)>,
    pub manifest: &'a str,
    /// A manifest laid over the main one: what only this variant declares.
    pub overlay: Option<&'a str>,
    /// Folders of Java and of AIDL.
    pub sources: &'a [&'a str],
    pub resources: Option<&'a str>,
    /// Class archives packaged with it.
    pub libraries: Vec<PathBuf>,
    /// Compiled against and not packaged: the running system has the real classes.
    pub stubs: Option<&'a str>,
    /// Its symbols stay out of the package.
    pub native: Option<&'a crate::Linked>,
    pub version_code: u32,
    pub debuggable: bool,
}

impl Android {
    fn platform(&self) -> String {
        format!("{}/{PLATFORM}/android.jar", self.sdk)
    }

    /// The package, aligned and not signed.
    pub fn unsigned(&self, module: &Module) -> Result<String, String> {
        let work = work(module.name)?;
        let base = format!("{work}/base.apk");
        self.link(module, &work, &base, &[])?;
        let content = self.content(module, &work, "")?;
        // Stored, not compressed: Android maps the code and the library straight from the package.
        add(&base, &content, &["--no-compress"])?;
        let aligned = format!("{work}/unsigned.apk");
        run(
            &self.tool("zipalign"),
            &["-f", "-P", "16", "4", &base, &aligned],
        )?;
        Ok(aligned)
    }

    /// The package signed with this computer's Android debug key, the one every Android tool signs development builds
    /// with: a phone takes an update only from the key it already knows.
    pub fn debug(&self, module: &Module, output: &Path) -> Result<(), String> {
        let unsigned = self.unsigned(module)?;
        let keystore = debug_keystore()?;
        run(
            &self.tool("apksigner"),
            &[
                "sign",
                "--ks",
                &keystore,
                "--ks-pass",
                "pass:android",
                "--ks-key-alias",
                "androiddebugkey",
                "--v1-signing-enabled",
                "false",
                "--v4-signing-enabled",
                "false",
                "--out",
                text(output)?,
                &unsigned,
            ],
        )
    }

    /// The bundle Google Play takes, not signed, made by Google's `bundletool`.
    pub fn bundle(&self, module: &Module, output: &Path) -> Result<(), String> {
        let bundletool = bundletool()?;
        let work = work(module.name)?;
        let linked = format!("{work}/base.apk");
        self.link(module, &work, &linked, &["--proto-format"])?;
        let base = format!("{work}/base");
        create(&base)?;
        run("unzip", &["-q", &linked, "-d", &base])?;
        create(&format!("{base}/manifest"))?;
        rename(
            &format!("{base}/AndroidManifest.xml"),
            &format!("{base}/manifest/AndroidManifest.xml"),
        )?;
        let content = self.content(module, &work, "dex/")?;
        let zip = format!("{work}/base.zip");
        run(
            "jar",
            &[
                "--create",
                "--no-manifest",
                DATE,
                "--file",
                &zip,
                "-C",
                &base,
                ".",
            ],
        )?;
        add(&zip, &content, &[])?;
        // The packages Play makes of it read the library in place, on 16 KB pages, as the one from `unsigned` does; what is
        // compressed already is not compressed again.
        let config = format!("{work}/bundle.json");
        write(
            &config,
            r#"{
  "optimizations": {
    "uncompressNativeLibraries": {"enabled": true, "alignment": "PAGE_ALIGNMENT_16K"},
    "storeArchive": {"enabled": true}
  },
  "compression": {"uncompressedGlob": ["**.png", "**.webp"]}
}"#,
        )?;
        let modules = format!("--modules={zip}");
        let config = format!("--config={config}");
        let output = format!("--output={}", text(output)?);
        let mut args = vec!["-jar", &bundletool, "build-bundle", "--overwrite"];
        args.extend([modules.as_str(), &config, &output]);
        // The library with its symbols, which phones never get: Play reads crash reports back into functions with it.
        let symbols;
        if let Some(linked) = module.native {
            symbols = format!(
                "--metadata-file=com.android.tools.build.debugsymbols/{}/{LIBRARY}.sym:{}",
                linked.processor.abi,
                text(&linked.library)?
            );
            args.push(&symbols);
        }
        run("java", &args)
    }

    /// The client library of Athena's own API as an Android archive (AAR), the form other apps include.
    pub fn archive(&self, name: &str, source: &str, output: &Path) -> Result<(), String> {
        let work = work(name)?;
        let classes = self.classes(&work, &[source], &[])?;
        let inside = format!("{work}/aar");
        let metadata = "META-INF/com/android/build/gradle";
        create(&format!("{inside}/{metadata}"))?;
        copy(
            &format!("{source}/AndroidManifest.xml"),
            &format!("{inside}/AndroidManifest.xml"),
        )?;
        copy(&classes, &format!("{inside}/classes.jar"))?;
        // It has no resources; the file is required all the same.
        write(&format!("{inside}/R.txt"), "")?;
        write(
            &format!("{inside}/{metadata}/aar-metadata.properties"),
            &format!("aarFormatVersion=1.0\naarMetadataVersion=1.0\nminCompileSdk={TARGET_SDK}\n"),
        )?;
        run(
            "jar",
            &[
                "--create",
                "--no-manifest",
                DATE,
                "--file",
                text(output)?,
                "-C",
                &inside,
                ".",
            ],
        )
    }

    /// Compile `module` with the tests in `tests` and run every `*Test` class of them on this computer.
    pub fn test(&self, module: &Module, tests: &[&str]) -> Result<(), String> {
        let work = work(module.name)?;
        self.link(module, &work, &format!("{work}/base.apk"), &[])?;
        let mut sources = module.sources.to_vec();
        let generated = format!("{work}/resources");
        sources.push(&generated);
        sources.extend(tests);
        let mut path = module.libraries.clone();
        path.extend(self.stubs(module, &work)?);
        let classes = self.classes(&work, &sources, &path)?;
        let mut names = Vec::new();
        for folder in tests {
            for file in files(Path::new(folder), "java")? {
                let class = file.strip_prefix(folder).map_err(|e| e.to_string())?;
                let class = text(class)?
                    .trim_end_matches(".java")
                    .replace(['/', '\\'], ".");
                if class.ends_with("Test") && !class.ends_with(".Test") {
                    names.push(class);
                }
            }
        }
        path.insert(0, classes.into());
        path.push(self.platform().into());
        let path = class_path(&path)?;
        let mut args = vec!["-ea", "-cp", &path, "ro.athena.check.Run"];
        args.extend(names.iter().map(String::as_str));
        run("java", &args)
    }

    /// The manifest and the resources as `output`, and the Java that names them in `resources` of the work folder.
    fn link(
        &self,
        module: &Module,
        work: &str,
        output: &str,
        extra: &[&str],
    ) -> Result<(), String> {
        let overlay = module.overlay.map(read).transpose()?;
        let mut merged =
            merged_manifest(&read(module.manifest)?, overlay.as_deref(), module.package)
                .map_err(|error| format!("{}: {error}", module.manifest))?;
        if let Some((id, name)) = module.beside {
            merged = named_beside(&merged, module.package, id, name);
        }
        let manifest = format!("{work}/AndroidManifest.xml");
        write(&manifest, &merged)?;
        let generated = format!("{work}/resources");
        create(&generated)?;
        let aapt2 = self.tool("aapt2");
        let platform = self.platform();
        let code = module.version_code.to_string();
        let mut args = vec![
            "link",
            "-I",
            &platform,
            "--manifest",
            &manifest,
            "--min-sdk-version",
            MIN_SDK,
            "--target-sdk-version",
            TARGET_SDK,
            "--version-code",
            &code,
            "--version-name",
            crate::VERSION,
            "--java",
            &generated,
            "-o",
            output,
        ];
        if module.debuggable {
            args.push("--debug-mode");
        }
        if let Some((id, _)) = module.beside {
            args.extend(["--rename-manifest-package", id]);
        }
        args.extend(extra);
        let compiled = format!("{work}/resources.zip");
        if let Some(resources) = module.resources {
            run(&aapt2, &["compile", "--dir", resources, "-o", &compiled])?;
            args.push(&compiled);
        }
        run(&aapt2, &args)
    }

    /// The code and the native library of `module` in one folder, laid out as in a package, the code under `code`.
    fn content(&self, module: &Module, work: &str, code: &str) -> Result<String, String> {
        let generated = format!("{work}/resources");
        let mut sources = module.sources.to_vec();
        sources.push(&generated);
        let stubs = self.stubs(module, work)?;
        let mut path = module.libraries.clone();
        path.extend(stubs.clone());
        let classes = self.classes(work, &sources, &path)?;

        let content = format!("{work}/content");
        let dex = format!("{content}/{code}");
        create(&dex)?;
        let platform = self.platform();
        let mode = if module.debuggable {
            "--debug"
        } else {
            "--release"
        };
        let mut args = vec![
            mode,
            "--min-api",
            MIN_SDK,
            "--lib",
            &platform,
            "--output",
            &dex,
        ];
        if let Some(stubs) = &stubs {
            args.extend(["--classpath", text(stubs)?]);
        }
        args.push(&classes);
        for library in &module.libraries {
            args.push(text(library)?);
        }
        run(&self.tool("d8"), &args)?;

        if let Some(linked) = module.native {
            let folder = format!("{content}/lib/{}", linked.processor.abi);
            create(&folder)?;
            run(
                &self.strip()?,
                &[
                    "--strip-unneeded",
                    "-o",
                    &format!("{folder}/{LIBRARY}"),
                    text(&linked.library)?,
                ],
            )?;
        }
        Ok(content)
    }

    /// The Java and the AIDL of `sources`, compiled against the platform and `path` into one class archive.
    fn classes(&self, work: &str, sources: &[&str], path: &[PathBuf]) -> Result<String, String> {
        let generated = format!("{work}/interfaces");
        create(&generated)?;
        let mut java = Vec::new();
        let mut interfaces = Vec::new();
        let mut folders = Vec::new();
        for folder in sources {
            java.extend(files(Path::new(folder), "java")?);
            let aidl = files(Path::new(folder), "aidl")?;
            if !aidl.is_empty() {
                folders.push(format!("{folder}/aidl"));
                interfaces.extend(aidl);
            }
        }
        if !interfaces.is_empty() {
            let framework = format!("{}/{PLATFORM}/framework.aidl", self.sdk);
            let mut args = vec!["--lang=java", "-p", &framework, "-o", &generated];
            for folder in &folders {
                args.extend(["-I", folder]);
            }
            for file in &interfaces {
                args.push(text(file)?);
            }
            run(&self.tool("aidl"), &args)?;
        }
        java.extend(files(Path::new(&generated), "java")?);

        let list = format!("{work}/sources.txt");
        let mut lines = String::new();
        for file in &java {
            lines.push_str(&format!("\"{}\"\n", text(file)?.replace('\\', "/")));
        }
        write(&list, &lines)?;
        let folder = format!("{work}/classes");
        create(&folder)?;
        let mut path = path.to_vec();
        path.push(self.platform().into());
        run(
            "javac",
            &[
                "--release",
                "17",
                "-encoding",
                "UTF-8",
                "-g",
                "-proc:none",
                "-nowarn",
                "-cp",
                &class_path(&path)?,
                "-d",
                &folder,
                &format!("@{list}"),
            ],
        )?;
        let archive = format!("{work}/classes.jar");
        run(
            "jar",
            &[
                "--create",
                "--no-manifest",
                DATE,
                "--file",
                &archive,
                "-C",
                &folder,
                ".",
            ],
        )?;
        Ok(archive)
    }

    fn stubs(&self, module: &Module, work: &str) -> Result<Option<PathBuf>, String> {
        let Some(source) = module.stubs else {
            return Ok(None);
        };
        let work = format!("{work}/stubs");
        create(&work)?;
        Ok(Some(self.classes(&work, &[source], &[])?.into()))
    }

    /// The NDK's `llvm-strip`: the one of the one computer the NDK was installed for.
    fn strip(&self) -> Result<String, String> {
        let hosts = format!("{}/{}/toolchains/llvm/prebuilt", self.sdk, crate::NDK);
        fs::read_dir(&hosts)
            .map_err(|error| format!("{hosts}: {error}"))?
            .filter_map(|host| Some(host.ok()?.path().join("bin/llvm-strip")))
            .find(|program| program.is_file())
            .and_then(|program| program.to_str().map(str::to_owned))
            .ok_or_else(|| format!("no llvm-strip under {hosts}"))
    }
}

/// The main manifest with the overlay's declarations in it, the package named, `${applicationId}` filled in, and the native
/// library read from inside the package. The overlay adds, it does not change: attributes of `<application>` it names must be
/// absent from the main one, and what is inside or before its `<application>` goes to the same place of the main one. It may
/// have none, and declare only what stands before it.
fn merged_manifest(main: &str, overlay: Option<&str>, package: &str) -> Result<String, String> {
    let (head, attributes, inside) = split_manifest(main)?;
    let (more_head, more_attributes, more_inside) =
        overlay.map(split_overlay).transpose()?.unwrap_or_default();
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <manifest xmlns:android=\"http://schemas.android.com/apk/res/android\" package=\"{package}\">\
         {head}{more_head}<application android:extractNativeLibs=\"false\"{attributes}{more_attributes}>\
         {inside}{more_inside}</application>\n</manifest>\n"
    )
    .replace("${applicationId}", package))
}

/// What Android lets only one application have is that of `id`, and its name says which of the two it is.
fn named_beside(manifest: &str, package: &str, id: &str, name: &str) -> String {
    let authority = |of: &str| format!("android:authorities=\"{of}.");
    manifest
        .replace(&authority(package), &authority(id))
        .replace(
            "android:label=\"Athena\"",
            &format!("android:label=\"{name}\""),
        )
}

fn split_overlay(text: &str) -> Result<(&str, &str, &str), String> {
    if text.contains("<application") {
        return split_manifest(text);
    }
    let parts = || {
        let (_, manifest) = text.split_once("<manifest")?;
        let (head, end) = manifest.split_once('>')?.1.split_once("</manifest>")?;
        end.trim().is_empty().then_some((head, "", ""))
    };
    parts().ok_or_else(|| "an overlay that is not one <manifest>".to_owned())
}

/// What a manifest has before `<application>`, that element's attributes, and what is inside it.
fn split_manifest(text: &str) -> Result<(&str, &str, &str), String> {
    let parts = || {
        let (_, manifest) = text.split_once("<manifest")?;
        let (_, manifest) = manifest.split_once('>')?;
        let (head, application) = manifest.split_once("<application")?;
        let (attributes, application) = application.split_once('>')?;
        let (inside, end) = application.split_once("</application>")?;
        (end.trim() == "</manifest>").then_some((head, attributes, inside))
    };
    parts().ok_or_else(|| "not one <manifest> that ends with its one <application>".to_owned())
}

/// Android's own debug key of this computer, made as the Android tools make it when there is none yet.
fn debug_keystore() -> Result<String, String> {
    let folder = env::var("ANDROID_USER_HOME")
        .or_else(|_| env::var("HOME").map(|home| format!("{home}/.android")))
        .map_err(|_| "neither ANDROID_USER_HOME nor HOME says where the debug key is")?;
    let keystore = format!("{folder}/debug.keystore");
    if !Path::new(&keystore).is_file() {
        create(&folder)?;
        output_of(
            "keytool",
            &[
                "-genkeypair",
                "-keystore",
                &keystore,
                "-storepass",
                "android",
                "-keypass",
                "android",
                "-alias",
                "androiddebugkey",
                "-dname",
                "C=US, O=Android, CN=Android Debug",
                "-keyalg",
                "RSA",
                "-keysize",
                "2048",
                "-validity",
                "10950",
            ],
        )?;
    }
    Ok(keystore)
}

/// Where `scripts/install-ci-tools.sh bundletool` puts it, after comparing it with its pinned digest.
fn bundletool() -> Result<String, String> {
    let root = env::var("CARGO_INSTALL_ROOT")
        .or_else(|_| env::var("CARGO_HOME"))
        .or_else(|_| env::var("HOME").map(|home| format!("{home}/.cargo")))
        .map_err(|_| "HOME is not set")?;
    let path = format!("{root}/bin/bundletool.jar");
    if Path::new(&path).is_file() {
        Ok(path)
    } else {
        Err(format!(
            "{path} is missing: `scripts/install-ci-tools.sh bundletool` installs it"
        ))
    }
}

/// An empty folder for the intermediate files of `name`.
fn work(name: &str) -> Result<String, String> {
    let work = format!("target/android/package/{name}");
    if Path::new(&work).exists() {
        fs::remove_dir_all(&work).map_err(|error| format!("{work}: {error}"))?;
    }
    create(&work)?;
    Ok(work)
}

/// Put every file of `folder` in the archive, under its path in the folder.
fn add(archive: &str, folder: &str, how: &[&str]) -> Result<(), String> {
    let mut args = vec!["--update", "--no-manifest", DATE, "--file", archive];
    args.extend(how);
    let mut names = Vec::new();
    for extension in ["dex", "so"] {
        for file in files(Path::new(folder), extension)? {
            let name = file.strip_prefix(folder).map_err(|e| e.to_string())?;
            names.push(text(name)?.to_owned());
        }
    }
    for name in &names {
        args.extend(["-C", folder, name]);
    }
    run("jar", &args)
}

/// The class archives of the Android libraries (AAR) and the plain ones (JAR) kept in `folder`; none without the folder.
pub fn libraries(folder: &str) -> Result<Vec<PathBuf>, String> {
    if !Path::new(folder).is_dir() {
        return Ok(Vec::new());
    }
    let unpacked = format!("target/android/package/{folder}");
    create(&unpacked)?;
    let mut found = files(Path::new(folder), "jar")?;
    for library in files(Path::new(folder), "aar")? {
        let name = library.file_stem().unwrap_or_default().to_string_lossy();
        let classes = format!("{unpacked}/{name}");
        run(
            "unzip",
            &["-qo", text(&library)?, "classes.jar", "-d", &classes],
        )?;
        found.push(format!("{classes}/classes.jar").into());
    }
    Ok(found)
}

/// Every file under `folder` with this extension, in one order on every computer.
fn files(folder: &Path, extension: &str) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_owned()];
    while let Some(folder) = pending.pop() {
        let failed = |error| format!("{}: {error}", folder.display());
        for entry in fs::read_dir(&folder).map_err(failed)? {
            let path = entry.map_err(failed)?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|its| its == extension) {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

fn class_path(entries: &[PathBuf]) -> Result<String, String> {
    let joined = env::join_paths(entries).map_err(|error| error.to_string())?;
    Ok(text(Path::new(&joined))?.to_owned())
}

fn text(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not UTF-8", path.display()))
}

fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
}

fn write(path: &str, content: &str) -> Result<(), String> {
    fs::write(path, content).map_err(|error| format!("{path}: {error}"))
}

fn create(folder: &str) -> Result<(), String> {
    fs::create_dir_all(folder).map_err(|error| format!("{folder}: {error}"))
}

fn copy(from: &str, to: &str) -> Result<(), String> {
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|error| format!("{from}: {error}"))
}

fn rename(from: &str, to: &str) -> Result<(), String> {
    fs::rename(from, to).map_err(|error| format!("{from}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::{merged_manifest, named_beside};

    const MAIN: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="one" />
    <application android:label="A">
        <provider android:authorities="${applicationId}.p" />
    </application>
</manifest>
"#;

    #[test]
    fn a_package_reads_its_library_in_place_and_knows_its_own_name() {
        let merged = merged_manifest(MAIN, None, "ro.example").unwrap();
        assert!(merged.contains(r#"package="ro.example">"#));
        assert!(
            merged.contains(r#"<application android:extractNativeLibs="false" android:label="A">"#)
        );
        assert!(merged.contains(r#"android:authorities="ro.example.p""#));
    }

    #[test]
    fn an_overlay_may_declare_nothing_of_the_application() {
        let overlay = "<manifest>\n<uses-permission android:name=\"two\" />\n</manifest>\n";
        let merged = merged_manifest(MAIN, Some(overlay), "ro.example").unwrap();
        let (head, _) = merged.split_once("<application").unwrap();
        assert!(head.contains("\"one\"") && head.contains("\"two\""));
        assert_eq!(merged.matches("</manifest>").count(), 1);
        assert!(merged_manifest(overlay, None, "ro.example").is_err());
    }

    #[test]
    fn an_overlay_adds_to_the_same_places() {
        let overlay = r#"<manifest xmlns:android="x"><queries /><application android:name=".D"><receiver /></application></manifest>"#;
        let merged = merged_manifest(MAIN, Some(overlay), "ro.example").unwrap();
        let place = |what: &str| merged.find(what).unwrap_or_else(|| panic!("no {what}"));
        assert!(place("<uses-permission") < place("<queries />"));
        assert!(place("<queries />") < place("<application"));
        assert!(merged.contains(r#"android:label="A" android:name=".D">"#));
        assert!(place("<provider") < place("<receiver />"));
        assert_eq!(merged.matches("</application>").count(), 1);
    }

    #[test]
    fn a_package_beside_the_persons_takes_nothing_that_android_gives_once() {
        let main = MAIN.replace(r#"label="A""#, r#"label="Athena""#);
        let merged = merged_manifest(&main, None, "ro.example").unwrap();
        let beside = named_beside(&merged, "ro.example", "ro.example.trial", "Trial");
        assert!(beside.contains(r#"android:authorities="ro.example.trial.p""#));
        assert!(beside.contains(r#"android:label="Trial""#));
        // Its classes are found under the name they were written in.
        assert!(beside.contains(r#"package="ro.example">"#));
    }

    #[test]
    fn a_manifest_of_another_shape_is_refused() {
        assert!(merged_manifest("<manifest></manifest>", None, "ro.example").is_err());
        let after = MAIN.replace("</manifest>", "<queries /></manifest>");
        assert!(merged_manifest(&after, None, "ro.example").is_err());
    }
}
