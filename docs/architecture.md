# Athena: architecture

Athena lets a computer control a device's ADB over any network, and gives apps on that device a
permission-checked privileged API in the style of Shizuku and Stellar. This file says what exists,
what is a decision, and what is not built or not verified. How to use it: [the command line](cli.md),
[the desktop window](desktop.md), [the protocol](protocol.md). The same at a glance, and step by step:
[the map](https://athena.axxa.dev/architecture/).

## What is portable, and what is not

* **The contract is portable.** `athena-api` names the protocols, the capabilities and the
  bounded control frames. Any host and any client, in any language, agree on that and on nothing
  else. `athena-core` (principals, grants, audit) has no I/O either.
* **The privileged backend is not portable.** An Android host is Binder/AIDL, `app_process`, the
  system services and ADB or root. It is Android-specific by nature, and so are Shizuku and Stellar.
  A desktop host would be a separate backend written for that OS that implements the same
  contract; none exists.
* **Clients are portable.** The command line, a window or a library only need the contract and the
  transport, so a desktop can control an Android device.

## Crates

| Crate | Role | Platform |
| --- | --- | --- |
| `athena-api` | Protocol names, `Capability`, close codes, `Hello`/`Welcome`, the `Card` (name and picture), frame codec, and the `Sentence` that every part says to a person ([languages](languages.md)). No I/O. | all |
| `athena-core` | `Principal`, `Grant`, `GrantTable`, `AuditLog`. Pure; the clock is passed in. | all |
| `athena-net` | Identity key file (and its reset), iroh endpoint, persisted `Permissions` with the cards devices sent, `Host` accept loop, ADB tunnel, control protocol. `web.rs` fetches what Athena publishes (its languages, its releases), over HTTPS and from nowhere else. | all |
| `athena-app` | The `Owner`, settings and profile the Android app also uses; with the `desktop` feature (on by default, off for Android) the `athena` command line, the phones a computer knows, picture reading, driving the computer's `adb`, and the `Desk` the window drives. | desktop, Android |
| `athena-plugin-api` | What Athena and an [extension](extensions.md) agree on: the file, the manifest, what stands on a page, what may be asked for. Data and its bounds. | all |
| `athena-plugin-runtime` | One page of an extension in a WebAssembly interpreter, over two pipes. The program `athena-wasm-host` on a computer, the body of an isolated service on Android. | all |
| `extensions/` | Athena's own extensions and the library for writing one in Rust (`sdk`). A workspace apart, built for `wasm32-unknown-unknown`. | |
| `athena-ui` | XEN scenes over Backend (phone) and DesktopBackend (computer), shared preferences and view models. XEN is the only renderer. | desktop, Android |
| `athena-view` | What the desk, the permissions and the network choices look like on screen: the rows of `athena-ui` made from them, for the computer's service and the phone alike. | desktop, Android |
| `athena-desktop` | Two programs. `athena-daemon`, the background service: this computer's host and the `athena_app::desk`, kept after the window closes. `athena-desktop`, the window: `athena_ui::desktop` over a `Remote` that asks the service on its socket (`ipc.rs`) and starts it when needed; `--demo` with the `demo` feature. On Linux the service also keeps a third run, `athena-desktop --lend`, while the person has that on: it lends the terminal to other applications (`athena_ui::native::lend`, over `xen-lend`), and has no window of its own until there is something to ask. It follows nothing in the service, and asks it for the paired devices only while somebody looks at them. One of those applications starts it with a word of `xen-lend` when nobody lends: then it has the service there, and ends. `shell.rs` is what Linux tells of a shell and how a folder is written for it. | desktop |
| `athena-diag` | A program of its own, on Linux: it watches the one that started it and writes a minidump when that crashes. Off until its person turns it on. What it is made of, with the reports, is `vendor/axxa-diagnostics`, which our other applications can have too. | Linux |
| `athena-android` | The Android entry, JNI, the adapter from the interface to the owner. | Android |
| `android/` | Java activity, broker, privileged process, the native `:api` library, Shizuku/Stellar adapters, Brevent command activity and development clients. | Android |

The interface runtime is the XEN engine from crates.io (`xen-ui`, `xen-kit`, `xen-terminal`, `xen-lend`), every crate pinned to the same development pre-release with `=`; moving to another is a deliberate change that adapts the interface to its API. Nothing of it is kept in the repository: `cargo xtask` compiles the engine's Android activity from the resolved `xen-ui` package. The window names itself `dev.axxa.Athena` (Wayland `app_id`, X11 class), the identity of the installed desktop entry and icon. Android uses XenActivity, one activity-scoped JNI editor session and the same scene host as desktop. Host, permissions, storage, IPC and device commands are independent of the renderer.

Not built yet: PTY processes in the privileged server. Shizuku user services are supported.

The layering follows Peersus: domain without I/O, then network, then an application that owns the
process, then interfaces that only send commands and read state.

## Permissions

Deny by default. A grant is `(principal, capability, lifetime)`.

* A **principal** is a remote device (its key, proven by the handshake) or a local app. An app
  is bound to **(Android user id, package, signing certificate digest)**: the same package signed
  by someone else, or installed in another user (work profile, clone), inherits nothing.
* Lifetimes are *until revoked* or *until a second*. A grant is checked when a caller arrives, again
  whenever the table changes, and when a timed grant runs out. Ending it closes the connection, so
  every stream and every socket opened for the caller goes with it. An idle session with a grant
  that never expires has no timer.
* Changes are written to disk atomically before they take effect; a failed write changes nothing.
  A stored file that is not a valid table is never replaced.
* Every admission and every cut is recorded in a bounded in-memory audit log (256 entries). It is
  not persisted.

A device's **card** (its name and picture) is read before anything is decided, so that the person asked sees who asks;
it is the device's own claim, shown beside its key and never used for a decision. Pictures travel as 64×64 raw pixels,
so no image decoder reads another device's bytes.

Not built: one-shot grants (needs a notion of session), per-capability risk prompts.

## Lifecycle and consumption rules

These are constraints for the Android host, set after reading AdbBridge, whose runtime polls every
2 s, greets every approved device every 60 s and keeps a `START_STICKY` service from boot:

1. One lifecycle, owned by this application. No second runtime beside the privileged server.
2. The network endpoint is opened on demand and closed when nothing needs it. Only `athena_net::bind`
   opens one: for the host while it is on, and for a device that is reached without one.
3. No periodic inspection. Changes arrive as events (binder death, ADB and network callbacks);
   where there is no event, ask once when an action needs the answer. Two programs of one person tell each other too: a
   command that changed what is kept has the running service read it again (`athena_app::look`), and the lock that open
   windows hold tells the service that the last one was closed.
4. A foreground service exists only while an operation is active.
5. One watchdog, inside the privileged server.

The tunnel in this repository already follows 2 and 3 for what it does: it has no timers when the
grant never expires, and a listener makes no connection until `adb` uses it.

## The privileged process

The app and its privileged server are separate processes. The server runs from the installed APK over ADB
or with root approval. Cold startup over Wi-Fi requires the user to enable Wireless debugging in Settings.
Boot never enables debugging or grants secure settings access.

The local debug build offers **Automatically restore Wireless debugging** under Background. It is off
until confirmed on the phone. While Wi-Fi, the background host and privileged service are all
active, the manager observes changes to the Wireless debugging setting. Once the listener is
stable, a fallback check every 30 seconds catches silent port changes. During recovery or when
Android refuses observation, checks run every two seconds.
Only the existing privileged service may restore it. A failed or short-lived activation backs off
for two minutes, then five minutes; Android still controls network trust and ADB pairing.
The host reads the TLS port from Android's ADB service, falling back to the local TLS property.
With no service, a foreground Start can open Settings and continue when the person returns.
Turn off restoration before switching off debugging in Android. Stopping the host or service
suspends recovery. The release build has no watcher or privileged
write, and neither build requests secure settings permission.

* **Native API.** `Athena.connect(context)` checks the provider's package. For publisher authentication use
  `Athena.connect(context, signingSha256)` with the trusted app-signing certificate's 32-byte SHA-256 digest,
  not the upload certificate. The library declares provider visibility. The single native API 1
  contract includes the lifecycle of app-owned Binder services. See
  [the native client contract](protocol.md#native-android-client).
  The Brevent command activity uses the same local authorization policy, not a separate grant.
* **Legacy delivery.** A client declares a provider of its own (`<package>.shizuku`, `<package>.stellar`). The process, which the system
  lets call it, hands it the Binder with `sendBinder`, unless the app opts out with
  `ro.athena.api.NATIVE_ONLY`. This happens when the client's process starts (the activity manager's process observer)
  and for the processes already running when it starts. The names, the transaction ids and the parcel layout are the APIs'; the
  AIDL files are written here from them, and the upstream client libraries run against them unmodified.
* **Decisions.** Every call is judged by the Athena app (`IAthenaManager`), which turns the uid the kernel attached into a
  package and a signing certificate and asks the same permission table the Access page edits. A deadline schedules cleanup,
  never authorization. New privileged operations require a live manager. Ambiguous, cross-profile or invisible callers are
  refused; legacy clients without a direct interaction may need targeted package visibility. Visibility is not approval.
  Command events retain the caller and time but not the command line.
* **Events, not polling.** The Athena app waits in Rust for the permission table to change and tells the process at once; the
  process answers pending requests, and ends the processes of a client that is no longer allowed. A timed grant is also watched by
  a timer in the process and by a check whenever a process comes to the foreground; the timer counts only the time the phone is
  awake.
* **Only the shell, root or the Athena app itself may link them.** The Athena app's provider checks the caller's uid, and the
  process believes the manager only if its uid is the Athena app's.

Development clients accept test activities only from callers holding `INTERACT_ACROSS_USERS_FULL`. They are not shipped in the app.

## Updates

`vendor/axxa-updates`, which our other applications can have too, is what a release is called and says, what proves it, and
how its programs take the place of those that run. It asks no server. `athena-app/updates.rs` is when Athena looks and what it
does with an answer; a window and a phone show the same state.

* Nothing about a release is believed but its signed list. The listing only says where to look, addresses are made here from
  the name of a release, and a redirect is followed only to where GitHub keeps files.
* Only a release with a greater number and no lower version is offered, so nobody can bring an older one back.
* Programs are written beside those that run and compared first; then each is moved over its predecessor, and all are put back
  when one cannot. A service of the old build ends when a window of the new one starts, as after `./dev.sh deploy`.
* On Android the package goes to the system's installer, which checks the signer and asks. The bundle for Google Play has
  neither the permission nor the code path.

## Licensing boundary

Athena is Apache-2.0. Code is written here against the designs of Shizuku-Next (Apache-2.0) and
Stellar (MPL-2.0 on its changes). No file from Stellar is used: MPL is per file, and keeping it out
of the core keeps the core's licence ours. `identity.rs` follows the approach of Peersus's
`key_file` (same author, Apache-2.0). Anything taken from Shizuku-Next later must keep its notice.

## Status

| Claim | Status |
| --- | --- |
| Grant checks, lifetimes, per-user app principals, bounded table, audit bound | tested in `athena-core` |
| Atomic persistence, failed save changes nothing, corrupt file never replaced | tested in `athena-net` |
| Identity file: one key, concurrent starts, 0600, no leftovers | tested in `athena-net` |
| Tunnel between two real endpoints, several sessions, stand-in adbd | tested in `athena-net/tests/tunnel.rs` |
| Ungranted caller never reaches adbd; revoke and expiry end a live session | tested there |
| A revoke between subscribing and admitting, or after a stream was accepted and before adbd is dialled, never opens a session or a socket to adbd | tested (`tunnel::tests`, `a_revoke_after_the_stream_was_accepted_never_reaches_adbd`) |
| Forward stop frees the port; non-loopback bind and target refused | tested there |
| Real `adb` client over the tunnel to a private adb *server* | `#[ignore]` test, `ATHENA_REAL_ADB=1` |
| Real `adb` to a real `adbd` on a phone, revoke cut, port freed | `scripts/phone-gate.sh`, **not run** |
| CLI against the Android host: exchange profiles, approve access and run a command over the ADB tunnel | Verified on a phone |
| Profile on the phone: picture chosen with the system's picker, removed after asking, name edited in place; the computer receives them | Verified on a phone |
| The phone's host keeps its IPv4 port between starts (`host.port` in its settings) and comes back after an app update when the person chose to keep it running | Port kept across an update verified on a phone; the update broadcast was not delivered the first time on that phone (OEM), and was the second |
| Identity reset (new key, old kept as `identity.key.previous`) | tested in `athena-net`; the command line's `reset-identity` run on a scratch folder; **not run** on the phone |
| Desktop window: Devices, Terminal, Console, Computer | Rendered headlessly against a connected device and the demo. Window controls and resize grips are not verified by hand. |
| Two different networks, relay and lookup (`--internet`) | **not verified** |
| Idle consumption of the host and the privileged process on a phone | **not measured** |
| Android app: foreground host service, start on boot, request/grant UI for computers and apps | Verified on a phone (host running, `am kill` survival, Turn off from the notification, boot path through a debug action). A real reboot and a cold process start were **not** run |
| Privileged process (`ro.athena.server`) serving the Shizuku API 13 and the Stellar API 1.0.3 | Verified on a phone with the upstream client libraries unmodified (`android/client-shizuku`, `android/client-stellar`; the Stellar library has no licence that lets this repository carry it, so that client is built only where `android/client-stellar/libraries` holds the 1.0.3 archives and the Kotlin standard library): binder delivery, attach, status, `requestPermission` answered by the person, `newProcess` as the shell, `transactRemote` through the upstream binder wrappers |
| A grant revoked or run out ends what the client started | Verified on a phone: a `sleep` started through the API is killed on Revoke and when a 25-second grant (debug action) runs out; the next `newProcess` is refused |
| A client found by the standard declaration (Shizuku permission, Stellar meta-data) | **not verified**: the test phone has another Stellar service that hands clients its own binder first, so the clients declare the `ro.athena.compat` marker instead |
| User services | Native API 1 binds a caller-owned Binder, scoped to a live client and grant. The Shizuku adapter supports `addUserService`/`removeUserService`. Stellar `startUserService` is not implemented. |
| Starting the privileged process from the phone itself (wireless-debugging pairing), or as root | Wireless debugging verified on a phone (in-app Pair, then Start); root **not tested** (the test phone is not rooted); the computer command still works |
