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

On Linux a third one, **Notifications**, has the desktop say what waits for you while no window of Athena is in front:
that a device asks to pair, or once that there is a newer Athena. Press it and the window comes to the front with that,
or is opened. It is taken back when the device gives up, and a device that asks over and over is told of every ten
seconds at most. The service says it (`announce.rs`), so it also works after the window was closed; it only talks to
the session's bus while something is said there. A phone says the same in its notifications while its host is on.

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

Under **Appearance**, **Terminal font**, choose JetBrains Mono Nerd Font (the default), Fira Code Nerd Font, or the
system monospace font. **Add font…** opens the system picker on desktop and Android. A valid TTF or OTF file
up to 16 MiB can be saved locally and selected immediately. Selecting a built-in font keeps the custom choice available. Ligatures can be switched independently. The selected face is used for desktop command editing and terminal and console output. Android uses its native text field while editing. Glyph coverage depends on the selected face.

**Appearance** has thirteen pages and **Your own**, which begins as the page you see. Type its background and its text;
cards, lines and quiet text follow from the two, and a text that could not be read on its background is shown in black
or white. The accent is chosen for every page alike. **Copy this theme** puts what you see on the clipboard as a short
text, and **Paste a theme…** takes one, from another device or from another application of the family:

```json
{ "name": "Night", "bg": "#0b0b0b", "fg": "#f4f1ea", "accent": "#e9b872", "over": { "line": "#2a2a2a" } }
```

`over` is only for colours that are not to follow: `dim`, `faint`, `line`, `edge`, `hover`, `on`, `ok`, `warn`, `bad`.
Athena has no `faint`, `edge` and `ok` of its own and leaves them out (`vendor/axxa-themes`).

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
network, or one whose person chose not to be discoverable) is added by its connect code, in the last card. A phone gives
its code on its first page (**Copy code**), a computer on its Computer page under **Availability**, while its host is on.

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
The cursor is hollow while the keys go to another window.

Drag over the output to mark it. Two presses mark a word, which a path or an address is too, and three a line with all the
rows it goes over. **Shift** and a press goes on from where that was begun, and a pointer held above or below the screen
goes on into what is out of view. **Ctrl+Shift+Up** and **Down** mark whole rows from the cursor. **Ctrl+Shift+C** copies
what is marked, or the whole screen if nothing is, and **Ctrl+Shift+V** pastes. On Linux the middle button pastes what was
marked last, wherever that was; a Wayland desktop has this if it also runs X11 programs. What is marked stays so while
output goes by, until something else stands there or you type. While you compose, the mouse is the draft's.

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

### The terminal in other applications

On Linux another application of yours that is built with the XEN engine can show a terminal of this computer in its own
window: as a page, a panel, over a page, attached beside its window, or in a window of its own. Where is that
application's choice, and the shell goes on when it is moved.

1. Turn on **Computer → Other applications → Lend the terminal**. It is off until you do. From then on it works while
   the background service runs, also without an Athena window.
2. Press **Applications…**, then **Pair an application**, and choose Athena in the other one. Both show the same six
   digits: say yes in both. This is done once.
3. Whenever it asks for a terminal, you see which application asks and for which folder: **No**, **This once**, or
   **While both run**. What is typed there runs as you, with all you may do here and on the devices paired with this
   computer.

If Athena does not run by then, the other application can start it for this. That does nothing unless the switch is on,
and no window of Athena opens but the question.

The terminal goes along with the other application: where that goes to another folder, the shell is told to go there too,
and where you go by yourself (`cd`), the other application can show it. It is told in a line, as you would write it, so
only while it waits for one and nothing of yours is in it. While a program runs or you write, it stays where it is, also
afterwards. This works for `bash`, `zsh`, `fish` and `nu`; any other shell stays where it is. Files you let go over the
terminal are named in the line, and nothing is run.

Once another device is paired with this computer, a line above the terminal says whose shell it is. Press it to have
that of another device there instead, a computer or a phone. Each terminal is chosen for by itself, so two beside each
other can be on two devices. The shell that was there ends. The folders of the other application are those of this
computer: the terminal goes along with them again once it is back here.

Leaving the shell (`exit`) gives the place back. That of another device says that it ended, as it does when the way there
was lost, and can be begun again. **Applications…** lists what is open and what is paired: **End** closes
one terminal, **Forget** ends all that application has. Turning the switch off, or ending the service, ends every one.
The other application sees what its terminal shows and what you type into it, passwords included, the names of your
devices while you choose one there, and the folder the shell is in, and nothing else of Athena. The terminal has Athena's font and size, and Athena's colours unless the other
application says its own.

For the author of such an application, with the package `xen-lend` of the engine version Athena uses (`Cargo.toml`):

| What | How |
|---|---|
| Find it | `Friend::offers` names it once the two are paired: the view `terminal` of `dev.axxa.athena`, titled *Terminal*. |
| Ask | About a folder, or about nothing for the home folder. Every question is a shell of its own; `Scene::mirror` shows one in several places. |
| Place it | It is what is in a window of yours: inside a page, attached to a window or on its own, and moved while the shell runs. The shell begins once its place has kept its size for 50 ms. |
| Follow | `View::turn` with another folder; `View::about` is where the shell is. It may not have followed, so go by that. It is about nothing while the shell is that of another device, and comes back to the last folder it was told. |
| Devices | Not to be asked for: whose shell it is, the person chooses in the view. The title names the device. |
| Colours | `View::set_around`: the ground, the text and the accent. |
| Start it | `Borrower::starts` starts Athena when it does not run and the person has the switch on. |
| End | `Reason::Gone` once the shell was left. |

### Console

The console shows connection, tunnel, adb and logcat events with the newest at the bottom. The latest 300 are drawn; **Copy** includes all retained lines.

### Extensions

The extensions that are installed. A press on one shows what it is, its pages with the devices each can be opened for now, and
what it may do on each device. **Add an extension** takes a file and shows what it is, its licence and its notice, a page
each, before anything is installed. The pages for a device are in its menu too (•••). [extensions.md](extensions.md) has the
rest.

### Permissions

What every extension may do on every device, by extension or by device. A press on a line opens it: each right with the
commands it is for, and *Off*, *Ask* or *Allow*. **Take everything back** does so for that extension or that device. **What
they did** is the record: each command, whose, where, when, and what came of it.

### Appearance

How everything looks: the theme and one of your own, the accent, sizes, the font of the terminal, motion, and what draws the
window. On a phone it opens from Device.

### Languages

What everything is written in: as this device, English, or any of the languages published for this version. Opening the page
asks which there are. A press writes everything in one; **Download** only puts its file on this device, and **Remove** lets go of
it. A file of your own can be added. On a phone it opens from Device.

### Computer

* **Identity**: this computer's picture and name (what a phone shows when it asks, and in its list of allowed
  computers), its key, **Copy identity**, and **Reset**, which after asking makes this computer a new device: every phone
  must allow it again. The old key is kept once as `identity.key.previous`.
* **Availability**: the host, **Copy connect code**, which is what another device adds this computer by, and the addresses
  it listens on.
* **Scale**: drag **Interface** for live zoom. The upper limit adapts to the window. Turn on **Separate text size** to
  keep text independent of zoom. **Terminal text** sets the shell and command grid separately. Release to save; click a
  percentage to reset that size to 100%.
* **Language**: what everything is written in. See [languages](languages.md).
* **Appearance**: thirteen palettes, six preset accents, a custom RGB colour, terminal fonts, ligatures and switch placement.
* **Renderer** switches the current window without restarting the service. **Automatic** tries hardware Vulkan, then
  OpenGL, then Software. A manual choice starts there instead. The row shows the backend actually in use, marks CPU
  emulation and explains failed attempts. A fallback does not overwrite your preference.
* **Diagnostics** has a page of its own, below.
* Motion, background and network preferences. *System* under **Motion** moves as little as the system asks for: a phone and
  a Linux desktop say it, Windows and macOS are not asked yet.

**About** has its own entry above the profile, with risks, credits and third-party notices. The host switch stays
available above it even when the sidebar is collapsed.

### Search

The line at the top of the page looks for something among the settings, by any word they say, in your language or in
English, without accents or capitals. What is found stands there as it does on its page and is changed where it is found: a
closed choice is looked into too. Pages beside this one that say it are named under it. **Ctrl+F** opens it from anywhere,
Escape or × ends it. On a phone it is at the top of **Device**, and also finds what is on a hidden card.

### Shortcuts

**Computer → Keyboard → Shortcuts**, or **F1**, shows what keys do. Press a line and then the key it is to have; one that
something else has is refused, with the name of that. Backspace leaves a line without a key, ↺ gives it its own again.

While a terminal has the keyboard, whatever a shell can hear goes there: Ctrl with a letter, Alt with a letter, the
function keys. What every terminal window keeps to itself stays the window's: Ctrl+Shift with a letter, Alt with a digit,
Ctrl with `+`, `-` and `0` for the size of its text, F11.

### Updates

An Athena that comes from a release looks once a day whether there is a newer one, and says so. Nothing about you or your
devices goes along: GitHub is asked for the list of releases, as a browser would. **Look once a day** turns that off, and
**Early releases too** says whether those of the channels `dev` and `pre` count; one that is of such a channel itself takes
them until you say otherwise. `athena update` does the same in a terminal.

* **Install it** fetches the archive for this system, compares it with the signed list of the release and puts its programs
  in place of those Athena runs from. What does not match, or does not come from whoever makes Athena, changes nothing. If one
  program cannot take its place, all are put back. What runs goes on until you press **Start it now**, or start it yourself.
* **Install without asking** does that as soon as there is one. It never starts Athena again by itself.
* Where Athena does not replace itself, in a folder of the system or while the files of a release are not signed, it says
  why and leads to the page of the release.
* One that you built yourself is no release: it says so, and asks nobody.

On a phone Android installs the package, asks you, and refuses one that another key signed. From Google Play it comes from
there.

### Diagnostics

What is kept when Athena fails, and what this session did. Nothing here is sent anywhere.

* **Crash reports**: one for each time a program of Athena's had an error of its own, or the window took ten seconds over one
  thing. It says the version, the thread, the place in the code, and which of a fixed list of things was done before: never a
  command, an output, a name, an address or a path. **Copy** gives its text, **Open folder** shows the files, **Delete
  reports** lets go of them. The newest twenty are kept, in the folder `diagnostics` of the state folder, for its person
  alone.
* **Keep a minidump** (Linux, off until you turn it on) has each program watched from outside by `athena-diag`. When a signal
  ends the program it writes a minidump beside the report: where every thread was. When the window does not answer it writes
  one too, and the window goes on. What the program worked with is left out before anything is on the disk: its stacks and
  registers hold only addresses and small numbers, and the values of its arguments and environment and the names of the files
  that are not the system's read `[redacted]`. `minidump-stackwalk` reads it. While nothing fails, `athena-diag` sleeps. Each program has a line that says whether
  it is watched, or why not: a system may forbid that one program looks at another.
* **This session** shows event types, frame timings, CPU time on Linux and counts of what was asked of the service. Opening
  the page or **Refresh** takes a sample. **Copy summary** copies only what is shown. Debug builds also write the reviewed
  stages to standard error; `ATHENA_LOG=warn` leaves only the warnings of them.

The system's own collector, as `systemd-coredump`, gets nothing of Athena's programs, whatever is switched on here: it would write
their whole memory to the disk, with this computer's key, and their environment to the journal. What you run in a terminal is treated as you left it (`ulimit -c`).

A phone has the same reports under **Activity → Diagnostics**, without minidumps, and there **How Android ended Athena** says
what Android remembers of it: that it needed the memory, that the maker's care for the battery stopped the app, that somebody
did. The `athena` command lists the same reports of a computer: `athena reports`.

## The demo

`--demot` and `--demo` open the same window on an in-memory fixture in normal builds: four
phones (open, waiting, off, failed), a few commands with their output, console lines, and its own profile named
"Synthetic Demo (read-only)". The overview identifies the demo. It does not open a device connection. Every action
that would change something is refused with the same sentence; only how the window looks can be changed, in memory.
Use exactly one preview flag, without additional arguments.

