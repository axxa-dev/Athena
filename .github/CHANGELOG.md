# Change log

## Unreleased

This is the initial source preview. No stable release or compatibility guarantee is implied.

- Any program can have its own connection between two of your paired devices, over Athena: you name it with `athena offer`, allow it for one device, and the program on the other reaches it with `athena connect DEVICE NAME --stdio`. Pairing alone lets nobody to it. The window shows it under the paired device, with a button to take it back. How a developer does it is in [docs/building-on-athena.md](docs/building-on-athena.md).
- An app on your phone can reach such a program too. It asks, you choose the device for it in a window of Athena's, and it learns of no other. You take that back under **Access → Apps**.
- An app on your phone can also be reached from a computer: it offers something under a name, and you let one paired device to it. It is listed and taken back in the same place.
- You can give an app all your paired devices at once, also those you pair later, in both directions: it then never asks again for each.
- `athena list --json` tells another program who is let in. What a device offers is asked again when it comes back, not only when it is connected.
- On a phone, the numbers of a pairing you began there, and the pairing itself, show at once. The screen used to wait for the next touch.
- Athena also comes as an AppImage, as a Flatpak and as a macOS application. In the Flatpak, the terminal and `adb` are your computer's own, outside the sandbox.
- A phone whose system hides the wireless-debugging port from applications is reached too: before, its host was on and closed every connection.
- Athena speaks your language, once somebody translated it: the window, the notifications and the panel that asks for a permission. It follows the device, or what you choose under Language, and a file of your own can be added. Romanian is the first. See [languages](docs/languages.md).
- Appearance and Languages have pages of their own. A language can be downloaded without using it, and removed again.
- Extensions: pages others make for your devices, each a file you add. One runs apart from Athena, in a process that reaches nothing. You read its licence and its notice before it is installed, and it may do nothing until you allow it: commands you see word by word, for one device at a time, off, asked each time or allowed. The page Permissions has all of it together, takes everything back with one press, and says what each of them did. Three come with the source: the apps of a phone, an overview of a phone or computer, and screenshots. `athena extension` does the same in a terminal. See [extensions](docs/extensions.md).
- You hear that a device asks to pair while Athena is not in front of you, in the notifications of a Linux desktop or of the phone. Press it to compare the numbers. On a desktop you also hear, once, that there is a newer Athena. **Computer → Background → Notifications** turns that off.
- On Linux a desktop that asks for less motion gets it, unless you chose otherwise under **Motion**, and at once when that changes.
- What Athena tells you in its window can be read whole, and stays while you point at it or while the window is minimised.
- A computer gives its connect code as a phone does, under **Computer → Availability**: before, only a device that found it on the network could add it. What is no connect code says so, and an address alone says what it lacks.
- The page of devices of a computer also shows which devices can reach it.
- Whoever has no device yet is told in three steps how one is added.
- A theme of your own: a background and a text, from which the rest follows. Any theme can be copied as a short text and pasted into another Athena, or into another of our applications that reads it.
- While something is looked for among the settings, the page can be scrolled.
- Settings are searched: by any word they say, without accents, in your language or in English. What is found is changed where it is found. Ctrl+F opens it.
- Shortcuts for the pages, the size, the host and the window, listed under Keyboard or with F1, and each can be given another key. A terminal keeps what a shell can hear.
- In a terminal the function keys, Insert, Shift+Tab and the arrows with Ctrl, Alt or Shift reach the program. Ctrl with `-`, `=` or a digit no longer presses Enter or brings back a command: it changes the size, or says what every terminal says.
- Athena looks once a day whether there is a newer one and, when you want that, puts it in place itself: on a computer the programs it runs from, on a phone through Android's installer. Only what whoever makes Athena signed is taken. `athena update` does it in a terminal. See [updates](docs/desktop.md#updates).
- When Athena fails it keeps a report, on the device alone, and Diagnostics lists, copies and deletes them; `athena reports` does the same in a terminal. On Linux you can have its programs watched for crashes, which adds a minidump without what you typed or saw. The system keeps no copy of their memory any more, which held the key of the computer. A phone also says how Android ended Athena.
- Android ADB hosting, explicit device pairing and per-app access to privileged services.
- In Android's own settings Athena's icon has its full size and no grey plate behind it. On the home screen it is as it was.
- Encrypted connections with local discovery, DNS connect codes, direct paths and relay support.
- A desktop window, Unix background service and CLI for phones and computers.
- Interactive Unix terminals and single commands on a computer, including time-limited grants for headless hosts.
- Device-owned profiles, separate command histories and output anchored above the command line.
- A phone whose screen is off rests: no local discovery and no periodic search for its public address. It is still reached through its relay, and comes back by itself when it wakes.
- Relays are reached through the proxy of `HTTPS_PROXY` or `HTTP_PROXY` where one is set, as in a cloud container.
- A server that already granted this device attaches from the window by its connect code, with no numbers to tap.
- The website is described in `site/site.js` and made by a kit it shares with other sites. Its first picture appears whole, and a second visit asks for almost nothing. `./dev.sh deploy site` publishes it.
- On Linux, other applications built with the XEN engine can show a terminal of this computer in their own window, as a page, a panel or a window beside theirs, once you paired them and each time you agree. It goes along with them from folder to folder while the shell waits for a line, and they can start Athena for it. Each such terminal can have the shell of another paired device instead, chosen in the line above it.
- On a computer, the output of a terminal is marked with the mouse: a drag, two presses for a word, three for a line. Ctrl+Shift+C copies what is marked, and on Linux the middle button pastes it. The cursor is hollow while the keys go elsewhere.
- Rust 1.101 is needed to build it, and version `0.1.0-dev.8` of the XEN engine.
- Whatever `athena` changes, a desktop service or host that runs has read when the command ends: a device whose access is taken back is out by then. The name, picture, identity and settings changed this way count at once too, and are not lost when the window changes another one.
- Athena at rest does less: it no longer reads its files every two and five seconds, nor looks every second whether a window is open. Without the internet it asks for its relays less and less often, instead of about twenty times a second for as long as it takes.
- The addresses shown for this computer are those of the network it is on now, not of the one it was on when its host started.
- On a desktop Athena is called `dev.axxa.Athena`, in place of `ro.athena.Desktop`: its menu entry, its windows and its icon. One that was pinned has to be pinned again, once. An entry that starts it at login is renamed by itself. On Android it stays `ro.athena`.
- The state folder is its person's alone, also one that an older Athena made. What a program that was killed while it saved had left there is taken away.
- A terminal on the device Athena runs on, beside those of the paired ones: on a phone with the rights of `adb shell`.
- A device that is starting again as it is reached is asked once more, and a lost connection is called that.
- `athena serve` says goodbye also when the system stops it as a service: the devices connected to it see at once that it left, not after half a minute. A pairing given up with Ctrl-C is taken back on the other device at once.
- An application written for Shizuku hears that its permission is over. Its library kept the first yes, and `Shizuku.checkSelfPermission` repeated it until the application was started again.
- Titles keep the marks of their capitals: "În" was cut to "In". On a phone, what an extension may do, a fact and the name of what you write are read whole instead of being cut at the edge.
- A second request that came while Athena was away is told of as the first was.
- The window is there at once also while the disk is busy: it no longer waits for the graphics driver, which reads what it keeps from there.
- In a terminal, a line longer than the screen stays one line when only the height changes, as when the keyboard of a phone comes and goes: it is copied without a break, and joined again once there is room for it.
- Terminal starts on the device Athena runs on; its list shows the other paired devices and what each is now, and it never
  moves to another device by itself.
- `athena shell` and `athena connect` to a computer go out from the host or the desktop service while one runs. They took
  the relay from it: the device could not be reached from elsewhere, and its open sessions were cut, until they ended.
- Menus open over the page instead of pushing it down.
- Shared shell streams between the CLI and an open desktop connection, without changing the window's target.
- `athena shell NAME COMMAND` passes a piped or redirected input to the command, as `ssh` does; `-n` turns it off. It
  used to drop it without a word. The computer's host needs this version too.

For an older host that accepts commands but cannot allocate a terminal, update the host executable and restart its
service. No new pairing is necessary. See [the release process](../docs/release.md) for the workflow and signing.
