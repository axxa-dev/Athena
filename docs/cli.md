# The `athena` command line

`athena` does from a terminal everything the desktop window does. Everything it has to say goes to standard output;
a failure is one line on standard error (`athena: …`) and a non-zero exit code. Commands that only read or change
local state open no network socket.

```text
athena [--home DIR] <command> [options]
```

`--home DIR` (or the `ATHENA_HOME` variable) chooses where the key, the profile, the saved devices and the settings
are kept. Without it: `$XDG_DATA_HOME/athena`, else `%APPDATA%\athena` on Windows, else `~/.local/share/athena`.

Build it with `cargo build -p athena-app`; the binary is `target/debug/athena` (`--release` for an optimised one).

Athena reaches **devices**: a computer gives a terminal and runs commands, as over `ssh`; a phone gives its ADB.
The same commands name either; what a device is, it says itself when it answers.

```sh
athena devices            # the devices this computer knows, what each is, and whether it lets this computer in
athena connect lab          # a computer: a terminal until the shell exits or you type ~. on a new line
athena shell lab uname -a   # one command, with the remote exit status
athena connect pocket       # a phone: a local port to its ADB, until Ctrl-C
```

```text
$ athena devices
0123abcd  pocket  phone     paired      reached 40s ago
4567cdef  lab     computer  paired      reached 12s ago
89abcdef  tablet  -         not paired  never reached
```

What a device is (`computer`, `phone`) is what it last said it lets this computer do; `-` until it answered once
(`athena caps NAME` asks it). `athena list` is another list: who is let in **here**, to use this computer.

## A computer: a terminal, as over `ssh`

```text
$ athena connect lab
user@lab:~$ htop
user@lab:~$ exit
Connection to lab closed.
```

The computer runs the shell of the person its Athena runs as, as when they sign in, on a terminal of this terminal's
kind (`TERM`) and size; a window that changes size is followed. Live input, including Ctrl-C, goes to the shell. Its exit
code is `athena`'s. To leave a session that no longer answers, type `~.` at the start of a line, as with `ssh`
(`~~` there sends one `~`). It needs a terminal here: with input from a pipe, give a command instead
(`athena shell NAME COMMAND`). A computer whose Athena is from before terminals says so; update it there.

On Unix, if the desktop service already has that computer open, both commands and terminals borrow a new stream
on its shell connection. Closing one stream does not close the window's connection. Without the service, with an
older service, or when explicitly overriding a local-only network, the CLI uses the same session opener as the UI.
The capability check and the operation share one local endpoint. The control and shell protocols remain distinct.

### Scrollback on Unix

In a regular shell, press **Page Up** to read earlier output without sending navigation keys to the remote host.
The viewer keeps up to 2,000 screen rows in memory for this session, not on disk. Use the mouse wheel, arrow keys,
Page Up / Page Down, or Home. Press **q** or **End** to return; ordinary typing also resumes live input. Resizing or receiving
more than 256 KiB of output while reading also returns you to live output. The live stream itself is not reformatted.

When tmux negotiates SGR button-motion reporting, the plain wheel browses rows seen by this client without
entering tmux copy mode. Scroll down to return, or type: the live cursor is restored before the first key is sent.
For tmux's complete pane history (including before attachment), use your prefix and `[`; leave with `q`.
Other full-screen programs retain their mouse controls. Scrollback does not keep a shell alive after disconnection.

The terminal emulator launching `athena connect` controls fonts and zoom. The app's font preference applies to its
own Terminal and Console, not to the emulator.

## A phone: Athena as `adb`

The usual way: once per phone, pair with it; after that, use it by name.

```sh
# Copy the full code from Connect; this example shortens the key for display.
athena pair 0123abcd…0fee@phone.example:40400
athena shell pocket getprop ro.product.model
athena shell pocket
athena adb pocket install app.apk
athena adb pocket push notes.txt /sdcard/Download/
athena logcat pocket -s ActivityManager
```

A phone lets in only a device paired with it. `athena pair` reaches the phone the way this computer reaches anything
(see Requirements) and prints five numbers; the phone shows the same five in another order, with this computer's
name, picture and key. Type them in an order you choose, then tap the same order on the phone. The numbers are what
makes the pairing, wherever the two devices are; a phone its person keeps to its own network pairs there only, and
says so.

```text
$ athena pair 0123abcd…0fee@phone.example:40400
numbers  5  22  1  67  23
Type the five numbers in an order you choose ("5 22 1 67 23"), then tap the same order on the phone. An empty line cancels.
67 5 23 1 22
paired with pocket
```

A phone that is not paired with this computer refuses every other command: `the phone does not know this device: pair
with it again, beside it`.

What `shell`, `adb` and `logcat` do under the hood: they ask the phone, open a local port on `127.0.0.1` that leads to
the phone's own ADB daemon through Athena's encrypted tunnel, run `adb connect` to it, then run
`adb -s 127.0.0.1:PORT …` with your terminal as its own. When adb ends, the port is closed and adb disconnected. The
exit code is adb's.

To keep the port open for other tools (Android Studio, scrcpy), use `connect`:

```text
$ athena connect pocket
adb -s 127.0.0.1:41009
Ctrl-C to stop
$ scrcpy -s 127.0.0.1:41009
```

### Naming a device

Wherever a command takes `DEVICE`, give one of:

* its name, without regard to case (`pocket`, `lab`);
* the start of its key, at least 4 characters (`0123`);
* a whole connect code, `KEY@ip:port`, `KEY@name:port` (a DNS name, looked up each time, so a device behind a name
  that moves is found where it is) or the key alone; it is remembered as if `add` had been run. Local discovery never
  replaces a saved DNS name with a transient LAN address.

A device's name and picture are its own: what is kept here is what it sent the last time it answered. Nothing is
given to a device here only. `athena rename DEVICE NAME` asks the device itself to take the name, so it has to be
paired with this computer and reachable at that moment; nothing is kept to be sent later. It answers with the name it
now has, and every device that knows it shows that name from its next answer. A device whose Athena is from before
this says so.

### Requirements

* `adb` on the `PATH`, or its path in `ATHENA_ADB`.
* A phone that paired Athena with its own Wireless debugging speaks ADB for this computer: the pairing is all that
  is needed. A phone that did not passes adb's bytes as they are, and must then already trust this computer's **adb
  key** (USB debugging or wireless debugging authorised once); if it does not, the error says so.
* A command goes out as chosen under Network for this computer (the window's Network card): from anywhere, directly
  when the two devices find a path and through a relay when they do not, until someone chooses "this network only";
  `--internet` reaches beyond this network even then. A computer set to listen on one address goes out from that
  address, and then only what that address reaches is reached.

## Commands

| Command | What it does | Output |
| --- | --- | --- |
| `id` | Print this computer's identity (its public key, 64 hex characters). | the key |
| `profile [--name N] [--picture FILE \| --no-picture]` | Show, or change, the name and picture other devices are shown. A picture is a PNG or JPEG; its middle square is kept at 128 px. | `name`, `picture`, `identity` lines |
| `reset-identity --yes` | Make this computer a new device: a new key. Every device must allow it again. The old key is kept once as `identity.key.previous`. Without `--yes` it refuses. | the new key |
| `pair DEVICE` | Pair with a device that has a screen: five numbers on both, typed here and tapped there in the same order. | `paired with NAME` |
| `unpair DEVICE` | End the pairing (the device is told when it can be reached) and forget it here. | `unpaired NAME` |
| `add CODE` | Remember a device by its connect code, without pairing. | `KEYPREFIX  NAME` |
| `devices` (also `phones`) | The devices this computer knows. | `KEYPREFIX  NAME  KIND  paired\|not paired  reached Ns ago` per device; how to connect, on standard error |
| `devices --json [--watch]` | The same for another program: see [below](#for-another-program). | one line of JSON; with `--watch` another one whenever something is different |
| `rename DEVICE NAME` | Ask a paired device that is reachable now to take this name; it keeps it itself. | `KEYPREFIX  NAME`, the name it answered with |
| `forget DEVICE` | Forget a device. | `forgot NAME` |
| `caps DEVICE` | Ask a device what it lets this computer do. | `name NAME`, then one capability per line (`adb_tunnel` a phone's ADB, `shell` a computer's commands and terminal) or `nothing offered` |
| `connect DEVICE [--port P] [--no-adb]` | A computer: a terminal on it. A phone: open a local port to it and connect adb to it, until Ctrl-C; `--no-adb` only opens the port. | the terminal; for a phone `adb -s 127.0.0.1:P` (or `adb connect 127.0.0.1:P`) |
| `connect DEVICE SERVICE --stdio` | Another program's service on that device, over this program's input and output ([building-on-athena.md](building-on-athena.md)). | what that program sends |
| `adb PHONE ARGS…` | Run `adb -s <phone> ARGS…`. | adb's own; exit code adb's |
| `shell DEVICE [COMMAND…]` | One command on the device, or its shell without one: a computer's own shell (a terminal, as `connect`), a phone's `adb shell`. | the shell's; exit code the command's |
| `logcat PHONE [ARGS…]` | `adb logcat ARGS…`, until Ctrl-C. | the log |
| `update [--install]` | Whether there is a newer Athena on GitHub; `--install` puts it in place of this one if its list is signed (see [Updates](desktop.md#updates)). One that was built by hand says so and asks nobody. | `VERSION  PAGE` of the newer one |
| `extension …` | Pages others make for your devices: see [Extensions](#extensions). | |
| `reports [NAME]` | What was kept of the times Athena failed on this computer; with a name, that report. `--forget` deletes them. `--capture on` has the programs watched for crashes from their next start on, which keeps a minidump of one (Linux; see [Diagnostics](desktop.md#diagnostics)). | one per line: its name, when, how much, what |

The commands that open a connection (`pair`, `connect`, `caps`, `rename`, `adb`, `shell`, `logcat`) take `--internet` to go
beyond this network when Network says this network only.

### This computer as a host

The same program is also the host side, with no window: a server whose commands the devices it allowed run, or this
computer's own ADB offered to them (which is how the tunnel is tested without a phone).

| Command | What it does |
| --- | --- |
| `serve --shell [--internet]` | Run the commands of allowed devices, and give them a terminal, as the person who started it, as `sshd` does. A device let in may also rename this computer (`athena rename`), which is said on standard output. Prints `identity KEY` and, on this network, `connect CODE`. Ctrl-C stops; `kill -HUP` has it read again what is kept, for whoever changed that by other means than `athena`. |
| `serve --adb 127.0.0.1:5555 [--internet]` | Serve the ADB daemon at that loopback address to allowed devices instead. |
| `service install --shell [--internet]` (or `--adb ADDR`) | Write a service of yours for that `serve` and start it: the system starts it with the computer and brings it back when it fails. Again, to change what it offers. Linux with systemd; it says so when the system will stop it at sign-out. |
| `service status` / `service remove` | Whether it runs; stop it and take it away (the key and the grants stay). |
| `grant KEY --always --allow shell` | Allow a device this computer's commands: what a line of `authorized_keys` gives. `--allow adb_tunnel` (the default) allows the ADB instead; `--for 2h` in place of `--always` (`90s`, `15m`, `2h`, `7d`). |
| `offer add NAME --socket PATH [--plain]`, `offer add NAME --port P` | Name a program of this computer that paired devices may be let to. Nobody is let to it by this. On a socket it is told which device calls, unless `--plain`. |
| `offer allow NAME --on DEVICE --always` | Let one paired device to it; `--for 2h` in place of `--always`. |
| `offer deny NAME --on DEVICE`, `offer remove NAME` | Take that back, or offer it no more. Open streams end at once. |
| `offer list [--json]` | What is offered, where it is, and to whom. With `--json`, for another program: who is let in now, by key; `until` is a Unix time, or null when it is until it is taken back. |
| `revoke KEY` | Take it back; its open sessions end, in a running `serve` or service alike. |
| `list` | Who is let in here, what each may do and for how long: `peer:KEY  WHAT  until revoked  NAME`. Not the devices this computer reaches: that is `devices`. `list --json` says it to another program in one line: `{"version":1,"allowed":[{"key","name","what","until"}]}`, those let in now, `until` a Unix time or null. |

Whatever a command changes here, a `serve` or a desktop service that runs in the same folder has read when the command
ends: who is let in, the devices, this computer's name, picture and identity, the settings. If it does not answer, the
command says so and fails; the change is kept, and counts when the service starts again.

Where the only way out is an HTTP proxy, `serve --internet` reaches the relays through it when `HTTP_PROXY` or
`HTTPS_PROXY` is set in its environment (a systemd service does not have the variables of your shell).

A server has no screen to tap five numbers on. It is trusted as `ssh` is: on the server, over the access its person
already has, `athena grant KEY --always --allow shell` with the key `athena id` prints on the computer that will use
it; on that computer, `athena add KEY` with the server's own key, then `athena connect NAME` for a terminal or
`athena shell NAME uname -a` for one command. A command's output is its own and its exit code is `athena`'s. A pipe,
file or socket on `athena`'s input is passed to the command, as `ssh` does (`athena shell NAME 'cat > notes' < notes`);
`-n` passes nothing, for a script that reads that input itself. A terminal or `/dev/null` is never passed on. Input cut
off before its end stops the command. A computer whose Athena is older refuses a command with input; update it there.

### For another program

`athena devices --json` says all of it in one line. What is there stays as it is, and more may come beside it, so pass over what
you do not know; a `version` other than 1 means something else.

```json
{"version": 1, "devices": [{"key": "9f3c…", "name": "Lab", "kind": "computer", "paired": true, "state": "here", "terminal": true, "services": ["notes"]}]}
```

| Field | |
| --- | --- |
| `key` | What it is known by, whatever it is called. Every command takes it for the name. |
| `kind` | `phone`, `computer`, or `unknown` until it answered once. |
| `paired` | Both people agreed: it lets this computer in, and is let in here. |
| `state` | `here`, `asleep` (reached, and it says so), `away`, or `unknown`: it is not paired, or the background service does not run. |
| `terminal` | `athena connect KEY` gives a terminal on it. |
| `services` | The services of other programs it offers this computer, as it last said: `athena connect KEY notes --stdio`. |

`--watch` writes the whole line again whenever something in it is different, and ends with the service. Why `connect` ended is in
its [code](#exit-codes).

### Extensions

What an extension is, and what keeps it apart, is in [extensions.md](extensions.md). The window runs them.

| Command | What it does |
| --- | --- |
| `extension list` | What is installed: its id, version and name, its pages, each right with its commands, and what is allowed on which device. |
| `extension show FILE` | The same of a file, its licence, its notice, and the line that installs it. Nothing is installed. |
| `extension add FILE --agree DIGEST` | Install it, or another version of one that is here. The digest says which file you read about; without it, what there is to read is printed and nothing is installed. It may do nothing until you allow it, whatever the version before had. |
| `extension allow ID RIGHT --on DEVICE [--ask]` | Give it a right it asks for on one device, or on this computer with `--on here`. With `--ask` the window asks before each command. |
| `extension deny ID [RIGHT --on DEVICE]` | Take that right back, or with the id alone everything it has. The next command is refused. |
| `extension did` | What the extensions did: each command, where and when, and what came of it. |
| `extension remove ID` | Let go of it, and of everything it kept. |
| `extension pack FOLDER MODULE [-o FILE]` | For whoever makes one: put a module together with its manifest, languages and picture. |

## Files

All in the `--home` folder:

| File | What it holds |
| --- | --- |
| `identity.key` | This computer's secret key (mode 0600). Never print or copy it. |
| `identity.key.previous` | The key replaced by the last `reset-identity`. |
| `profile.json`, `profile.rgba` | The name, and the picture as 128×128 raw pixels. |
| `phones.json` | The devices added: key, last connect code, the name and picture each last sent, what it offers, last answer. |
| `settings` | The window's choices (appearance, accent, motion). |
| `extensions/` | The extensions, what each may do on which device (`rights.json`), what each keeps (`kept/`), and what they did (`did/`). |
| `diagnostics/` | What was kept of the times Athena failed (`athena reports`). |
| `grants.json`, `cards.json` | Only when serving: who is allowed, and the names and pictures they sent. |
| `services.json` | The services offered here, and which device may reach which. |

## Exit codes

`0` success; `1` an error of Athena's (the line on standard error says which). `connect`, `shell`, `adb` and `logcat` end with
the code of the command or the shell they were for, or `130` after Ctrl-C. When there was none, because Athena did not get
that far:

| | |
| --- | --- |
| `69` | The device was not reached: its host is off, or it is away. |
| `76` | The device allows that service, and the program behind it does not run there. |
| `77` | The device does not let this one in: it was never paired, or was unpaired there. For a service: there is none of that name for this computer. |
| `255` | Anything else, as with `ssh`. |

A shell may end with any of these too. A terminal that was open says `Connection to NAME closed.` on standard error as it
ends; one that was not opened says `athena: ` and why.
