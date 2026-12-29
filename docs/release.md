# Releasing Athena

How a release is made, what signs it, and what has to exist before the first one. Nothing here runs by itself: a release
is asked for by a person, and its last step, publishing, is a person's too.

## What a release is

| Artifact | Made by | Signed with |
| --- | --- | --- |
| `athena-<release>-android-<processor>.apk` (`aarch64`, `x86_64`) | `cargo xtask android-release` | The application's signing key (`apksigner`, scheme 3: the oldest Android it installs on is 11, which reads it). |
| `athena-<release>-android-<processor>-debug.apk` (`aarch64`, `x86_64`) | The same command | The same key, and an attestation of the build. Debuggable: for whoever looks for a fault. |
| `athena-<release>-linux-x86_64.tar.gz` | `cargo xtask dist` on Linux | Through the list. |
| `athena-<release>-windows-x86_64.tar.gz` | `cargo xtask dist` on Windows | Through the list. |
| `athena-<release>-linux-x86_64.AppImage` | `scripts/build-appimage.py`, from the Linux archive | An attestation of the build. |
| `athena-<release>-linux-x86_64.flatpak` | `scripts/build-flatpak.py`, from the Linux archive | An attestation of the build. |
| `athena-<release>-macos-<processor>.zip` (`aarch64`, `x86_64`) | `cargo xtask dist` on a Mac, then `scripts/package-macos.py` | An attestation of the build. Sealed without a certificate, not notarized. |
| `SHA256SUMS` | `cargo xtask release-files` | The update key of the channel, in `SHA256SUMS.sig`: 64 bytes, Ed25519. |
| `athena-<version>-<build>.aab` (Google Play only) | `cargo xtask android-play` | The Play upload key (`jarsigner`); Google signs what phones install. |

`<release>` is `<version>-<channel>.<build>`, as `0.1.0-dev.42`, which the build is told in `ATHENA_RELEASE=dev.42`. Without it
a build is one made by hand: it is named for its version alone, and never looks for a newer one.

The list has the SHA-256 of each file and of each program in an archive, in the form that `sha256sum --check` reads. It is
what an installed Athena trusts: it takes a file only if the list, signed for its channel, names it, whatever GitHub says.
Its text is signed after the line `athena-sums-v1`, so a signature of anything else is not one of a release.

The debuggable APKs, the AppImage, the Flatpak and the macOS application are not on the list, since an installed Athena is never replaced with
one: it says that there is a newer release, and the person fetches it. Which build made a file is told by
`gh attestation verify FILE --repo axxa-dev/Athena`.

What each can do differs:

| | Starts with the session | `athena` in a terminal | Terminal and `adb` |
| --- | --- | --- | --- |
| AppImage | Yes: the entry starts the image, so it stays where it is | A link to the image named `athena` | The computer's |
| Flatpak | No, and it says so | `flatpak run --command=athena dev.axxa.Athena` | The computer's, started outside the sandbox (`crates/athena-net/src/outside.rs`). For this it may start any program there |

The archives hold `athena`, `athena-desktop`, `athena-daemon`, `athena-wasm-host`, on Linux `athena-diag`, `LICENSE` and `NOTICE`. The version is the workspace's
(`Cargo.toml`), with no second copy in the Android sources. The **build number** is the Android version code: Android
installs a package only over a lower one, so every release has a greater number than the one before, whatever its
channel. A local development package has no build number: `./dev.sh deploy` reads the version code each selected phone
holds and builds with at least the highest (`ATHENA_ANDROID_VERSION_CODE`), so it installs over a release without being
one.

## The workflows

| Workflow | When | What |
| --- | --- | --- |
| `ci.yml` | Push to `main`, pull requests to `main` or `dev`, manual | `cargo xtask gate` and `android-check`, on three machines at once: formatting, Clippy and RustSec; tests; the Android check. Fork revisions need a maintainer's `run:ci` label. Only main saves the cache. |
| `security.yml` | Push to `main`, dependency pull requests, daily and manual | RustSec, licences and sources against the lockfile. Daily and manual runs also check a disposable dependency update. |
| `windows.yml` | On request, or called by a release build | The Windows archive, as an artifact of the run. Publishes nothing. |
| `macos.yml` | On request, or called by a release build | The macOS application for both kinds of Mac, as artifacts of the run. Publishes nothing. |
| `release.yml` (Release build) | On request only, from `main` | The chosen programs of one build number: Linux archive, AppImage and Flatpak, Android package (signed, checked), Windows archive, macOS application, the Play bundle, and `SHA256SUMS` once Linux, Android and Windows are built. A macOS that did not build holds nothing back. Publishes nothing; files are kept 14 days. |
| `release-deploy.yml` (Release deployment) | On request only, from `main` | Sends a release build where it is asked: a published GitHub release `v<version>-<channel>.<build>`, Google Play testing, or both (the default). Each waits for the owner's approval. |

A release is made in two steps: run **Release build** with a channel (`dev`, `pre`, `stable`; only `stable` is a normal
release, the others are marked pre-release) and a build number, which must be greater than the highest released one;
then **Release deployment** with the same two, where the owner approves each destination: open the run, **Review
deployments**, **Approve and deploy**. Until then nothing is sent. Publishing a `dev` release removes the older `dev` releases and their
tags (`scripts/prune-dev-releases.py`); `pre` and `stable` ones stay. The platforms build at once, and "Re-run failed jobs" repeats only what
failed. A deployment may be repeated: a published release is left as it is, a draft an interrupted attempt left gets its
files again, keeps its notes and is published, and Google Play is left alone where it already holds the build.

The Linux and Android steps use the local commands below. Run `windows.yml` separately before preparing a first
release. An artifact from CI is not evidence that the program has been exercised on Windows.

Every action is pinned by commit, and the CI's Cargo tools are unpacked from their projects' archives after their
digests match (`scripts/install-ci-tools.sh`), as in Peersus. The compiler is the one `Cargo.toml` declares
(`rust-version`).

### What the repository needs

| Kind | Name | What |
| --- | --- | --- |
| Environment | `application-release-publication` | The owner as required reviewer, deployments from `main` only. Without the reviewer a deployment is sent without asking. |
| Secret | `ANDROID_APP_SIGNING_KEYSTORE` | The application's keystore (PKCS#12), base64 on one line. |
| Secret | `ANDROID_APP_SIGNING_PASSWORD` | Its password. |
| Variable | `ANDROID_SIGNER_SHA256` | The SHA-256 of the application's signing certificate. A package signed by any other key is refused and removed. |
| Secret, optional | `UPDATE_KEY_DEV`, `UPDATE_KEY_PRE`, `UPDATE_KEY_STABLE` | The update key of each channel, as `cargo xtask update-key` wrote it. Without it a release is published all the same, but an installed Athena only says that it is there. |
| Secret, optional | `PLAY_UPLOAD_KEYSTORE`, `PLAY_UPLOAD_KEYSTORE_PASSWORD` | The Play upload keystore (PKCS#12, alias `upload`), base64, and its password. Without them no bundle is built. |
| Variable, optional | `PLAY_UPLOAD_SHA256` | Upload certificate SHA-256. Defaults to the application certificate, since the current upload keystore holds the same key. Set separately if the upload key changes. |
| Secret, only for Play uploads | `PLAY_SERVICE_ACCOUNT_JSON` | Service account JSON authorised to manage testing releases of this app. Not used for builds or GitHub releases. |

## The keys

Athena has **its own** key, made once (2026-12-14): a key is an application's identity on every phone, and Peersus's key
signs Peersus only. Whoever holds the key can publish an update every installed Athena accepts, so it is kept on a
computer its person trusts, outside the repository (`docs/user/` and every keystore are ignored), its password in that
computer's keyring, and copied somewhere that survives that computer. Lost, no installed Athena can ever be updated
again. Signed with it and checked, once, from that computer: the package (`cargo xtask android-release`) and the bundle
for Google Play (`cargo xtask android-play`). How it was made:

```sh
# The application's signing key: made once.
keytool -genkeypair -storetype PKCS12 -keystore athena-app.p12 -alias athena \
        -keyalg RSA -keysize 4096 -validity 10950 -dname "CN=Athena, O=axxa.dev"

# A first signed package from this computer. It prints `signer SHA-256: …`: that value is ANDROID_SIGNER_SHA256, and the
# pin other apps use to tell the real Athena (`Athena.connect(context, sha256)`).
ATHENA_RELEASE=dev.1 ATHENA_ANDROID_KEYSTORE=/path/to/athena-app.p12 \
ATHENA_ANDROID_KEYSTORE_PASSWORD=… cargo xtask android-release

# The secret, as the workflow reads it.
base64 -w0 athena-app.p12
```

**The update keys** are others, one for each channel, and there are none yet. To make one:

```sh
cargo xtask update-key ~/athena-update-dev.key   # the secret half, for you alone; the public one is printed
```

What is in the file goes into the repository's secret `UPDATE_KEY_DEV`, and what is printed into `PUBLISHER` in
`crates/athena-app/src/updates.rs`, as `(Channel::Dev, [ … ])`. From the first release that has it, an installed Athena takes the
next ones by itself. Lost, the next release has to be installed by hand once.

`cargo xtask android-release` never puts the password on a command line (`apksigner` reads it from the environment). It
packages unsigned, signs, and then checks the result as a stranger would
(aligned for 16 KiB pages, exactly one signer, the expected certificate when one is named, the package name, version
code and version name, debuggable only where the name says `-debug`, one processor alone). The usual and the debuggable
package have the same key and version code, so either installs over the other and keeps everything.

### The phones that run development builds

A development build is signed with the Android debug key of the computer that built it. Android does not install a
package over one signed by another key, so a phone with a development build cannot simply take the first release. Two
ways, to choose before the first release, because the choice is in every package afterwards:

* **Remove and install.** The release is signed by the application's key alone. The phone's Athena is removed first: its
  key, its pairings and what it allowed are gone, and every device pairs with it again. Clean, and nothing of a debug key
  is ever in a release.
* **Rotation, as Peersus does it.** The release carries a proof that the debug key hands over to the application's key
  (`apksigner rotate --out android/signing/lineage.bin --old-signer --ks ~/.android/debug.keystore --new-signer --ks
  athena-app.p12`, then signing with `--next-signer`, `--lineage` and `--rotation-min-sdk-version 28`). A phone with a
  development build updates in place and keeps everything. The debug key then stays part of the application's history
  for good, and the workflow needs it as a secret as well. `cargo xtask android-release` does not do this yet.

### How Peersus signs (for reference)

Read from Peersus's `release.yml` and `xtask` on 2026-12-13; nothing of it is copied into Athena but the shape.

* Three secrets: `ANDROID_SIGNING_KEYSTORE` (the earlier fixed key, a debug keystore, base64), `ANDROID_APP_SIGNING_KEYSTORE`
  (the application's key, PKCS#12, base64) and `ANDROID_APP_SIGNING_PASSWORD`.
* `cargo xtask android-release-apks` signs each package with `apksigner sign --ks <debug keystore> --next-signer --ks
  <app keystore> --lineage android/signing/lineage.bin --rotation-min-sdk-version 28`: the rotation above.
* The workflow then checks every package: the signer's SHA-256 against the value written in the workflow, the lineage
  against `android/signing/lineage.bin`, and with `aapt` the package name, the version code, the ABI and whether it is
  debuggable.
* Google Play gets the `play` flavour as a bundle signed by `jarsigner` with a separate upload key (`PLAY_UPLOAD_KEYSTORE`,
  alias `upload`); Google signs what phones install with the app signing key it holds.
* A release is asked for by hand, from `main`, with a channel and a build number that is also the version code.

## Google Play

Release build compiles and signs the bundle (unless `google_play` is unticked) and keeps it as a private build artifact.
Release deployment sends that exact signed bundle to Android Publisher when a mode is chosen:

* `draft-internal`: save a draft on the internal track, without distributing it to testers. Use this for an unpublished app.
* `internal-alpha`: release to internal testers and leave the same build as a draft on closed alpha, to release from Play Console. Only choose this when the
  app is eligible for completed test releases. Neither mode publishes to production.

The job compares Google's upload SHA-256 and version code with the artifact and build, validates the edit before
committing it, and checks both version and status in a new edit. It may be run again: a track that already holds the
build is left alone, a bundle Play already has is not uploaded twice, and a newer build on a track, or another bundle of
the same number, refuses the whole upload. If the commit or read-back fails, inspect Play Console before retrying: a
failed response does not imply the commit failed. There is no automatic retry or promotion to production.

Before a first submission, verify the signing certificate in Play Console and complete the following steps.

* **Play App Signing.** Google signs what phones install. Either Google makes that key, and then Athena from Play and
  Athena from GitHub are two different applications to Android (one cannot update the other, and other apps need two
  pins), or the application's own key is given to Google when the app is created, and there is one Athena. To decide at
  creation; it cannot be changed later. **Athena's own key**, as Peersus: in the console, Play app signing → use a
  different key → export and upload a key from Java keystore, which gives `pepk.jar` and `encryption_public_key.pem`:

  ```sh
  # Asks for the keystore's password on a terminal. The archive holds the key encrypted for Google, and its certificate.
  java -jar pepk.jar --keystore=athena-app.p12 --alias=athena --output=athena-app-encrypted.zip \
       --include-cert --rsa-aes-encryption --encryption-key-path=encryption_public_key.pem
  ```

  The archive is made and waits beside the key; it is uploaded on that page by hand, **before** the first bundle (a
  bundle uploaded before the key is chosen cannot be rolled out: Peersus met this). The bundle is signed with the
  upload key, which is, as at Peersus, the same key in a keystore of its own under the alias `upload`.
* **Foreground services of type `specialUse`** (`HostService`, `PairingService`): each needs a declaration in the Play
  Console saying what it does and why no other type fits, with a video. Reviewed by a person.
* **`SYSTEM_ALERT_WINDOW`** (the request card over other apps): to justify as core to the app.
* **What the app is**: it gives approved apps a privileged service (as Shizuku does, which is on Play) and approved
  computers this phone's ADB. The listing and the first screen have to say so plainly; a reviewer who finds remote control
  that the description does not announce refuses the app.
* **A privacy policy** at a public address, and the Data safety form. To say there: with the reach `Public`, the phone
  publishes its key and the relay it uses to n0's lookup and connects to n0's relays; with `Local`, nothing leaves the
  network; nothing is collected by Athena's author in either case.
* **Content rating, target audience, the store listing** (icon, screenshots, short and full description).
* **A new personal developer account** has to run a closed test with at least 12 testers for 14 days before production.
* Already so: target API 36, 64-bit (`arm64-v8a` only; phones with other processors do not get it), native code aligned
  for 16 KiB pages, no backup of the identity (`allowBackup=false`, `dataExtractionRules`).
* **The release build has never run on a phone.** It differs from the development build: it has no test receivers and
  cannot restore Wireless debugging by itself. Install it on a phone and go through pairing, the privileged service and a
  restart before the first submission.

## GitHub

* Quality and security checks do not use signing secrets. Only the manually dispatched release needs the settings above.
* The community files live under [`.github`](../.github/). Root links point at the same documents.
* Dependabot groups Cargo and Actions updates by ecosystem. The Android build has no dependencies for it to follow. Updates require review.

## Local development targets

Without a profile, `./dev.sh build local` builds the local desktop programs. To add your own destinations, create
`docs/user/deploy.toml` (ignored by Git). The left side is a target name. An empty desktop destination means this
computer; otherwise it is an SSH alias. Phones are matched by model prefix, not by transport address.

```toml
[desktops]
local = ""
lab = "lab-computer"

[phones]
testphone = "TestModel"
```

Only `deploy` installs anything. Select each target explicitly, for example `./dev.sh deploy local`. With `--dry-run` it
builds, looks at the targets and changes nothing on them. `dev.toml` says what is built and where it goes; `scripts/dev.py` is
the same in several projects, and what only Athena needs is in `scripts/dev-ready.py` and `scripts/dev-phone.py`.

The website is published by itself: `./dev.sh deploy site` builds it, sends it to Cloudflare with wrangler and checks that
its address shows that build. `./dev.sh build site` only writes it to `target/site`. What it says is in `site/site.js`.

## Locally, without publishing

```sh
./check.sh                         # the gate
cargo xtask dist                   # target/distribution/<system>/athena-<release>-<system>.tar.gz
cargo xtask android-release        # target/distribution/android/release/  (needs the variables above)
cargo xtask android-play           # target/distribution/android/play/     (needs the upload key)
```
