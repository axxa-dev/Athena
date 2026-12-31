# Building on Athena

Two halves of your program on two devices of one person, from any network: Athena finds the other device, connects to it,
encrypts, and knows who is allowed. You write what goes through. You make no account, no server, no pairing and no key of your
own, and Athena does not know your program: any program may do this.

**State: in development.** It works between computers, tried on Linux and built for macOS. On Windows a program can be reached on a port and is
not told who calls yet. An Android app reaches a program on a computer and can be reached by one, tried on a RedMagic with
Android 16 and on an emulator.

## What each side does

| | |
| --- | --- |
| Your program on one computer | listens on a Unix socket, as it would for a window of its own |
| Its person | names it once, and allows it for one paired device |
| Your program on the other computer | runs `athena connect DEVICE NAME --stdio` and talks over its input and output |

## A program that works

The one that listens, `notes.py`:

```python
import json, os, socket

path = os.path.expanduser('~/.local/state/notes.sock')
if os.path.exists(path):
    os.remove(path)
listener = socket.socket(socket.AF_UNIX)
listener.bind(path)
os.chmod(path, 0o600)
listener.listen()
while True:
    line, _ = listener.accept()
    with line, line.makefile('rwb') as stream:
        caller = json.loads(stream.readline(4096))
        # `key` is proved. `name` is what the device calls itself: show it, decide nothing by it.
        stream.write(f'hello, {caller.get("name", caller["key"][:8])}\n'.encode())
        for said in stream:
            stream.write(b'you said: ' + said)
            stream.flush()
        stream.flush()
```

On that computer, with a device that is paired already:

```sh
athena offer add notes --socket ~/.local/state/notes.sock
athena offer allow notes --on Laptop --always
```

And on `Laptop`:

```sh
echo 'something' | athena connect Desktop notes --stdio
```

`athena devices --json` says which devices there are, whether each is there, and in `services` what it offers this one, as it
last said. `--watch` says it again whenever something is different ([cli.md](cli.md#for-another-program)).

## From an Android app

The library is `android/api`, with no dependency of its own: `cargo xtask android-dev` leaves it in
`target/distribution/android/debug/sdk/athena-api.aar`. No permission is declared, and Athena's privileged service need not run.

```java
AthenaConnections.bind(this, new AthenaConnections.Listener() {
    @Override public void ready(AthenaConnections athena) {
        if (athena.devices().isEmpty()) {
            // The person chooses one of their devices, in a window of Athena's over yours.
            startIntentSenderForResult(athena.choose("notes").getIntentSender(), 1, null, 0, 0, 0);
        }
    }
    @Override public void gone(String why) { }
});

// Later, on a thread of your own:
AthenaConnections.Device device = athena.devices().get(0);
try (AthenaConnections.Stream stream = athena.open(device.key, device.service)) {
    stream.output().write("something\n".getBytes(StandardCharsets.UTF_8));
    int count = stream.input().read(buffer);
}
```

- Your app learns only of the devices its person chose for it, not of the others nor how many there are. Ask again with `choose`
  for one more. The person takes a choice back in Athena, under Access, and its open streams end.
- **Once for all.** The first choice in that window is "All my paired devices": then `devices()` is every paired device that offers
  the service, `callers()` every one that may reach the phone, also those paired later, and `everywhere(name)` is true. One word
  holds for both directions, so ask for `choose` or `chooseCaller`, not for both, and for neither while `everywhere` is true.
- Two people's words are needed: here the person chooses the device for the app, and the device allows this phone the service.
  `Refused.why` tells the cases apart: `REFUSED_NOT_CHOSEN`, `REFUSED_AWAY`, `REFUSED_NOT_OFFERED`, `REFUSED_NOT_RUNNING`.
- The program on the computer is told the key and the name of the phone, not which app of it calls.
- Bind while your window is in front, and close the streams when it leaves: they keep the network of the phone awake.
- Pin Athena's certificate with `bind(context, signingSha256, listener)` if a false Athena would harm your app.

### Being reached

An app can also be the side that waits, for a computer or another phone that wants something of it:

```java
athena.offer("files", (stream, caller) -> {
    // On a thread of its own for each stream. `caller.key` is proved, `caller.name` is what the device calls itself.
    try (stream) {
        stream.input().transferTo(somewhere);
    }
});
if (athena.callers().isEmpty()) {
    // The person lets one of the paired devices in, in a window of Athena's over yours.
    startIntentSenderForResult(athena.chooseCaller("files").getIntentSender(), 2, null, 0, 0, 0);
}
```

On the computer it is a service like any other: `athena connect Phone files --stdio`.

- A name belongs to the app the person first let a device to, until the last such right is taken back. `chooseCaller` refuses a
  name that another app has.
- Pairing is one direction at a time: a device the phone reaches may not reach the phone. `anyCaller()` says whether one could be
  let in at all; if not, `chooseCaller` has nothing to choose, and the person pairs with the phone from that device first.
- Offer again after every `bind`: what is offered goes with the connection. The right stays.
- **Android freezes an app nobody sees**, and then the computer is told that the program does not run. Hold a foreground service
  of your own for as long as devices should reach you, and no longer.
- The person must have Athena on, for this phone to be reached at all: `reachable()`.

`android/client-athena` is a small app that does all of this.

## What to know

- **Who calls.** The line comes first and only on a socket. Check that the other end of the socket is of your own account
  (`SO_PEERCRED`, `getpeereid`) before you believe it. Another program of the same account can write such a line too: it tells
  devices apart, not the programs of one person.
- **What a device may do** in your program is yours to decide, by `key`. Athena decides only whether it reaches you.
- **Without the line.** A program that has a client's first words of its own (`sshd`, a database) is offered with `--plain`, or
  with `--port`, and has to ask for its own proof.
- **When it ends.** A lost network, a right taken back and a program that ended all end the stream. Start again and ask for the
  state anew; nothing is kept or sent twice.
- **At rest** a stream sends nothing, but the connection under it is kept alive every few seconds. Close it when nobody looks,
  above all on a phone.
- **How many.** 8 streams on a connection. One that is not read holds up itself alone, so what a person does and what is copied
  may each have their own.
- **Why not** is in the exit code of `connect`: `69` the device is away, `76` your program does not run there, `77` it is not
  allowed.

Without the `athena` program, in any language, the way is the protocol itself: [Writing a network
client](protocol.md#writing-a-network-client), and then `athena/service/1`.
