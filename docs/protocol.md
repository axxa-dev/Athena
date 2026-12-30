# The Athena protocol

What a host (a phone, a computer, or `athena serve`) and a client (the window, the `athena` command line, an extension
of another program, or a program of your own in any language) agree on. Everything here is defined in
`crates/athena-api`, which holds no I/O and builds for any target; nothing else is shared.

Athena is this protocol before it is a program: two devices, each known by its key, one of which lets the other control
it. A phone gives its ADB ("ADB over any network"), a computer gives a shell ("SSH over any network"). Any program that
holds an Ed25519 key and speaks what is written here is a client, whoever made it.

## Transport

* [iroh](https://iroh.computer) QUIC connections between two Ed25519 keys. Each side's **identity** is its public key,
  written as 64 hexadecimal characters; the handshake proves it, so a caller is always known by the key it holds, never
  by a name it claims.
* Seven ALPN protocols, each a connection of its own, routed by the name the handshake agreed:

  | ALPN | Purpose |
  | --- | --- |
  | `athena/pair/1` | Pair two devices that are beside each other, or end a pairing. |
  | `athena/control/1` | One `Hello`, one `Welcome`: who the caller is, and what it may do. |
  | `athena/presence/1` | Whether a paired device is there and awake, for as long as the caller listens. |
  | `athena/adb/1` | A phone's ADB: raw TCP bytes, one QUIC bidirectional stream per TCP connection. |
  | `athena/shell/1` | A computer's shell: one QUIC bidirectional stream per command, or per terminal. |
  | `athena/card/1` | A device's own name and picture, changed from a device it lets in. |
  | `athena/service/1` | Another program's own stream, by the name of a service: one QUIC bidirectional stream each. |

* **Network**, chosen by the person on each device (the Network card; `reach`, `relay`, `listen` and `discoverable` in
  the settings file):

  | Reach | What it uses |
  | --- | --- |
  | `lan` | Direct addresses only: no relay, no lookup, nothing published. Optionally one address of the device to listen on (`listen`); every address otherwise. |
  | `public` | A direct path first; when none is found within 2.5 seconds, n0's public relays carry the connection. n0's lookup finds a device by its key alone. The default. |
  | `relay` | The same, through the person's own relay (`relay`, an `https://` host) and no other. A stock [`iroh-relay`](https://crates.io/crates/iroh-relay) of the same iroh version is such a relay. Finding a device by its key alone still asks n0's lookup; no access token is sent in this version. |

  A relay learns which keys talk and from which addresses, never what they say: the connection is encrypted between the
  two keys. One address and a relay are never had together (a relay is reached from whatever address the system picks),
  and a choice that cannot be kept opens nothing rather than something wider.
* A **connect code** is a key alone or `KEY@host:port[,host:port…]`. A host is an IP address (brackets around IPv6)
  or a DNS name resolved at connection time. The Connect page lists local addresses; `athena add` accepts either. The port is kept from
  one start of the host to the next, so a code stays good.
* **Discovery.** A host that is on and `discoverable` announces itself with DNS-SD over multicast DNS: service
  `_athena._udp.local.`, instance `athena-` and the first 16 characters of its key, the port it listens on, and the TXT
  entries `k` (its key), `n` (the name it shows, at most 63 bytes) and `v` (`1`). It announces every address it has, or the
  one address it listens on. An announcement is a claim, used only as a connect code would be: dialling proves the key,
  and the device asked still decides with its person. A host that is not discoverable is reached exactly as before by its
  code and by the devices already paired.

## Pairing: `athena/pair/1`

Pairing is how a device is allowed: nothing else that arrives over the network grants a remote device anything (a host
run from a terminal, `athena serve`, is the exception: its person grants a key there, `athena grant`). The device that
asks (the initiator) opens one bidirectional stream; the device that is asked (the responder) answers. Frames are those of the control
protocol (below).

```text
initiator                               responder
  {"ask":{"version":1,"card":{…}}}  ─▶
                                    ◀─  {"commit":{"commitment":[32 bytes]}}
  {"nonce":{"nonce":[32 bytes]}}    ─▶
                                    ◀─  {"reveal":{"nonce":[32 bytes]}}
       both screens show the same five numbers (0 to 99), each in an order of its own
  {"decision":{"sequence":[…]}}     ◀▶  {"decision":{"sequence":[…],"card":{…}}}
```

* The commitment is BLAKE3 in key-derivation mode with the context `athena 2026 pairing commitment v1` over the
  initiator's key, the responder's key and the responder's nonce. The five numbers come from the extendable output of
  BLAKE3 with the context `athena 2026 pairing code v1` over both keys and both nonces (`athena_core::pairing`, which
  touches no network and makes no randomness: each side's nonce comes from its operating system).
* The person taps the five numbers in an order they choose on one device, then the same order on the other. Each side
  sends the sequence its person tapped (none: they cancelled); the devices are paired only when both sequences are
  complete and the same. A device in the middle runs two ceremonies with two key pairs and cannot make the two screens
  show the same numbers, because each side gives its number before it learns the other's.
* **Where a device is reached is where it is paired.** What makes a pairing is the five numbers, tapped in the same
  order by a person at each device; no network is trusted for it. A responder that is reached from anywhere (its
  person's choice under Network) pairs from anywhere, through a relay as well. A responder kept to its own network
  pairs only over a connection whose data goes directly to an address of a local network (private, link-local,
  loopback, or the shared space 100.64.0.0/10 that a network of one's own devices such as NetBird or Tailscale gives
  them), and closes another with `REFUSED`. Devices are announced to each other on one network only (discovery is
  multicast): elsewhere they are paired by the connect code.
  Once paired, the two reach each other however the network choice allows.
* What a pairing allows is the responder's to say: a phone allows its ADB (`adb_tunnel`), a computer its shell (`shell`),
  until either side unpairs. `"unpair"` as the opening frame ends it: the other side forgets the device and closes the
  stream.
* Limits: 10 seconds for each message, 120 seconds for the people.

## Control: `athena/control/1`

The caller opens one bidirectional stream, writes one `Hello` frame, finishes its side, and reads one `Welcome` frame.

### Frames

A frame is a big-endian `u32` length, then that many bytes of JSON. The length is checked before the body is read:
empty bodies and bodies over **32 KiB** (`MAX_FRAME`) are refused. Objects reject fields they do not name
(`deny_unknown_fields`), except where a field is optional below.

### `Hello` (caller → host)

```json
{ "version": 1, "card": { "name": "Work laptop", "picture": "<base64>" } }
```

| Field | Meaning |
| --- | --- |
| `version` | The highest protocol version the caller speaks (now `1`). `0` is nobody's and is refused. |
| `card` | Optional. Who the caller says it is (below). Omitted by older callers. |

### `Welcome` (host → caller)

```json
{ "version": 1, "offered": ["adb_tunnel"], "card": { "name": "Pocket" } }
```

| Field | Meaning |
| --- | --- |
| `version` | The lower of the two versions: what both use. |
| `offered` | Capability names this caller was granted. A name the caller does not know is ignored, never guessed. |
| `card` | Optional. Who the host is. |

### The card

| Field | Bound |
| --- | --- |
| `name` | 1 to 40 characters after trimming; no control characters. |
| `picture` | Optional: exactly 64×64 pixels of straight RGBA (16 384 bytes), in standard base64 (21 848 characters). |

A card that breaks a bound is dropped whole, never trimmed into something the sender did not send. The picture travels
as pixels so that no image decoder ever reads bytes from another device: the receiver checks one length and draws them.
A card is the sender's own claim. It is shown next to the key, never instead of it, and no decision is made on it.

### What a host does with a `Hello`

1. Reads the `Hello` (within 10 seconds), whoever the caller is.
2. Keeps the caller's card (at most 64 cards, the ones seen longest ago forgotten first; `cards.json`).
3. If the caller has no grant: closes the connection with close code `1` (`REFUSED`). The caller learns nothing more,
   not even the host's name, and nobody is asked: a device is let in only by pairing with it.
4. Otherwise answers a `Welcome` with what is granted and the host's own card.

## ADB: `athena/adb/1`

Each bidirectional stream is one TCP connection to the host's **own** ADB daemon on loopback. The caller never names a
destination, so the tunnel cannot be used as a proxy to anything else. The client side listens on `127.0.0.1` (never on
another address) and opens one stream per accepted TCP connection, so an unmodified `adb`, Android Studio or scrcpy
work through it.

* The grant is checked when the connection arrives, again whenever the grant table changes, and when a timed grant runs
  out; losing it closes the connection with code `4` (`REVOKED`) and every stream with it.
* Limits: 16 connections and 8 streams at once per host; 5 seconds to reach adbd; 25 seconds to connect.
* A stream is bridged in one of two ways. A phone that paired Athena with its own Wireless debugging holds an ADB key
  its `adbd` trusts, and speaks ADB for the caller: the grant the person gave is all the caller needs, and it pairs
  nothing with the phone's debugging. Without that key the bytes go to `adbd` as they are, and `adbd` decides on its own
  whether the caller's `adb` key is trusted.

## Shell: `athena/shell/1`

What `ssh host command` does, for a device paired with a computer. Each bidirectional stream is one command.

```text
caller                                  computer
  {"command":"…"}  (one frame)      ─▶
                                    ◀─  OUTPUT records, as the command prints (its output and its error together)
                                    ◀─  one EXIT record, then the stream ends
```

* The caller sends one frame and finishes its side. The command is run by the shell of the person signed in on the
  computer, in their home folder, with nothing on its input. It is at most 16 KiB, not empty and holds no NUL.
* In place of a line the caller may give the words of one program, `{"command":"","words":["df","-k","/data"]}`. The computer
  starts it itself and no shell reads them, so a caller does not have to know which shell there is. The bounds are the same. A
  computer whose Athena is older refuses the frame.
* What comes back is records, not frames: a kind byte, a big-endian `u32` length (at most 64 KiB), and that many bytes.
  `1` `OUTPUT`: bytes the command printed. `3` `EXIT`: a big-endian `i32`, its exit code, or 128 and the signal that
  ended it. `4` `FAILED`: UTF-8 saying why the command could not be started; the stream ends after it.
* The caller ends a command by stopping the stream; the computer then ends the command and everything it started. The
  same happens when the caller's grant ends.
* With `"input":true` in the frame the caller keeps its side open and the command reads what it sends: records of the same
  form, `1` `INPUT`, and an empty one for the end of the input. A stream that ends without that one was cut off, and the
  computer ends the command. A computer whose Athena is older refuses the frame.
* Not in this version: output and error apart, and files. They are separate capabilities to come, each with its own name in
  `Welcome.offered` (`docs/cli-design.md`). Another program's port or socket is a [named service](building-on-athena.md).

### A terminal

What `ssh host` does. The same stream, with `terminal` in its frame and both sides kept open:

```text
caller                                                       computer
  {"command":"","terminal":{"term":"xterm-256color",
                            "rows":40,"columns":120}}   ─▶
  INPUT records (what is typed)                         ─▶
  RESIZE records (the window changed size)              ─▶
                                                        ◀─  OUTPUT records (what the terminal shows)
                                                        ◀─  one EXIT record, then the stream ends
```

* The computer runs the command on a pseudo-terminal of that kind (`TERM`) and size; with no command, the shell of the
  person signed in there, as when they sign in. `term` is at most 64 bytes of letters, digits and `-_.+`; rows and
  columns are not zero.
* The caller's records have the same form as the computer's. `1` `INPUT`: bytes typed. `2` `RESIZE`: two big-endian
  `u16`, rows then columns. A kind a side does not know is passed over.
* The caller hangs up by ending its side of the stream, or by going away; the computer then hangs the terminal up, as
  when a window is closed, ends what does not leave within two seconds, and sends no `EXIT`. The same happens when the
  caller's grant ends.
* A computer from before terminals does not read the frame (it has a field it does not know) and resets the stream
  with close code `5`; a caller says then that the computer's Athena is older.

## Another program's stream: `athena/service/1`

The person of a device names a program that runs there and allows it to one paired device ([building on
Athena](building-on-athena.md), [decision 0003](decisions/0003-named-services.md)). Each bidirectional stream is one use of it.

```text
caller                                  device
  {"service":"notes"}  (one frame)  ─▶
                                    ◀─  one byte, 0: the program is reached
  bytes of the program             ◀─▶  bytes of the program
```

* A name is 1 to 32 small letters, digits and `-`, a letter first. The caller never names an address.
* After the byte nothing is Athena's: no record, no bound, no order but that of the stream. Either side may end its own
  direction; when the program ends its, the stream is over.
* What cannot be served is a reset with a close code. `1`: no such service, or not for this caller, which are not told apart.
  `2`: allowed, and the program does not run. `3`: 8 streams are open on this connection. `4`: the right ended while the stream
  was open. `5`: the frame is not one. A caller with no service at all has its connection closed with `1`.
* A stream that nobody reads holds up itself alone.
* `Welcome.offered` names what the caller may reach as `service:NAME`. An older caller passes over it. An older device does not
  know the protocol, and the connection is not made.

A program on a socket may be told who calls, before the caller's first byte: one line of JSON, at most 4 KiB with its `\n`.

```json
{"version":1,"key":"<64 hexadecimal digits>","name":"Pocket"}
```

`key` is what the connection proved. `name` is the caller's claim and may be missing. More may be said later, so a program
passes over what it does not know.

## A device's own name and picture: `athena/card/1`

A device's name and picture are its own, kept on it; another device keeps only what it was last told, to show while
the device is away, and never edits that. To change them from another device, the device is asked:

```text
caller                                             device
  {"name":{"name":"Pocket"}}       (one frame) ─▶
                                               ◀─  {"card":{"name":"Pocket","picture":"…"}}   who it is now
```

* The request is one frame, one of `{"name":{"name":"…"}}` (1 to 40 characters on one line, as in a card) and
  `{"picture":{"present":true|false}}`. After `present: true` exactly 65536 bytes follow on the stream: the picture as
  128×128 straight RGBA, raw, so that no image decoder sees bytes from another device. `present: false` takes the
  picture away.
* The device changes only for a caller it lets in (one that holds any grant there: the same test as for `Welcome`),
  decided before a byte of a picture is read. Whoever may use a phone's ADB or run commands on a computer can do far
  more there than name it. Others are closed with code `1`.
* It keeps the change where it keeps who it is, says it in every answer from then on, announces itself under the new
  name, and answers with its card as it is now. Close code `2`: the device takes no changes, or could not keep this
  one. Nothing is queued anywhere: a device that is away is not changed.
* A device from before this protocol fails the handshake (no protocol in common, TLS alert 120); a caller says then
  that the device's Athena is older.

## Presence: `athena/presence/1`

Whether a paired device is there and awake. The caller opens the connection; the device opens one stream to the caller
and only writes on it: one byte at once (`0` awake, `1` asleep), the byte again at every change, and every 10 seconds
while it is awake and nothing changes. A caller that hears nothing for 35 seconds from a device that said it is awake
takes it as gone, as when the connection ends.

A device that sleeps is left alone. It says `1` once and no beat after it. A caller that hears `1` hangs up, keeps the
device as asleep, and asks again after 5 minutes, or sooner when it has a reason to (the device is announced again on
its network). An open connection is not free for a phone that sleeps: the path under it is kept alive every few
seconds. Whatever is asked of a sleeping device (its ADB, a command) is asked at once, by connecting: it does not wait
for the device to say it is awake. A caller that stays is not sent away and is told when the device wakes.

A phone that sleeps and is reached from anywhere also stops announcing itself, and announces itself again as it wakes:
that is what a caller on its network takes as the reason to ask again at once. An ADB connection to a phone that sleeps
is closed by the desktop after 5 minutes with nothing carried on it, and opened again when the phone is awake; one in use
stays.

A byte this version does not know is passed over. Only a caller the device has granted something to is answered;
another is closed with `REFUSED`, and one whose last grant ends while it listens with `REVOKED`.

## Close codes

| Code | Name | Meaning |
| --- | --- | --- |
| 1 | `REFUSED` | Not allowed (no grant, an expired one, or the protocol switched off). The same code for every reason. |
| 2 | `UNAVAILABLE` | Not offered now (for example no ADB port is known on the phone). |
| 3 | `BUSY` | The host serves as many callers as it allows. |
| 4 | `REVOKED` | Allowed before, and no longer: revoked or run out while connected. |
| 5 | `PROTOCOL` | The caller sent something this host does not accept. |

## Capabilities

| Name | For | What it allows |
| --- | --- | --- |
| `adb_tunnel` | a remote device | Reach the host's ADB port through the tunnel: full control of the device, as over USB. |
| `local_api` | an app on the phone | Use Athena's native Binder API or a supported compatibility interface. Never offered over the network. |
| `shell` | a remote device | Run commands on a computer as the person signed in there, as `ssh` does: full control of that account. |
| `service:NAME` | a remote device | Reach that one program and nothing else. Kept apart from the others, in `services.json`; it needs a pairing and goes with it. |

A grant is `(principal, capability, lifetime)`; a lifetime is *until revoked* or *until a moment*. A remote device's
principal is its key; an app's is (Android user, package, signing certificate), so a grant of one kind can never admit
the other.

## Native Android client

This is the privileged service. For a program on a paired device, which needs none of it, see
[Building on Athena](building-on-athena.md#from-an-android-app).

The single native Binder contract is API 1, independent of network protocols. `Athena.connect(context)`
checks the package owning `ro.athena.api`; use the certificate-pinned overload when the publisher
is known. The `service` provider call returns `ro.athena.api.IAthenaService` or an error. See
`android/client-athena` for a client whose only dependency is the Athena SDK.

On a worker, connect, check `describe()` for the required mode, then `listen()` before requesting
access. `standing()` returns `NOT_ALLOWED`, `WAITING`, a deadline in Unix milliseconds or `FOREVER`.
Attachment is not approval. Request only on user intent and recheck `allowed()` before work.
For supported requests, `WAITING` is nonterminal: keep the original listener attached.
Only a current grant or an explicit **Deny** completes a permission request. Backgrounding
the prompt, checking before a grant, expiration and an unavailable manager do not produce
a negative user decision. A denied caller may ask again. A blocked operation is separate
from an answer and remains blocked until there is a valid grant.
Failure of a running command is not itself proof of revocation; query the live state.

The SDK and manager ship together. Restart the privileged service after an update: `connect()`
rejects an incomplete development build even if it reported the same number. `serverVersion()`
is diagnostic, not a feature switch. `bindUserService(MyBinder.class, connection)`
accepts a public Binder from the attached app's APK, built with its package `Context` or a no-arg
constructor. Keep the returned `Athena.Binding` and close it when finished. Callbacks run on the
main thread. Startup failure is `onNullBinding`, subsequent loss is `onServiceDisconnected`;
explicit close suppresses queued callbacks. Reconnect and recheck consent after a server restart.
Bindings are shared per caller UID, PID and class. The last close, client death or lost grant
ends the worker. User services have no daemon mode. `ro.athena.api.NATIVE_ONLY=true` in application
metadata opts out of compatibility Binder delivery by Athena. It grants no access.

## Writing a network client

1. Make or load an Ed25519 key and keep it: it is the client's identity on every device. A program that already has
   such a key for an iroh endpoint of its own (Peersus does) uses that one: Athena knows a caller by its key and by
   nothing else.
2. Find the device: its connect code, or its announcement on the network.
3. Pair, beside the device, with ALPN `athena/pair/1`: show the five numbers, send the sequence the person tapped.
4. Connect with ALPN `athena/control/1`; send a `Hello` with a card; read the `Welcome`. On close code `1` the device
   no longer allows this key: pair again.
5. With `adb_tunnel` offered, open connections with ALPN `athena/adb/1` and carry each local TCP connection over one
   bidirectional stream. With `shell` offered, open a connection with ALPN `athena/shell/1` and one stream per command
   or terminal.
6. To show whether the device is there, connect with ALPN `athena/presence/1` and listen; hang up when it says it
   sleeps, and ask again later.

The Rust crates do all of this: `athena_net::pair::pair`, `athena_net::control::hello`, `athena_net::tunnel::listen`,
`athena_net::shell::run` and `athena_net::shell::terminal`, `athena_net::card_change::change`, and on top of them `athena_app::session::open`, which also connects `adb`. A client that
cannot use them (another language, a WebAssembly extension) needs only the frames above: `athena-api` and
`athena-core` hold them and the pairing arithmetic without any I/O.
