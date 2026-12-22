# The desktop window

`athena-desktop` is Athena's window on a computer: the devices it reaches (phones and computers), a terminal that runs
on the chosen one, a console of what happened, and the name and picture other devices are shown. It does what the [`athena` command line](cli.md)
does, through the same library (`athena_app::desk`), and keeps its state in the same folder, so a device added in one is
there in the other.

```sh
cargo run -p athena-desktop                     # the window, on this computer's real state
cargo run -p athena-desktop -- --demot   # isolated preview; --demo is equivalent
```

## XEN runtime

The regular desktop program and Android app use XEN from crates.io. No sibling checkout is needed. A separate read-only Linux monitor can also be run against the existing service:

```sh
cargo run --locked --manifest-path experimental/athena-xen/Cargo.toml
```

The monitor never starts a second service. Tab and Shift+Tab traverse controls; Enter or Space activates the focused control. Click the brand to fold the menu. Use Retry to resubscribe after a disconnect.

## The background service

**Computer → Background** has two independent choices:

- **Run in the background** keeps the desktop service and its existing connections alive after the last window
  closes. The default preserves the previous behaviour: on for Linux and macOS, off for Windows. With it off,
  closing the last window ends the service that the window started, not a separately launched server.
- **Start at login** registers the desktop service for this user, without opening a window. Linux uses an XDG
  autostart entry, Windows the current user's Run entry, and macOS a user LaunchAgent. This takes effect on the
  next sign-in, does not grant remote access and does not change the separate CLI service. Once a window has
  attached, closing the last one follows the background setting above.

The host and the phones it reaches live in `athena-daemon`, started beside the window if not already running.
Closing the UI never revokes a pairing. On Windows the control socket lives in the user's application data folder.

- One service runs per state folder (`daemon.lock`); a second one leaves at once.
- The host is on whenever the service runs. **Turn off now** on the Computer page is the emergency switch: the host
  stops and stays off, also when the service starts again, until **Turn on**.
- A window of a newer build asks an older running service to end and starts its own, so that the two always speak the
  same calls. Should the service end while a window is open, the window starts it again.
- On Unix, SIGTERM or SIGINT ends it cleanly: the host says goodbye and every phone is closed.
- On Unix, the CLI can borrow a stream for a computer already open here. The service checks the local user and
  resolves the full device key, never the selected card. Each command or PTY has its own stream and lifetime.

## The window

The desktop shell draws one title bar. Drag empty space to move the window, double-click to maximize or restore, or resize from any edge or corner. The left menu opens **Devices**, **Terminal**, **Console** and **Computer**. The brand folds the menu without changing pages. At the smallest widths the expanded menu floats above the page; select a page, click outside it or press Escape to close. Android navigation stays at the bottom.

Use the device's **•••** menu for connection, name, picture and pairing actions. Changes to a profile live under **Identity**. Enter submits a field and Escape cancels. Keyboard navigation uses Tab, Shift+Tab, Enter and Space.

Terminal and Console follow the last line until you scroll up. Scroll to the end to resume. Choose the active device at the top of Terminal. **This computer** (on a phone, **This phone**) opens a shell here, and is what Terminal starts with. The list shows the other paired devices and what each is now; one that is not open is opened when you choose it. The terminal stays with the device you chose: when it goes away, nothing you type goes to another. Use Up and Down for history, Tab for a completion, or select a suggested command. A suggestion never submits a command.

Under **Appearance → Terminal font**, choose JetBrains Mono Nerd Font (the default), Fira Code Nerd Font, or the
system monospace font. **Add font…** opens the system picker on desktop and Android. A valid TTF or OTF file
up to 16 MiB can be saved locally and selected immediately. Selecting a built-in font keeps the custom choice available. Ligatures can be switched independently. The selected face is used for desktop command editing and terminal and console output. Android uses its native text field while editing. Glyph coverage depends on the selected face.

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

Paired devices reconnect automatically when they announce themselves locally or their authenticated presence
stream reports them reachable. A server on the internet needs no LAN announcement. **Disconnect** keeps the
device closed until you choose **Connect** again, even if its network changes.

| State | Meaning |
| --- | --- |
| Not paired | Found on this network, or added by its code. **Pair** starts the pairing, or attaches at once to a server added by its code that already granted this computer; **Forget** drops one added by its code. |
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

On desktop the terminal opens a live shell. **Direct** sends keys immediately. **Compose** (**Ctrl+Shift+E**)
edits a local draft at the shell cursor. **Enter** sends once, **Shift+Enter** inserts a line and **Esc** returns to
direct input without submitting. Multiline or tabbed messages require bracketed paste on the remote side.

On a phone, **Athena Shell** keeps one session open on the selected computer or Android device (ADB shell v2).
The target picker can switch to **Default shell**: the remote computer's configured login shell or Android's
default ADB shell, with direct input. The choice is saved locally. Switching ends the current session after confirmation.
Tap the output for plain input without chat controls. Both presentations share the same draft.
The floating controls stay at the bottom, even with the Android keyboard closed. Tap the command area
to expand the editor. Output starts at the top. Shell cursor movements and scrollback never reposition
the editor. The microphone uses the system speech recognizer and inserts text for review, never automatic execution.
**+** picks one image or file (up to 4 MiB). The file is local until submission; remove it with the adjacent ×.
On submission the command receives the bytes on stdin, not a local path. File-consuming commands run in a subshell.
Hiding the keyboard keeps the draft. The arrow sends one command record, not
keystrokes into a login prompt. The working directory, variables and background jobs survive between commands.
Output and errors continue to arrive even when the keyboard is closed. Swipe through the retained output;
running a command returns to live output. While a command runs, the keyboard supplies its stdin; **Ctrl** and **Shift**
apply to the next key. Exit or change devices to end the session. A different PTY has its own output.

The target picker also offers **Command history & ADB** on interactive connections. For command-only targets:

Runs on the phone chosen at the top (the open phones). A line is run by the phone's shell (`ls /sdcard`); a line that
starts with `adb` is an adb command for that phone (`adb install app.apk`, `adb push notes.txt /sdcard/Download/`; `-s`
is chosen for you and refused if given). Each command is a card: its output (the last 400 lines are drawn; **Copy**
takes all), its exit code, **Stop** while it runs, and **Use command** to edit it again. A command may print 512 KiB and run 2 minutes; the 60
newest are kept.

### Console

The console shows connection, tunnel, adb and logcat events with the newest at the bottom. The latest 300 are drawn; **Copy** includes all retained lines.

### Computer

* **Identity**: this computer's picture and name (what a phone shows when it asks, and in its list of allowed
  computers), its key, **Copy identity**, and **Reset**, which after asking makes this computer a new device: every phone
  must allow it again. The old key is kept once as `identity.key.previous`.
* **Scale**: drag **Interface** for live zoom. The upper limit adapts to the window. Turn on **Separate text size** to
  keep text independent of zoom. **Terminal text** sets the shell and command grid separately. Release to save; click a
  percentage to reset that size to 100%.
* **Appearance**: thirteen palettes, six preset accents, a custom RGB colour, terminal fonts, ligatures and switch placement.
* **Renderer** switches the current window without restarting the service. **Automatic** tries hardware Vulkan, then
  OpenGL, then Software. A manual choice starts there instead. The row shows the backend actually in use, marks CPU
  emulation and explains failed attempts. A fallback does not overwrite your preference.
* **Local diagnostics** shows session events, frame timings, CPU time on Linux and IPC counts. Opening the page or
  selecting Refresh takes a sample. Copy summary copies only the displayed report. No commands, output, device names,
  addresses, credentials or paths enter the report. The window and service each keep 64 event groups and only the
  latest session and panic text reports locally. No process memory is dumped. Debug builds emit reviewed stages to
  stderr; use `ATHENA_LOG=warn` to restrict them to warnings. Release builds omit debug events.
* Motion, background and network preferences.

**About** has its own entry above the profile, with risks, credits and third-party notices. The host switch stays
available above it even when the sidebar is collapsed.

## The demo

`--demot` and `--demo` open the same window on an in-memory fixture in normal builds: four
phones (open, waiting, off, failed), a few commands with their output, console lines, and its own profile named
"Synthetic Demo (read-only)". The overview identifies the demo. It does not open a device connection. Every action
that would change something is refused with the same sentence; only how the window looks can be changed, in memory.
Use exactly one preview flag, without additional arguments.

