<p align="center">
  <a href="https://athena.axxa.dev/"><img src="../docs/images/hero.webp" width="100%" alt="Athena — Your devices. One command."></a>
</p>

<h1 align="center">Athena</h1>
<p align="center"><strong>Android debugging and remote shells between your own devices.</strong><br>
Pair once. Connect directly when possible, or through an encrypted relay when needed.</p>
<p align="center">
  <a href="https://athena.axxa.dev/">Website</a> ·
  <a href="#quick-start">Quick start</a> · <a href="#build">Build</a> ·
  <a href="../docs/cli.md">CLI</a> · <a href="../docs/protocol.md">Protocol</a> ·
  <a href="SECURITY.md">Security</a> · <a href="CONTRIBUTING.md">Contributing</a>
</p>

**Development preview · Apache-2.0.** There is no supported release yet. Check the [change log](CHANGELOG.md) for compatibility notes.

## Install

| System | How |
| --- | --- |
| Linux (x86-64) | `curl -fsSL https://athena.axxa.dev/install.sh \| sh` |
| Linux, without installing | The AppImage from the [newest release](https://github.com/axxa-dev/Athena/releases): make it executable and open it |
| Linux, as a Flatpak | The `.flatpak` from the [newest release](https://github.com/axxa-dev/Athena/releases): `flatpak install --user FILE` |
| Android 11 or later | Google Play, closed testing (see below), or the APK from the [newest release](https://github.com/axxa-dev/Athena/releases) |
| Windows (x86-64) | Not in the Microsoft Store yet. Unpack the archive from the [newest release](https://github.com/axxa-dev/Athena/releases) and open `athena-desktop.exe` |
| macOS (Apple silicon or Intel) | Unzip `Athena.app` from the [newest release](https://github.com/axxa-dev/Athena/releases). It is not notarized: allow it once in System Settings, Privacy & Security. It has not been tried on a real Mac yet |

The Linux installer puts Athena in `~/.local` for your user, without administrator rights. Before anything runs it checks
the release's signed list and the archive; read [`install.sh`](../site/install.sh) first if you prefer.

**Android testers.** Google Play gives Athena only to testers for now. With the Google account you use in Play:

1. Join the [Athena testers group](https://groups.google.com/g/athena-testers).
2. Open the [testing page](https://play.google.com/apps/testing/ro.athena) and choose **Become a tester**.
3. Install Athena from Google Play, and stay in the test for at least 14 days: Google asks for that before Athena may be public.

## Quick start

With the CLI on your path and two devices that have already granted access:

```sh
athena devices                      # devices you know, not who has access to you
athena connect lab                  # interactive terminal on a computer
athena shell lab uname -a           # a single command and its exit status
athena shell pocket                 # Android shell through ADB
athena adb pocket install app.apk   # pass arguments to your local adb
```

The example names are fictional. Use the names or key prefixes in your own device list. **`athena list` shows
incoming grants**, not the list of devices you can reach.

### Connect a phone

1. On Android 11 or later, enable Wireless debugging and pair Athena with the phone's own ADB service.
2. Turn on the host. On your computer, use **Devices → Pair** or copy the pairing command from the phone's Connect page.
3. Check both screens and enter the same sequence of numbers on each. A code identifies a device; it does not grant access.
4. Run `athena connect pocket` to expose the phone's ADB through a loopback port for tools such as scrcpy. Ctrl-C closes the tunnel.

### Connect a computer or headless server

Run `athena id` on the client. On the host, using an existing trusted session, verify the client's public key and grant
only the access you want. For a temporary test:

```sh
athena grant CLIENT_PUBLIC_KEY --allow shell --for 2h
athena serve --shell --internet
```

On the client, run `athena add SERVER_PUBLIC_KEY` and then `athena connect` with the device's key prefix.
Use `~.` at the start of a line to disconnect. The interactive terminal requires a Unix client and a host with PTY
support. A host from before terminal support can still run individual commands. For persistent Linux hosts,
see [service installation, grants and revocation](../docs/cli.md#this-computer-as-a-host).

## Desktop

| Devices | Terminal | Console | Computer |
| --- | --- | --- | --- |
| ![Device cards](../docs/images/desktop-devices.png) | ![Command history](../docs/images/desktop-terminal.png) | ![Console](../docs/images/desktop-console.png) | ![Host controls](../docs/images/desktop-computer.png) |

These are [demo fixtures](../docs/desktop.md), not personal devices. The window runs individual commands and keeps
history per device. The CLI adds an interactive terminal for programs that need a TTY. An open desktop shell connection
can carry both on separate streams.

## How it works

Athena defines an [application protocol](../docs/protocol.md), not an SSH server. Device keys authenticate the
transport. Discovery helps nearby devices find each other; connect codes can use a DNS name or address. Network settings
control whether to stay on your LAN, use public relays or use your own relay. A relay can see connection metadata,
not the contents of the session.

| Component | Responsibility |
| --- | --- |
| Android app | Host the phone's ADB and let individually approved apps use its privileged service via Athena, Shizuku or Stellar interfaces. |
| `athena-desktop` and `athena-daemon` | Manage devices, grants, the local host and command sessions. The Unix service stays alive after the window closes. |
| `athena` | Pair devices, open a shell or ADB tunnel, run commands, and host a server without a window. |

**Extensions** add pages for your devices, as the apps of a phone or a picture of its screen. One runs in a process that reaches
nothing, and does only what you switch on for it. [What they are and how to make one](../docs/extensions.md).

**Trust matters.** A paired computer can do what ADB can do over USB. A shell grant runs commands as the account hosting
Athena. Only authorize devices you control. [Review the security model](SECURITY.md) before enabling a host.

Athena and [Peersus](https://github.com/axxa-dev/Peersus) are independent sibling projects. Peersus focuses on file
transfer. [Interoperability through an extension](../docs/peersus-extension.md) is a proposal, not a build dependency.

## Build

Use Rust 1.101 or later. On Linux a C compiler and `pkg-config` are the only system tools the build needs; the window loads
its display libraries at run time.

```sh
cargo build --locked -p athena-app                # CLI only
cargo build --locked -p athena-desktop            # window and service
cargo run -p athena-desktop --features demo -- --demo
cargo xtask android-dev                           # arm64 debug APK
cargo xtask gate                                  # format, clippy, tests and RustSec
```

For Android, set `ANDROID_HOME` and install the SDK, NDK, Rust Android target and cargo-ndk as described in the
[Android build tools](actions/android-tools/action.yml). See [Contributing](CONTRIBUTING.md) for gate tools and [Releasing](../docs/release.md)
for packaging, Windows build status and signing requirements. A successful build alone does not establish runtime support.

[Documentation](../docs/README.md) · [Architecture](../docs/architecture.md) · [Roadmap](../docs/roadmap.md)

## Licence

[Apache-2.0](../LICENSE) · [NOTICE](../NOTICE). This licence does not grant the right to use the Athena name, logo or
icon as the branding of a derived product. Third-party components retain their own licences.
