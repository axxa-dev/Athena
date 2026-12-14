# Athena in Peersus: the extension

A design, not yet built. It answers section 3 of Peersus's `docs/todo/athena.md` ("Athena as a protocol Peersus can
speak") from Athena's side, and says what each project has to do. Nothing here changes Peersus until its person decides.

## What it is for

A person keeps Athena on the device to be controlled (a phone: its ADB; a computer: its shell) and uses **Peersus** on
the device they control it from. Peersus stays what it is, a program that sends files between paired devices; an
**Athena extension** adds the pages that control a device: a terminal, ADB actions, an ADB port for other tools.

Athena is not a part of Peersus split off, and Peersus is not a client library of Athena. They are siblings: the same
transport family (iroh QUIC between two Ed25519 keys), the same way of pairing two devices beside each other, the same
rule that nothing is allowed until a person allowed it. What they share is a written protocol
([`protocol.md`](protocol.md)) and nothing else: no code of one is needed to build the other.

## End to end

The encrypted connection is between the key of the device that controls and the key of the device controlled. No program
in the middle reads it: a relay carries ciphertext, and Peersus's host passes bytes it does not interpret between the
connection and the extension.

```text
 controlling device                                   controlled device
 ┌──────────────────────────────┐                     ┌───────────────────────┐
 │ Peersus                      │                     │ Athena host           │
 │  endpoint (the device's key) │◀═══ iroh QUIC ═════▶│  endpoint (its key)   │
 │        ▲                     │   athena/pair/1     │   pair, control,      │
 │        │ streams, as bytes   │   athena/control/1  │   presence, adb/shell │
 │  Athena extension (WASM)     │   athena/adb/1 …    │                       │
 │  frames of athena-api, pages │                     │                       │
 └──────────────────────────────┘                     └───────────────────────┘
```

**One identity.** The extension has no key of its own. The caller Athena sees is the Peersus device's key, the one its
person already knows from Peersus. Athena's host knows a caller by its key and by nothing else, so it needs no change to
accept a Peersus device: it is paired, shown under Access with the name and picture it gave, and unpaired like any
other.

**One pairing per device controlled, made as Athena makes it.** The extension runs `athena/pair/1` as the initiator and
shows the five numbers in its page; the person taps them there and on the Athena device. Athena pairs only over a direct
path on a local network, so the two are beside each other when it happens. Afterwards the Peersus device reaches the
Athena device however both networks allow (directly, or through a relay both can reach).

## The decision Peersus asked for

Peersus routes streams by `(service, version)` to the extension that exports them and hands no extension a raw protocol.
Its note names two ways to let an extension speak to an Athena host:

| | (a) Athena's host also speaks Peersus services | (b) Peersus lets an extension open a named protocol |
| --- | --- | --- |
| What changes | Athena's host accepts Peersus connections: Peersus's pairing, its session and its stream routing, then `athena.control/1`, `athena.adb/1` inside them. | Peersus's extension API gains one generic capability: open a connection of a protocol the manifest declares, to an endpoint the person approved. Athena does not change. |
| Athena as a protocol | Becomes two: its own, and one that only Peersus can speak. A third program cannot use the second without being a Peersus device. | Stays one, written in `protocol.md`, the same for the window, the command line, Peersus and anyone else. |
| Independence | Athena has to follow every change of Peersus's connection protocol. | Each follows only the written protocol. |
| Pairing | Two kinds of paired device on the Athena host, with two ceremonies. | One. |
| Work in Peersus's host | None. | One capability, useful to any extension that speaks to a device that is not a Peersus device. |

**Athena recommends (b).** It is the one that keeps Athena a protocol of its own, which is its purpose, and it is the
shape Peersus's own note prefers in principle: "what the extension needs that the extension API lacks is added as a
generic capability". (a) spares Peersus a host change at the cost of making Athena's host a Peersus peer.

## What the extension needs from Peersus's host, generically

Nothing below names Athena. Each is declared in the manifest and granted by the person, as every permission is.

1. **A named protocol to an approved endpoint.** `connect(endpoint, protocol) → connection`, then bidirectional streams
   of bytes on it, and `accept` of a stream the other side opens (presence is written by the device on a stream it opens).
   The manifest lists the protocol names (`athena/pair/1`, `athena/control/1`, `athena/presence/1`, `athena/adb/1`,
   `athena/shell/1`); an endpoint is a key with the addresses it was found at. The connection goes out from Peersus's own
   endpoint, so the key the other side proves is the device's.
2. **Whether a connection is direct and local**, to tell the person why a pairing was refused from afar. Optional: the
   Athena device refuses it anyway (`pairing needs the two devices beside each other`).
3. **Finding devices of a service type on the network** (DNS-SD browse for `_athena._udp.local.`): key, name, port and
   addresses of each announcement. Optional: without it the person pastes or scans the device's connect code.
4. **Random bytes from the operating system** (32 for a pairing nonce), if the API does not give them already.
5. **A loopback port** the extension accepts TCP connections on, for the page that lends the phone's ADB to other tools
   (`adb`, Android Studio, scrcpy on the same computer). Only `127.0.0.1`, as Athena's own client does. Optional: the
   terminal and the ADB actions need none.

## What the extension is made of

* **WebAssembly, the official tier.** It needs no native code: what crosses the network is frames (a big-endian `u32`
  length and JSON, at most 32 KiB) and records (a kind byte, a `u32` length, bytes).
* **`athena-api` and `athena-core` as dependencies**, by tag. They hold the messages, the bounds and the pairing
  arithmetic and no I/O: both build for `wasm32-unknown-unknown` as they are (checked 2026-12-13,
  `cargo check -p athena-api -p athena-core --target wasm32-unknown-unknown`). The extension can as well write the frames
  itself from `protocol.md`; the crates only spare it that.
* **Pages**, drawn with Peersus's elements as every extension's are:
  * *Devices*: the Athena devices paired from here, each with whether it is there and awake (`athena/presence/1`); the
    ones found on this network under them, each with Pair; a field for a connect code.
  * *Terminal*: a line, the commands run and what they printed. On a computer `athena/shell/1`; on a phone the shell
    of its ADB.
  * *ADB* (a phone): install a package, the log, and the loopback port for other tools.
* **What it keeps**: the devices paired (key, name, picture, last addresses) in the extension's own storage. No key.

## What Athena has to do

| | State |
| --- | --- |
| The protocol written in full (pairing, control, presence, ADB, shell, discovery, the network choices) | Done: `protocol.md`. |
| The messages and the pairing arithmetic usable without I/O and from WebAssembly | Done: `athena-api`, `athena-core`. |
| A host that accepts a caller for its key alone, whatever program holds it | So already; nothing to change. |
| A phone's shell without an `adb` program on the caller (a WebAssembly extension has none) | Open. Athena's phone-to-phone client speaks ADB itself (`athena_adb::exec`); whether that part builds without I/O for an extension, or the phone's host offers `athena/shell/1` directly, is to decide. |
| A terminal (pty), input to a command, files, forwarded ports | Open: each a capability of its own in `Welcome.offered` (`cli-design.md`). |
| The release signing certificate published, so that a client can refuse another app installed as `ro.athena` | Open: needs the release key (`release.md`). |
| A tagged release of the two crates and of this document | Open: nothing is tagged yet. |

## What is to decide, and by whom

1. **(a) or (b)**: Peersus's person. Athena recommends (b); nothing in Athena waits for the answer.
2. **Where the extension lives and who maintains it**: Peersus's `extensions` branch, depending only on `peersus-api`
   and on Athena's two protocol crates.
3. **Whether Peersus on the phone is a controller too**: the same extension, the same pages; only the loopback port has
   no use there.
