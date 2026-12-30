# Athena roadmap

What is planned and not built yet, by area. Nothing here is promised in this order. What was built stands in the
[change log](../CHANGELOG.md).

## On a computer
- A colour of its own for each device, chosen on its card.
- A QR code of the connect code on the phone, and a scan of it.
- Files sent to a device and fetched from it.
- Named services: another program's own stream to a paired device, allowed for one service at a time
  ([decision 0003](decisions/0003-named-services.md)).
- An icon in the system's tray, for a host that stays on without a window.
- Notifications on Windows and macOS. Today only Linux and Android have them.
- The system's wish for less motion on Windows and macOS. Today only Linux and Android are asked.
- Packages: Flatpak, AppImage, deb, rpm; an installer on Windows, where there is an archive; macOS.

## Discovery
- Bluetooth LE nearby, ported from Peersus (Linux BlueZ and Android NearbyRadio), with a rotating tag.

## Access on the phone
- A request reaching the person when Athena's window is closed, on phones whose maker blocks background starts (seen on
  one).
- What an allowed app can do (run a shell command, list and install packages, permission grants), per-app allow / deny /
  ask and one-time grants.
- An allow-list of computers, known keys allowed automatically for a time.
- The probe app as a CI smoke test.
- The terminal and the extensions of the phone Athena runs on through its privileged service, where that runs without
  Wireless debugging (started with root, or from a computer). Today they need Wireless debugging.

## Settings on the phone
- Wireless debugging port, TCP 5555 mode, start without Wi-Fi.
- A Quick Settings tile that copies the address, a home widget.
- An access token for a relay of one's own, and a relay of one's own without the public lookup (the reach, the relay's
  address, the address listened on and being discoverable are chosen under Network now).
- A real reboot test of the host and the service (needs the person's agreement to restart the phone), and in-app guidance
  to the maker's auto-launch setting.

## The privileged service (Shizuku and Stellar compatibility)
- User services (`bindUserService`, `startUserService`), terminal processes (`newPtyProcess`), daemon mode, follow-startup
  apps, permissions beyond the basic one.
- Discovery by the standard declarations, verified on a phone without another Shizuku or Stellar service.
- Starting it after a reboot by itself; root start (not tested on a rooted phone); a step list while it starts, like
  Stellar's.
- Pairing when the person opened the pairing dialog directly (watch for wireless debugging being turned on).
- A Service page, an Apps page with Ask / Allow / Deny, saved commands.
- Tests: both APIs attached with long children and revoked, expiry with the screen off, a stress test; Java unit tests for
  the core with a fake manager.

## Themes
- More palettes (Solarized, Tokyo Night, Catppuccin, Everforest, Ayu, One Dark, Monokai, GitHub, high contrast, sepia),
  a grouped or wider picker, a wallpaper accent on Android 12+, day and night on a schedule.
- A colour chosen by hand instead of typed: the engine's kit is asked for it.
- System bars and splash screen in the page's colours; a render test of every palette at 100 % and 200 % text.

## Before a public release
- The identity in Android Keystore with an encrypted export, a written threat model, an audit log page, a sessions page
  that ends them all.
- Network: IPv6, hotspot and USB tether, VPNs, Wi-Fi off and airplane mode.
- Reliability on several makers and Android 10 to 15; performance and APK size.
- CI on macOS; F-Droid and Obtainium metadata; accessibility (TalkBack, touch targets, large text, landscape).
- Tests: contract tests per kind of principal, settings round trip, fakes for every backend method, every page state.
