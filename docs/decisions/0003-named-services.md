# 0003: A named service, for any program

**Status:** accepted by the owner (2026-12-30), being built. The aim is the owner's (2026-12-30: other programs, Attyx on the phone first, use Athena's
connection, identity and rights instead of making their own; what and how is left to the projects). The particulars are Athena's,
from what Attyx and Minerva said they need. It makes exact what [cli-design.md](../cli-design.md) sketches under "Services".

## Context

A paired device reaches a phone's ADB or a computer's shell, and nothing else. A program that wants its own window on a phone to
talk with its own half on a computer has two ways today. It pairs by itself, and the person pairs everything twice. Or it is given
`shell`, which is the whole account, for a stream that is a terminal and changes what passes through it.

## Decision

| Rule | Why |
| --- | --- |
| The person of the computer registers a service: a name and one local address, a socket of that person or a loopback port. No device can register one or name an address | A device chooses among what was offered. It never says where to |
| It is allowed for one device by its key, for each service apart, with a lifetime. Registering allows nothing, and neither pairing nor `shell` includes it | As with every other right: who, what and until when |
| One protocol, `athena/service/1`, a connection of its own. Each bidirectional stream begins with one frame, `{"service":"NAME"}`. The host answers with one byte, `0`, once the program is reached, or resets the stream with a close code; after it the bytes are the service's, as they come | Athena does not frame, read or bound what two halves of a program say. Several MB in one of their messages is theirs to decide |
| A service is registered as one of two kinds. **Told who calls:** only a socket of the person (on Windows a pipe of theirs), never a port. Before the first byte of the device, Athena writes one line of JSON: its version, the caller's key, and the name the caller gives itself. It ends with `\n` and is at most 4 KiB with it | A reader never waits for more than that. The handshake proves the key to Athena and to nobody after it. A port does not say who wrote the line: any account of the computer could write it, and a page in a browser could try |
| **Plain:** a socket or a loopback port, with the bytes alone. Such a service asks for its own proof, as `sshd` or a database does | Athena's right says which device may reach it, and nothing is said to the service that it could take for a proof |
| A service that is told who calls checks the other end before it believes the line: the account the system names for the socket (`SO_PEERCRED` and its like) is its own. It decides by the key. The name is a claim, and is only shown | Permissions of a file are one check, and are easily set wrong |
| The end of a right ends its streams at once. When the connection goes, both ends are told by the end of the stream | A client starts again and asks for the state anew. Nothing is kept or sent again by Athena |
| What is refused has one answer: not registered, not allowed and unknown are the same `REFUSED` | A device learns nothing of what else is there |
| A device that is allowed is told apart when the program is not there: its stream is ended with `UNAVAILABLE` | "It does not run on that computer" is another thing to do for a person than "no connection" or "not allowed" |
| At most 8 streams on one connection at once | What the ADB tunnel allows. Attyx needs one for a window, two while it connects again |
| An app on the phone asks Athena for a stream by the computer's key and the service's name, and is given one end of a socket. The person allows it for that app, that computer and that service | The key stays in Athena, and an app is its user, package and certificate |
| The person chooses the device in a window of Athena's, which the app starts from its own. The app is told of what was chosen for it and of nothing else. What was allowed is in `app-links.json`, and goes when the device is forgotten | Which devices a person has, and what they call them, is not for every app installed |
| The person may also give an app all their paired devices for a service, in one word: in both directions, and those paired later too. It is one line in Access, taken back as one. Neither pairing nor asking gives it: the person presses it in Athena's window | The owner, 2026-12-31, by way of Minerva: whoever has paired their devices should not be asked again for each one and each direction |
| An app on the phone may also offer a service, as a program on a computer does: it is known by its user, package and certificate, the person allows it for a device, and the app is handed each stream with the same first line. It takes the name with its first right, not by asking, and frees it with the last. It answers with one byte that it has the stream | A phone's files are wanted from a computer as much as the other way around. An app that nobody allowed anything keeps no name from another. Android may have frozen the app, and a device would wait for nobody |
| On a computer, which devices there are, how each is, and which services it offers this one, is told to a program that asks, and again when it is different | Nobody has to ask from time to time |
| On Linux, `athena connect DEVICE NAME --stdio` gives the same on the standard input and output | One contract for whoever writes a program, in any language |
| No name of a program is in Athena's code | A service is somebody's, and any program may have one |

## What it costs at rest

A silent stream sends nothing of its own, but the connection under it is kept alive every few seconds. On a computer that is
little; for a phone that sleeps it is not free ([protocol.md](../protocol.md), "Presence"). So an app closes its streams when its
window leaves the screen, and opens them when it is back. A stream that stays for hours stays for hours of a window in use.

## An older Athena

- An older host does not know the protocol and refuses the connection. The caller sees no service in `Welcome.offered` and says
  that the other Athena is older. An older caller passes over a name it does not know.
- `grants.json` is refused whole by a version that finds a capability it does not know in it, and is never replaced. So the rights
  to services are kept in a file of their own, `services.json`: going back to an older Athena loses the services for that while and
  no pairing.

## What the line does not prove

A program of the same account can open the socket too and write a line with any key. It is not kept out: it can already type as
that person, read the service's files and stop it. The line tells apart the devices that come through Athena; it is no wall
between the programs of one account. A service that needs such a wall has to ask the device for a proof of its own.

## Rejected

- **`shell` for it, with input added.** It gives the account to a program that asked for one socket.
- **The device names a port.** That is every service of the computer, also those that ask nobody because they listen on loopback.
- **An app on the phone with a key of its own.** A second pairing for the same two devices, and a second list to take a right from.
- **The line on a loopback port, with a secret in it.** The secret is one more thing to keep, hand over and lose, for what a socket has
  from the system.
- **Streams that are resumed.** Whoever knows what was lost is the program, not what carries it.

## To be proved before it is published

- A connection from another account cannot be taken for a paired device, and a service told who calls cannot be registered on a
  port. Both are tests, and come before the first service.
- What an open and silent stream costs a phone with its screen on, and how long after a lost network each end is told.

## Review when

The first program uses it on a real phone, or a second one needs something of the first line that Attyx did not.
