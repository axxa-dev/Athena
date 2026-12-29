#!/usr/bin/env python3
"""Puts the programs of a macOS release into Athena.app, as a person opens it: package-macos.py ARCHIVE

ARCHIVE is what `cargo xtask dist` made on a Mac (athena-…-macos-aarch64.tar.gz); the application is written beside it, zipped,
under the same name. It is sealed without a certificate and not notarized: macOS asks its person before it opens it.
Runs on macOS, with its own sips, iconutil, codesign and ditto.
"""
import plistlib
import re
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICON = ROOT / 'fastlane/metadata/android/en-US/images/icon.png'
# Up to the picture's own 512 pixels: nothing is enlarged.
SIZES = ((16, 1), (16, 2), (32, 1), (32, 2), (128, 1), (128, 2), (256, 1), (256, 2), (512, 1))


def run(*command):
    subprocess.run([str(word) for word in command], check=True, stdout=subprocess.DEVNULL)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    archive = Path(sys.argv[1]).resolve()
    name = archive.name.removesuffix('.tar.gz')
    # athena-0.1.0-dev.42-macos-aarch64, or without the build when it is no release
    version, build = re.match(r'athena-([0-9.]+)(?:-[a-z]+\.([0-9]+))?-macos-', name).groups()
    with tempfile.TemporaryDirectory(dir=archive.parent) as work:
        work = Path(work)
        with tarfile.open(archive) as packed:
            packed.extractall(work, filter='data')
        app = work / 'Athena.app'
        programs, resources = app / 'Contents/MacOS', app / 'Contents/Resources'
        resources.mkdir(parents=True)
        (work / name).rename(programs)
        for text in ('LICENSE', 'NOTICE'):
            (programs / text).rename(resources / text)
        icons = work / 'Athena.iconset'
        icons.mkdir()
        for points, scale in SIZES:
            file = icons / f'icon_{points}x{points}{"@2x" if scale == 2 else ""}.png'
            run('sips', '-z', points * scale, points * scale, ICON, '--out', file)
        run('iconutil', '--convert', 'icns', '--output', resources / 'Athena.icns', icons)
        with open(app / 'Contents/Info.plist', 'wb') as file:
            plistlib.dump({
                'CFBundleName': 'Athena',
                'CFBundleDisplayName': 'Athena',
                'CFBundleIdentifier': 'dev.axxa.Athena',
                'CFBundleExecutable': 'athena-desktop',
                'CFBundleIconFile': 'Athena',
                'CFBundlePackageType': 'APPL',
                'CFBundleInfoDictionaryVersion': '6.0',
                'CFBundleShortVersionString': version,
                'CFBundleVersion': build or '1',
                'LSApplicationCategoryType': 'public.app-category.developer-tools',
                'NSHighResolutionCapable': True,
                'NSPrincipalClass': 'NSApplication',
            }, file)
        run('codesign', '--force', '--deep', '--sign', '-', app)
        run('codesign', '--verify', '--deep', '--strict', app)
        out = archive.with_name(name + '.zip')
        # As Finder's own Compress does: the seal and the attributes stay.
        run('ditto', '-c', '-k', '--sequesterRsrc', '--keepParent', app, out)
    print(out)


main()
