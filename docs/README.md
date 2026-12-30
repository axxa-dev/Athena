# Athena documentation

Athena lets a device its person paired use a phone's ADB from any network, as if the phone were plugged in, and a
computer's shell, as `ssh` gives it; and it gives the phone's apps a permission-checked privileged service: its own API,
and the Shizuku and Stellar interfaces.

| Document | For |
| --- | --- |
| [building-on-athena.md](building-on-athena.md) | For developers: your own program between two devices, over Athena's connection and rights, with one that works. |
| [cli.md](cli.md) | The `athena` command line: using a phone like `adb`, every command, files, exit codes. |
| [desktop.md](desktop.md) | The `athena-desktop` window, its pages, the read-only `--demo`, headless pictures. |
| [protocol.md](protocol.md) | The wire contract: transport and the network choices, discovery, pairing, control frames, the card, presence, the ADB tunnel, the shell, close codes, capabilities; how to write a client. |
| [architecture.md](architecture.md) | The crates, the permission model, the privileged process, what is verified and what is not. |
| [extensions.md](extensions.md) | Extensions: using them, what keeps one apart, making one. |
| [languages.md](languages.md) | Choosing a language, translating Athena, and how the code writes a sentence. |
| [release.md](release.md) | How a release is made and signed, the keys, what Google Play and GitHub still need. |
| [roadmap.md](roadmap.md) | What is planned and not built yet. |
| [peersus-extension.md](peersus-extension.md) | A design: Athena as an extension of Peersus, speaking this protocol with Peersus's own identity. |
| [cli-design.md](cli-design.md) | A proposal: `athena` in place of `ssh`, one background service, named services, servers. |

## In one minute

```sh
cargo build -p athena-app -p athena-desktop

athena profile --name "My laptop" --picture me.jpg   # what the phone shows when this computer pairs
# Use the code shown in Connect. Confirm the same sequence on both devices.
athena pair 'KEY@phone.example:40400'
athena shell pocket getprop ro.product.model

athena-desktop                                       # the same in a window; the host stays on in athena-daemon after it closes
```
