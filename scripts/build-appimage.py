#!/usr/bin/env python3
"""Puts the programs of a Linux release into one file that runs without being installed: build-appimage.py ARCHIVE RUNTIME

ARCHIVE is what `cargo xtask dist` made (athena-…-linux-x86_64.tar.gz); the image is written beside it, under the same name.
RUNTIME is the start of every AppImage, from https://github.com/AppImage/type2-runtime. It is used only if its SHA-256 is the
one in packaging/linux/appimage-runtime.sha256. The graphics libraries (Vulkan, Wayland, X11, fontconfig) are the system's.
Needs mksquashfs and desktop-file-validate.
"""
import hashlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ID = 'dev.axxa.Athena'
# The image is the window; `--login` is the service, which starts with the session; called `athena`, it is the command.
RUN = '''#!/bin/sh
here=$(dirname "$(readlink -f "$0")")/usr/bin
name=${ARGV0##*/}
unset ARGV0
case "$name:$1" in
  athena:*) exec "$here/athena" "$@" ;;
  *:--login) exec "$here/athena-daemon" "$@" ;;
  *) exec "$here/athena-desktop" "$@" ;;
esac
'''


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    archive, runtime = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).read_bytes()
    wanted = (ROOT / 'packaging/linux/appimage-runtime.sha256').read_text().split()[0]
    if (found := hashlib.sha256(runtime).hexdigest()) != wanted:
        sys.exit(f'the AppImage runtime is not the one this project names: {found}')
    for tool in ('mksquashfs', 'desktop-file-validate'):
        if shutil.which(tool) is None:
            sys.exit(f'{tool} is needed and was not found')
    with tempfile.TemporaryDirectory(dir=archive.parent) as work:
        work = Path(work)
        with tarfile.open(archive) as packed:
            packed.extractall(work, filter='data')
        (programs,) = [folder for folder in work.iterdir() if folder.is_dir()]
        image, texts = work / 'image', work / 'image/usr/share/doc/athena'
        (image / 'usr').mkdir(parents=True)
        programs.rename(image / 'usr/bin')
        texts.mkdir(parents=True)
        for text in ('LICENSE', 'NOTICE'):
            (image / 'usr/bin' / text).rename(texts / text)
        entry, icon = ROOT / f'packaging/linux/{ID}.desktop', ROOT / 'assets/site/favicon.svg'
        subprocess.run(['desktop-file-validate', entry], check=True)
        for file, place, name in ((entry, 'applications', f'{ID}.desktop'), (icon, 'icons/hicolor/scalable/apps', f'{ID}.svg')):
            (image / 'usr/share' / place).mkdir(parents=True)
            # What reads an image looks for both at its top as well.
            for folder in (image / 'usr/share' / place, image):
                shutil.copyfile(file, folder / name)
        (image / 'AppRun').write_text(RUN)
        (image / 'AppRun').chmod(0o755)
        packed = work / 'image.squashfs'
        subprocess.run(['mksquashfs', image, packed, '-root-owned', '-noappend', '-comp', 'zstd', '-quiet', '-no-progress'], check=True)
        out = archive.with_name(archive.name.removesuffix('.tar.gz') + '.AppImage')
        out.write_bytes(runtime + packed.read_bytes())
        out.chmod(0o755)
    print(out)


main()
