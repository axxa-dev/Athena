# Athena roadmap

What is planned and not built yet, by area. It is the project's whole plan towards a public release, kept here so that the
working list holds only what is being done now. Nothing here is promised in this order.

## Next on the desktop
- A colour of its own for each phone, chosen on the phone's card.
- The terminal's output shown while a command runs (today it appears when the command ends).
- A dropped phone reconnected by itself, waiting longer between tries; an `adb devices` view.
- QR code of the connect code on the phone and a scan on the computer; finding phones on the network by themselves (mDNS).
- File transfer shortcuts per phone.
- Tray icon, start with the system, notifications for requests, a single running window.
- Packages: Flatpak, AppImage, deb, rpm; Windows and macOS builds in CI; an update channel.

## Discovery
- Wi-Fi/LAN discovery (mDNS) on both sides, so a phone is found without pasting its code.
- Bluetooth LE nearby, ported from Peersus (Linux BlueZ and Android NearbyRadio), with a rotating tag.

## Access on the phone
- A request reaching the person when Athena's window is closed: the broker's cold start on phones whose maker blocks
  background starts (seen on the NX), a foreground service that hosts the owner, notifications with Allow once / Deny /
  Open.
- What an allowed app can do (run a shell command, list and install packages, permission grants), per-app allow / deny /
  ask and one-time grants.
- The probe app as a CI smoke test.

## Settings on the phone
- One settings page with everything: start at boot, wireless debugging pairing and port, root, notifications, keeping
  the host running, language, appearance, reach (LAN or Internet), logs, About; searchable, in sections, as Peersus's.
- Wireless debugging port, TCP 5555 mode, start without Wi-Fi, device name.
- The host's notification mode, a Quick Settings tile that copies the address, a home widget.
- Watchdog and recovery, the failure log (`last-panic.txt`) with a viewer, export and clear.
- An access token for a relay of one's own, and a relay of one's own without the public lookup (the reach, the relay's
  address, the address listened on and being discoverable are chosen under Network now).
- An allow-list of computers, known keys allowed automatically for a time.
- The host's addresses read again when the network changes (today they are taken when the host starts).
- A real reboot test of the host and the service on the NX (needs the person's agreement to restart the phone), and in-app
  guidance to the maker's auto-launch setting.

## The privileged service (Shizuku and Stellar compatibility)
- User services (`bindUserService`, `startUserService`), terminal processes (`newPtyProcess`), daemon mode, follow-startup
  apps, permissions beyond the basic one.
- Discovery by the standard declarations, verified on a phone without another Shizuku or Stellar service.
- Starting it after a reboot by itself; root start (not tested: the NX is not rooted); a step list while it starts, like
  Stellar's.
- Pairing when the person opened the pairing dialog directly (watch for wireless debugging being turned on).
- A Service page, an Apps page with Ask / Allow / Deny, a Terminal page through the service, saved commands.
- Tests: both APIs attached with long children and revoked, expiry with the screen off, a stress test; Java unit tests for
  the core with a fake manager.

## Notifications
- One notification store as Peersus's: the same cards in the window and in the system's notifications while the window is
  not in front, channels for requests, notices and the service.

## Themes
- More palettes (Solarized, Tokyo Night, Catppuccin, Everforest, Ayu, One Dark, Monokai, GitHub, high contrast, sepia),
  a grouped or wider picker, a custom palette, a wallpaper accent on Android 12+, day and night on a schedule.
- System bars, splash screen and launcher icon in the page's colours; keyboard focus on tiles; a live preview with undo;
  a render test of every palette at 100 % and 200 % text.

## Plugins and extensions — planned, low priority
- Explore optional plugins and extensions along the lines of Peersus. Keep pairing and the ADB and shell transports
  usable without extensions. This is not a prerequisite for the first public release.

## Before a public release
- Localisation (English, Romanian, then more), a first-run guide, the identity in Android Keystore with an encrypted
  export, a written threat model, an audit log page, a sessions page with a kill switch.
- Network: IPv6, hotspot and USB tether, VPNs, Wi-Fi off and airplane mode.
- Reliability on several makers and Android 10 to 15; performance and APK size.
- CI on Linux, macOS, Windows and Android; `cargo deny`/`audit`; a signed release APK; F-Droid and Obtainium metadata;
  changelog, contributing guide, security policy; accessibility (TalkBack, touch targets, large text, landscape).
- Tests: contract tests per kind of principal, settings round trip, fakes for every backend method, every page state.
- Git: the repository has no commit yet; the work is to be split into commits per area once that is agreed.
