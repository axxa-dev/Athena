#!/usr/bin/env python3
"""Puts the programs of a Linux release into a Flatpak bundle: build-flatpak.py ARCHIVE

ARCHIVE is what `cargo xtask dist` made (athena-…-linux-x86_64.tar.gz); the bundle is written beside it, under the same name.
Nothing is compiled again: the programs are the ones the archive holds, so they must be built where the C library is no newer
than the runtime's. Needs flatpak with the runtime below and its SDK, appstreamcli, desktop-file-validate and, to check the
icon, the SVG reader of gdk-pixbuf (librsvg).
"""
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ID = 'dev.axxa.Athena'
RUNTIME = '26.08'
# The terminal, `adb` and the programs asked for by devices the person allowed are the person's own, outside: that is the last
# one (crates/athena-net/src/outside.rs). Whoever may ask for those can do there what the person can, as with `ssh`.
ALLOWED = (
    '--share=network',
    '--share=ipc',
    '--socket=wayland',
    '--socket=fallback-x11',
    '--device=dri',
    '--talk-name=org.freedesktop.Notifications',
    '--talk-name=org.freedesktop.Flatpak',
)


def run(*command):
    subprocess.run([str(word) for word in command], check=True)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    archive = Path(sys.argv[1]).resolve()
    entry, about = ROOT / f'packaging/linux/{ID}.desktop', ROOT / f'packaging/linux/{ID}.metainfo.xml'
    run('desktop-file-validate', entry)
    run('appstreamcli', 'validate', '--no-net', about)
    with tempfile.TemporaryDirectory(dir=archive.parent) as work:
        work = Path(work)
        build, repository = work / 'build', work / 'repository'
        run('flatpak', 'build-init', build, ID, 'org.freedesktop.Sdk', 'org.freedesktop.Platform', RUNTIME)
        with tarfile.open(archive) as packed:
            packed.extractall(work / 'programs', filter='data')
        (programs,) = (work / 'programs').iterdir()
        for file in programs.iterdir():
            text = file.name in ('LICENSE', 'NOTICE')
            place = build / 'files' / (f'share/licenses/{ID}' if text else 'bin')
            place.mkdir(parents=True, exist_ok=True)
            file.rename(place / file.name)
        for file, place, name in (
            (entry, 'applications', entry.name),
            (about, 'metainfo', about.name),
            (ROOT / 'assets/site/favicon.svg', 'icons/hicolor/scalable/apps', f'{ID}.svg'),
        ):
            folder = build / 'files/share' / place
            folder.mkdir(parents=True, exist_ok=True)
            (folder / name).write_bytes(file.read_bytes())
        run('flatpak', 'build-finish', build, '--command=athena-desktop', *ALLOWED)
        run('flatpak', 'build-export', repository, build)
        out = archive.with_name(archive.name.removesuffix('.tar.gz') + '.flatpak')
        run('flatpak', 'build-bundle', '--runtime-repo=https://flathub.org/repo/flathub.flatpakrepo', repository, out, ID)
    print(out)


main()
