# `athena` in place of `ssh`: a proposal

Partly built. What exists is in [`cli.md`](cli.md); this is what would make `athena` the command a person types where
they type `ssh` today, on their own computers and servers. Built since this was written (2026-12-14): a host with no
window (`athena serve --shell`), the grant made on the server (`athena grant KEY --allow shell`, the first of the three
ways below), one command on a computer with its exit code (`athena shell NAME COMMAND`), the service written by
Athena itself (`athena service install`), Athena's own terminal (`athena connect NAME`, or `athena shell NAME` with no
command: a pty with its size, in the shell protocol and under the `shell` capability, not one of its own as proposed
below), and `athena devices` for the devices kept (`phones` still answers; `list` stays the grants, and says so).
On Unix, the CLI can now open a stream on a computer connection already held by the desktop service.
The full service-first design below is still a proposal.

## What there is now

* `connect` and `shell` use the same session opener as the desktop. On computers, a PTY and a single command are
  two kinds of request on the same shell protocol; a phone offers ADB instead.
* Without a compatible running service or an open connection, a command uses its own endpoint. It does not
  start the desktop service. Explicit network overrides still apply.
* The network setting controls where pairing is accepted. A server without a screen can grant a public key
  access through an existing trusted administrative session.
* `devices` lists known devices; `list` lists incoming grants.

## The shape proposed

One background service per person, one endpoint, and a command line that only asks it.

```text
athena discover                 the devices announced on this network
athena pair DEVICE              pair with one of them, beside it (five numbers on both)
athena list                     the devices kept: name, key, there/asleep/gone, what each offers
athena list DEVICE              what that device offers this one, asked now
athena shell DEVICE [COMMAND…]  a terminal there, or one command: its input, output, error and exit code
athena connect DEVICE [SERVICE] keep a session; bring a service of the device to this computer
athena forget DEVICE            unpair
athena status                   the service, the network choices, the relay in use
athena serve [--shell] [--adb ADDR] [--service NAME=PORT]…   be a host without a window
athena grant KEY [--allow NAME]…  /  athena revoke KEY  /  athena grants
```

`DEVICE` is a name, the start of a key or a connect code, as now. One verb for both kinds of device: `athena shell`
gives a phone's ADB shell or a computer's shell, whichever the device offers (the session code already chooses so).

### As `ssh`

| `ssh` | `athena` |
| --- | --- |
| `ssh host` | `athena shell host`: a terminal (pty) with its size and its signals, when input is a terminal |
| `ssh host cmd`, `cmd \| ssh host cmd2` | `athena shell host cmd`: input carried, output and error apart, the command's exit code |
| `ssh -L 5432:localhost:5432 host` | `athena connect host postgres` (a service the host named), or `--to 5432` for the local port |
| `scp`, `rsync`, `git` over ssh | through a service: see "Two ways" below |
| `~/.ssh/authorized_keys` | the host's grants: `athena grant KEY` there, or pairing |
| `~/.ssh/known_hosts` | the devices kept: a device is its key, there is nothing to confirm at first connect |
| `ControlMaster`, `ssh-agent` | the background service: it holds the key and the connections |

Standard output and standard error stay the command's own. What Athena has to say (`waiting`, `connected`, why it failed)
goes to standard error and never into a pipe; the exit code is the remote command's, `255` when Athena itself failed (as
`ssh` does), `130` after Ctrl-C.

### One service, kept

`athena connect DEVICE` and the first `athena shell DEVICE` start the background service when it does not run; it keeps
the endpoint and one connection per device for as long as commands use it, and ends by itself some minutes after the
last one (a host stays). A second command then costs a stream, not a connection. Ctrl-C ends the command or the local
port, never the host at the other end.

The window's service is this service already (`daemon.sock`, the frames of `ipc.rs`), but it is built with the
interface. Its work moves into `athena-app` so that a server builds it without a graphics library; the window, the
command line and `athena serve` then ask one service, and a device is one endpoint to the network.

### Services: what a host offers, named

A host says what it offers by name in its `Welcome` (`offered`). Today the names are `adb_tunnel` and `shell`. The
proposal is one more kind, **a named service**: the host's person names a loopback port (`athena serve --service
postgres=5432`, or a line of its settings), and a device allowed that name gets streams to that port and to nothing
else, exactly as the ADB tunnel reaches the phone's own ADB port and nothing else. `athena list DEVICE` shows the names;
`athena connect DEVICE NAME` brings one here.

That is what makes the command line agnostic: a service added on a host tomorrow shows on every device paired with it at
the next `list`, with no new version of anything. A name a client does not know is shown and can be connected to; it is
never guessed at.

### Two ways to be `ssh`, not exclusive

1. **Carry `sshd` itself.** A server names its own `sshd` as a service (`--service ssh=22`) and listens for `ssh` on
   loopback only. On the client, `ProxyCommand athena connect %h ssh --stdio` in `~/.ssh/config`. Everything OpenSSH
   does works unchanged (terminal, `scp`, `rsync`, `git`, agent, forwarding); Athena adds reaching the server from
   anywhere by its key, through whatever network there is, with no port open to the internet. Needs: named services,
   `--stdio`, the service kept. No terminal code in Athena.
2. **Athena's own terminal.** A capability of its own (`terminal`): input, a pty with its size and signals, output and
   error apart. No `sshd` on the host; the same on a computer, on Windows and, through ADB, on a phone. It is the
   "SSH over any network" Athena is meant to be; it is also the larger work, and the part an extension in another
   program (Peersus) needs.

The first is days of work and serves the servers at once; the second is the product.

## A server cannot be paired today

Pairing needs a person beside each device, and a server has neither a screen nor a place beside it. Three ways, from the
least new:

* **A grant made on the server** over the access its person already has (its console, or `ssh` once):
  `athena grant KEY --allow shell`. It is `authorized_keys`: no new protocol, and exactly as trustworthy as the channel
  the key was typed through. `athena grant` exists; it grants the ADB tunnel only and needs `--allow`.
* **A pairing window**: `athena pair --accept` on the server lets one device pair from afar for two minutes, the five
  numbers shown in that terminal. The same ceremony; the rule "beside each other" becomes "its person opened the door".
* **A code used once**, printed by the server and given to `athena pair DEVICE --code`: no second terminal at the
  moment of pairing, and a secret that must travel safely.

## To decide

1. **How a server is trusted first**: the grant on the server (proposed), the pairing window, or a code.
2. **Which `ssh`**: carry `sshd` first and build the terminal after (proposed), or the terminal only.
3. **The background service for everyone** (proposed), or a command line that stays alone and slow.
4. **The names**: `list` for devices and `grants` for grants (proposed; `phones` and today's `list` would go, with no
   alias kept before a first release).
5. **The servers themselves**: which system and processor each has (one static program for `x86_64` and one for
   `aarch64` would cover them), which account commands run as, a service of the system or of that account, whether a UDP
   port can be opened in the provider's firewall (without one every connection goes through a relay), and whether one of
   them is the relay the others use (a stock `iroh-relay`; "My relay" in the Network choices).

Nothing is installed on a server before these are answered.
