# Building on Athena

Two halves of your program on two devices of one person, from any network: Athena finds the other device, connects to it,
encrypts, and knows who is allowed. You write what goes through. You make no account, no server, no pairing and no key of your
own, and Athena does not know your program: any program may do this.

**State: in development.** It works between computers, tried on Linux and built for macOS. On Windows a program can be reached on a port and is
not told who calls yet. An API for Android apps is being built.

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
