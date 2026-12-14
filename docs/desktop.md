# The desktop window

`athena-desktop` is Athena's window on a computer: the devices it reaches (phones and computers), a terminal that runs
on the chosen one, a console of what happened, and the name and picture other devices are shown. It does what the [`athena` command line](cli.md)
does, through the same library (`athena_app::desk`), and keeps its state in the same folder, so a device added in one is
there in the other.

```sh
cargo run -p athena-desktop                     # the window, on this computer's real state
cargo run -p athena-desktop --features demo -- --demo   # the read-only demo, on a fixture
```

## The background service

The window is only a view. This computer's host (devices beside it pair, paired ones run commands here) and the phones
it reaches live in `athena-daemon`, a background service of its own that the window starts from beside itself when it is
not running, and that stays when the window is closed: a paired phone still runs commands here, and phones that were
connected stay connected for `adb`. The two speak over a socket in the state folder (`daemon.sock`), readable by you
alone; the service answers only programs of the same user, and what it says goes to `daemon.log` there.

- One service runs per state folder (`daemon.lock`); a second one leaves at once.
- The host is on whenever the service runs. **Turn off now** on the Computer page is the emergency switch: the host
  stops and stays off, also when the service starts again, until **Turn on**.
- A window of a newer build asks an older running service to end and starts its own, so that the two always speak the
  same calls. Should the service end while a window is open, the window starts it again.
- SIGTERM or SIGINT ends it cleanly: the host says goodbye and every phone is closed.
- On Unix, the CLI can borrow a stream for a computer already open here. The service checks the local user and
  resolves the full device key, never the selected card. Each command or PTY has its own stream and lifetime.

## The window

As Peersus's, it has no frame from the system: its own title bar (press and drag it to move the window, press twice to
maximise it), its own minimise, maximise and close buttons, rounded corners (square while maximised), and grips along
every edge and corner to resize it. The pages are the phone app's own shell: the rail at the bottom rolls between
**Devices**, **Terminal** and **Console**, and the button beside it opens **Computer**. Swiping a page sideways turns it
too.

Everything is changed where it is shown, without separate buttons for it: press a picture to choose another (a small ×
at its corner takes it away, after asking), press a name to edit it (✓ or Enter saves).

Terminal and Console keep the newest output just above their controls, even with only one entry. Older entries
move upwards as more arrive. Scroll up to read without following new output; scroll to the end to resume.
**Runs on** stays beside the command line and selects the device and its history together.

| Devices | Terminal | Console | Computer |
| --- | --- | --- | --- |
| ![Devices](images/desktop-devices.png) | ![Terminal](images/desktop-terminal.png) | ![Console](images/desktop-console.png) | ![Computer](images/desktop-computer.png) |

(Pictures of the `--demo` fixture.)

### Devices

The list has two parts. First the devices paired with this computer, each a card: its picture and name (the ones it
sent), its key, whether it is there, and its state. Then, under a quiet line that says
**Discovered on this network**, the devices found on this network that are not paired, in the same cards, by name: each
has **Pair**. A device stays where it is from the moment it is found, through its pairing (both screens show five
numbers; tap them here in an order you choose, then the same order on the device; **Cancel** stops it at any moment), and
moves above the line only once it is paired. Finding a device asks nothing of it. A device that is not found (another
network, or one whose person chose not to be discoverable) is added by its connect code, in the last card.

| State | Meaning |
| --- | --- |
| Not paired | Found on this network, or added by its code. **Pair** starts the pairing; **Forget** drops one added by its code. |
| Pairing | Reaching the device, or the five numbers to tap. |
| Off | Not connected. **Connect** opens it. |
| Connecting | Asking the device; for a phone, opening the port and connecting adb. |
| Open | A phone: `adb -s 127.0.0.1:PORT` reaches it; any tool using adb sees it; **Copy serial**. A computer: the terminal runs its commands. **Use here** (the terminal, and a phone's log, run on it), **Disconnect**. |
| Failed | Why, in words. **Connect** tries again. |

A device's name and picture are its own, kept on it. What is shown here is what it sent last, kept in `phones.json` to
show while it is away; it is not edited here. Pressing the name or the picture of a device that is paired and there
(online or sleeping) asks the device itself to change: it keeps the new name or picture, says so in its own console,
and what is shown here changes when it has answered. A device that is not paired, or is away, shows its name and
picture plainly: there is nothing to press, and nothing is kept to be sent later. A valid profile without a picture
clears the picture kept here; a missing or invalid one does not.

**Unpair** asks first; the device is told, and has to be paired again to be used.

### Network (on the Computer page, and on a phone under Device)

Three choices, each on its own. **Reach**: *Local* (this network only: no relay, no lookup, nothing published), *Public*
(a direct path when one is found, the public relays otherwise) or *My relay* (the same through a relay of your own,
`https://` and its host, and no other). With *Local*, **Listens on**: every address of this device, or one of them alone;
if the device loses that address the host stays off rather than listen elsewhere. **Discoverable on this network**:
whether a running host announces itself; off, it is reached as before by its connect code and by the devices already
paired. Another reach or address starts the host again, on the same port: open sessions end and paired devices come back
by themselves.

The phone keeps the port its host listens on from one start to the next (also across an update of the app), so its
connect code stays valid. It changes only when the phone's address in the network changes, or when the port was taken
by something else at a start: the error then says where the phone did not answer, and adding the new code (paste it in
**Add**) updates the phone already there.

### Terminal

Runs on the phone chosen at the top (the open phones). A line is run by the phone's shell (`ls /sdcard`); a line that
starts with `adb` is an adb command for that phone (`adb install app.apk`, `adb push notes.txt /sdcard/Download/`; `-s`
is chosen for you and refused if given). Each command is a card: its output (the last 400 lines are drawn; **Copy**
takes all), its exit code, **Stop** while it runs, **Again**. A command may print 512 KiB and run 2 minutes; the 60
newest are kept.

### Console

What Athena did, newest first: connecting, waiting, the tunnel, adb, failures. **Follow the phone's log** adds the
phone's `logcat` (the last 200 lines, then live) to it. The newest 2000 lines are kept, 300 are drawn.

### Computer

* **Identity**: this computer's picture and name (what a phone shows when it asks, and in its list of allowed
  computers), its key, **Copy identity**, and **Reset**, which after asking makes this computer a new device: every phone
  must allow it again. The old key is kept once as `identity.key.previous`.
* **From a terminal**: the command-line equivalents.
* **Appearance**: twelve palettes, six preset accents (Coral by default), and **Custom color**.
  Drag on the wheel for hue and saturation, or use the four sliders including lightness and opacity.
  **Apply** saves the choice; **Cancel** discards the preview. Opacity blends against the card surface.
* Motion, About, risks, credits and notices.

## The demo

`--demo` exists only in a build with the `demo` feature. It shows the same window on a fixture held in memory: four
phones (open, waiting, off, failed), a few commands with their output, console lines, and its own profile named
"Synthetic Demo (read-only)"; the title bar says **Demo · read-only**. It reads no file and opens no socket. Every action
that would change something is refused with the same sentence; only how the window looks can be changed, in memory.
Any argument other than `--demo` is refused, in a demo build or not.

## Looking at the window without a screen

`examples/snapshot.rs` draws every page into PNG files without opening a window, with this computer's real state (or the
demo's with `SNAPSHOT_DEMO=1` in a `demo` build). It is how the pictures above were made:

```sh
cargo run -p athena-desktop --features demo --example snapshot -- OUT_DIR [WIDTH HEIGHT] [connect PHONE…]
SNAPSHOT_DEMO=1 cargo run -p athena-desktop --features demo --example snapshot -- docs/images-new 520 880
```

`connect PHONE` opens those phones first; `SNAPSHOT_RUN="command"` runs a command on the target phone before drawing.
