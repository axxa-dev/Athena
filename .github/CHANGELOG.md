# Change log

## Unreleased

This is the initial source preview. No stable release or compatibility guarantee is implied.

- Android ADB hosting, explicit device pairing and per-app access to privileged services.
- Encrypted connections with local discovery, DNS connect codes, direct paths and relay support.
- A desktop window, Unix background service and CLI for phones and computers.
- Interactive Unix terminals and single commands on a computer, including time-limited grants for headless hosts.
- Device-owned profiles, separate command histories and output anchored above the command line.
- A phone whose screen is off rests: no local discovery and no periodic search for its public address. It is still reached through its relay, and comes back by itself when it wakes.
- Relays are reached through the proxy of `HTTPS_PROXY` or `HTTP_PROXY` where one is set, as in a cloud container.
- A server that already granted this device attaches from the window by its connect code, with no numbers to tap.
- The website is described in `site/site.js` and made by a kit it shares with other sites. Its first picture appears whole, and a second visit asks for almost nothing. `./dev.sh deploy site` publishes it.
- `athena grant` and `athena revoke` take effect while the desktop service or a host runs, without starting it again.
- A terminal on the device Athena runs on, beside those of the paired ones: on a phone with the rights of `adb shell`.
- A device that is starting again as it is reached is asked once more, and a lost connection is called that.
- Terminal starts on the device Athena runs on; its list shows the other paired devices and what each is now, and it never
  moves to another device by itself.
- `athena shell` and `athena connect` to a computer go out from the host or the desktop service while one runs. They took
  the relay from it: the device could not be reached from elsewhere, and its open sessions were cut, until they ended.
- Menus open over the page instead of pushing it down.
- Shared shell streams between the CLI and an open desktop connection, without changing the window's target.
- `athena shell NAME COMMAND` passes a piped or redirected input to the command, as `ssh` does; `-n` turns it off. It
  used to drop it without a word. The computer's host needs this version too.

For an older host that accepts commands but cannot allocate a terminal, update the host executable and restart its
service. No new pairing is necessary. See [the release process](../docs/release.md) for the draft workflow and signing.
