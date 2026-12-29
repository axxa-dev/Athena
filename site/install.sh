#!/bin/sh
# Installs Athena for the person running it, on Linux (x86-64):
#
#   curl -fsSL https://athena.axxa.dev/install.sh | sh
#   wget -qO- https://athena.axxa.dev/install.sh | sh
#
# `sh -s -- --prefix DIR` puts it somewhere else than ~/.local.
#
# What it does, and nothing else: it finds the newest development release on GitHub, downloads the list of its files and
# checks that the list is signed with the key below, downloads the archive and checks it against the list, and puts the
# programs in ~/.local/bin, with an entry in the menu and an icon. No administrator rights; your devices, permissions and
# settings are not touched. Run again, it brings the newest release.
set -eu

PROJECT="https://github.com/axxa-dev/Athena"
# The key that signs development releases, as openssl reads it. It is the one in crates/athena-app/src/updates.rs, and it
# is public.
PUBLIC_KEY="MCowBQYDK2VwAyEAE7xE1m8kcOMTAEyYtjJiNP/p5vHTCZxl4S68inBNJ04="
# What is signed before the list, so that a signature of anything else is not one of a release.
CONTEXT="athena-sums-v1"

say() { printf 'athena: %s\n' "$*" >&2; }
fail() { say "$*"; exit 1; }

PREFIX="$HOME/.local"
while [ $# -gt 0 ]; do
    case "$1" in
        --prefix) [ $# -ge 2 ] || fail "--prefix needs a folder"; PREFIX="$2"; shift 2 ;;
        *) fail "unknown option: $1" ;;
    esac
done
case "$PREFIX" in /*) ;; *) fail "--prefix needs a whole path, from /" ;; esac

[ "$(uname -s)" = Linux ] || fail "this installer is for Linux; for other systems see https://athena.axxa.dev/start/"
case "$(uname -m)" in
    x86_64 | amd64) ARCHITECTURE=x86_64 ;;
    *) fail "there is no release for $(uname -m) yet; build it from source: $PROJECT" ;;
esac
[ "$(id -u)" != 0 ] || fail "run this as yourself, not as root: Athena is installed for one person"

if command -v curl >/dev/null 2>&1; then
    fetch() { curl -fsSL --proto '=https' --tlsv1.2 --retry 2 -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
    fetch() { wget -q --https-only -O "$2" "$1"; }
else
    fail "curl or wget is needed to download"
fi
for tool in openssl sha256sum tar mktemp sed; do
    command -v "$tool" >/dev/null 2>&1 || fail "$tool is needed and was not found"
done

# On the disk and not in /tmp, which is memory on many systems.
mkdir -p "$PREFIX/bin"
WORK="$(mktemp -d "$PREFIX/.athena-install.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
trap 'exit 1' INT TERM
cd "$WORK"

say "looking for the newest release"
fetch "$PROJECT/releases.atom" releases || fail "GitHub could not be asked for the releases"
RELEASE="$(sed -n 's|.*/releases/tag/v\([0-9][0-9.]*-dev\.[0-9][0-9]*\)".*|\1|p' releases | sed -n 1p)"
[ -n "$RELEASE" ] || fail "no development release was found"
FROM="$PROJECT/releases/download/v$RELEASE"
NAME="athena-$RELEASE-linux-$ARCHITECTURE"

fetch "$FROM/SHA256SUMS" SHA256SUMS || fail "the list of the files of $RELEASE could not be downloaded"
fetch "$FROM/SHA256SUMS.sig" SHA256SUMS.sig || fail "$RELEASE has no signature; nothing was installed"
printf '%s\n' '-----BEGIN PUBLIC KEY-----' "$PUBLIC_KEY" '-----END PUBLIC KEY-----' > publisher.pem
{ printf '%s\n' "$CONTEXT"; cat SHA256SUMS; } > signed
openssl pkeyutl -verify -pubin -inkey publisher.pem -rawin -in signed -sigfile SHA256SUMS.sig >/dev/null 2>&1 \
    || fail "the list is not signed by the publisher of Athena (or this openssl is older than 3.0); nothing was installed"

# The list can be believed from here on. The line of the archive, and no other.
LINE=""
while IFS= read -r line; do
    case "$line" in
        *"  $NAME.tar.gz") LINE="$line" ;;
    esac
done < SHA256SUMS
[ "${LINE#*  }" = "$NAME.tar.gz" ] || fail "$RELEASE has no archive for Linux $ARCHITECTURE"

say "downloading Athena $RELEASE"
fetch "$FROM/$NAME.tar.gz" "$NAME.tar.gz" || fail "the archive could not be downloaded"
printf '%s\n' "$LINE" | sha256sum -c --status - || fail "the archive is not the one in the signed list; nothing was installed"
tar -xzf "$NAME.tar.gz" --no-same-owner
for program in athena athena-daemon athena-desktop athena-diag athena-wasm-host; do
    [ -f "$NAME/$program" ] || fail "the archive has no $program; nothing was installed"
done

# Each takes the place of the one before in one step, also while that one runs.
for program in athena athena-daemon athena-desktop athena-diag athena-wasm-host; do
    chmod 755 "$NAME/$program"
    mv -f "$NAME/$program" "$PREFIX/bin/$program"
done
mkdir -p "$PREFIX/share/applications" "$PREFIX/share/icons/hicolor/scalable/apps"
sed "s|^Exec=.*|Exec=\"$PREFIX/bin/athena-desktop\"|" > "$PREFIX/share/applications/dev.axxa.Athena.desktop" <<'ENTRY'
[Desktop Entry]
Type=Application
Name=Athena
Exec=athena-desktop
Icon=dev.axxa.Athena
Terminal=false
Categories=Utility;
StartupWMClass=dev.axxa.Athena
ENTRY
cat > "$PREFIX/share/icons/hicolor/scalable/apps/dev.axxa.Athena.svg" <<'ICON'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
  <path fill="#f1c47d" d="M32 5 12 59l10-4 10-31 10 31 10 4Z M4 14l17 10-3 7-10-8Z M60 14 43 24l3 7 10-8Z M8 29l9 6-2 5-5-5Z M56 29l-9 6 2 5 5-5Z"/>
  <path fill="#fff1c9" d="M32 35q1 10 9 12-8 1-9 12-1-11-9-12 8-2 9-12Z"/>
</svg>
ICON

say "Athena $RELEASE is installed in $PREFIX/bin. Open it from the menu, or run: athena-desktop"
case ":$PATH:" in
    *":$PREFIX/bin:"*) ;;
    *) say "to run \`athena\` in a terminal, add $PREFIX/bin to your PATH" ;;
esac
say "if Athena was running, close it and open it again"
