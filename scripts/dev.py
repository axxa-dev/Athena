"""Build once per platform, then deploy only the explicitly selected targets."""
import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
import hashlib
import io
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
# Deployment destinations belong to the developer, not to the public source tree.
PROFILE = ROOT / 'docs/user/deploy.toml'
CONFIG = tomllib.loads(PROFILE.read_text()) if PROFILE.exists() else {}
DESKTOPS = CONFIG.get('desktops', {'local': ''})
PHONES = CONFIG.get('phones', {})
PACKAGE = 'ro.athena'
APK = ROOT / 'target/distribution/android/debug/athena-debug.apk'
SSH = ['ssh', '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=6', '-o', 'StrictHostKeyChecking=yes']


class Failure(Exception):
    pass


def require(ok, message):
    if not ok:
        raise Failure(message)


def capture(*args, timeout=120, data=None):
    result = subprocess.run(args, cwd=ROOT, input=data, capture_output=True, timeout=timeout)
    if result.returncode:
        category = re.search(rb'INSTALL_FAILED_[A-Z_]+', result.stdout + result.stderr)
        raise Failure(category.group().decode() if category else f'{Path(args[0]).name} failed ({result.returncode})')
    return result.stdout.decode().strip()


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def installed_version(candidates):
    """The version code of the application one phone holds, 0 when it cannot be read (the phone then refuses by itself)."""
    try:
        listed = shell(next(iter(candidates.values())), 'pm list packages --show-versioncode ' + PACKAGE)
    except (Failure, OSError, subprocess.SubprocessError):
        return 0
    version = re.search(r'^package:' + re.escape(PACKAGE) + r' versionCode:(\d+)$', listed, re.MULTILINE)
    return int(version[1]) if version else 0


def build(targets, version_code=0):
    if set(targets).intersection(DESKTOPS):
        subprocess.run(['cargo', 'build', '--locked', '--release', '-p', 'athena-desktop', '-p', 'athena-app', '--bins'],
                       cwd=ROOT, check=True)
    if set(targets).intersection(PHONES):
        require(os.environ.get('ANDROID_HOME'), 'Set ANDROID_HOME first')
        environment = dict(os.environ)
        if version_code:
            # Only what Android compares at installation: a phone refuses a package below the one it holds. It is not
            # a build number; a release takes that from ATHENA_BUILD_NUMBER.
            environment['ATHENA_ANDROID_VERSION_CODE'] = str(version_code)
        subprocess.run(['cargo', 'xtask', 'android-dev'], cwd=ROOT, check=True, env=environment)
        capture(tool('zipalign'), '-c', '-P', '16', '4', APK)
        apk_info(APK)


def desktop_payload():
    artwork = base64.b64encode((ROOT / 'assets/valkyrie-launcher.png').read_bytes()).decode('ascii')
    svg = ET.Element('svg', xmlns='http://www.w3.org/2000/svg', viewBox='0 0 512 512', width='512', height='512')
    clip = ET.SubElement(svg, 'clipPath', id='mask')
    ET.SubElement(clip, 'rect', width='512', height='512', rx='108')
    ET.SubElement(svg, 'image', width='512', height='512', **{
        'clip-path': 'url(#mask)', '{http://www.w3.org/1999/xlink}href': 'data:image/png;base64,' + artwork,
    })
    desktop = (b'[Desktop Entry]\nType=Application\nName=Athena\nExec=athena-desktop\nIcon=ro.athena.Desktop\n'
               b'Terminal=false\nCategories=Utility;\nStartupWMClass=ro.athena.Desktop\n')
    buf = io.BytesIO()
    hashes = []
    with tarfile.open(fileobj=buf, mode='w') as archive:
        for name in ('athena', 'athena-daemon', 'athena-desktop'):
            path = ROOT / 'target/release' / name
            hashes.append(digest(path))
            archive.add(path, arcname=name, recursive=False)
        for name, body in [('ro.athena.Desktop.desktop', desktop), ('ro.athena.Desktop.svg', ET.tostring(svg))]:
            info = tarfile.TarInfo(name)
            info.size = len(body)
            archive.addfile(info, io.BytesIO(body))
            hashes.append(hashlib.sha256(body).hexdigest())
    return buf.getvalue(), hashes


def desktop(alias, payload):
    data, hashes = payload
    installer = ROOT / 'scripts/install-desktop.py'
    host = DESKTOPS[alias]
    if not host:
        cmd = [sys.executable, installer, *hashes]
    else:
        cmd = [*SSH, '--', host, shlex.join(['python3', '-c', installer.read_text(), *hashes])]
    capture(*cmd, data=data, timeout=210)
    return 'installed; CLI, running window, daemon and checksums verified'


def tool(name):
    return Path(os.environ['ANDROID_HOME']) / 'build-tools/36.0.0' / name


def apk_info(path):
    signing = capture(tool('apksigner'), 'verify', '--print-certs', path)
    certs = re.findall(r'Signer #\d+ certificate SHA-256 digest: ([a-fA-F0-9]{64})', signing)
    package = capture(tool('aapt2'), 'dump', 'badging', path)
    version = re.search(r"package: name='ro\.athena' versionCode='(\d+)'", package)
    require(len(certs) == 1 and version, 'Unexpected APK identity')
    return certs[0], int(version[1])


def shell(device, command, timeout=20):
    return capture('adb', '-s', device, 'shell', command, timeout=timeout)


def phones(requested):
    found = {name: {} for name in requested}
    for row in capture('adb', 'devices', '-l').splitlines()[1:]:
        match = re.fullmatch(r'(.+?)\s+device\s+(.+)', row)
        if not match:
            continue
        transport, details = match.groups()
        for name in requested:
            if not any(f.startswith('model:' + PHONES[name]) for f in details.split()):
                continue
            try:
                model, serial, abi, sdk = shell(transport, 'getprop ro.product.model; getprop ro.serialno; '
                                               'getprop ro.product.cpu.abi; getprop ro.build.version.sdk').splitlines()
                if model.startswith(PHONES[name]) and serial not in ('', 'unknown') and abi == 'arm64-v8a' and int(sdk) >= 30:
                    # Prefer direct transports: replacing the application interrupts its own tunnel.
                    if serial not in found[name] or not transport.startswith('127.'):
                        found[name][serial] = transport
            except (ValueError, Failure, subprocess.TimeoutExpired):
                continue
    return found


def base_apk(device):
    path = shell(device, 'pm path ' + PACKAGE)
    require(re.fullmatch(r'package:/[^\n]+/base\.apk', path), 'Expected one installed base APK')
    return path.removeprefix('package:')


def server(device, path):
    pid = shell(device, 'pidof athena_server || true')
    if not pid:
        return None
    require(pid.isdecimal(), 'Ambiguous server process')
    start = shell(device, f'test "$(stat -c %u /proc/{pid})" = 2000 && '
                  f'grep -Fq -- {shlex.quote(path)} /proc/{pid}/maps && cut -d" " -f22 /proc/{pid}/stat')
    require(start.isdecimal(), 'Cannot verify the running shell server')
    return pid, start


def restart_server(device, old, path):
    pid, started = old
    current = shell(device, 'pidof athena_server || true')
    if current and current != pid:
        require(server(device, path), 'Server changed during update')
    else:
        if current:
            # Android renames the old APK before removing it. Recheck PID, birth time, UID and command.
            shell(device, f'test "$(pidof athena_server)" = {pid} && test "$(stat -c %u /proc/{pid})" = 2000 && '
                  f'test "$(cut -d\' \' -f22 /proc/{pid}/stat)" = {started} && '
                  f'test "$(tr \'\\000\' \'\\n\' </proc/{pid}/cmdline | head -n1)" = athena_server && kill -TERM {pid}')
            deadline = time.monotonic() + 5
            while shell(device, 'pidof athena_server || true'):
                require(time.monotonic() < deadline, 'Old server did not stop')
                time.sleep(0.2)
        require(base_apk(device) == path, 'Package changed during restart')
        shell(device, f'if ! pidof athena_server >/dev/null; then CLASSPATH={shlex.quote(path)} '
              'setsid nohup app_process /system/bin --nice-name=athena_server ro.athena.server.Server '
              '>/dev/null 2>&1 </dev/null & fi')


def verify_server(device, path):
    reply = shell(device, 'content call --uri content://ro.athena.api --method service')
    require('service=' in reply and 'error=' not in reply and 'service=null' not in reply and server(device, path),
            'New server or Binder not ready')


def phone(candidates):
    require(candidates, 'offline; not updated')
    require(len(candidates) == 1, 'ambiguous model; not updated')
    serial, device = next(iter(candidates.items()))
    require(not device.startswith('127.'), 'connect directly over USB or Wireless debugging; not updated')
    before = base_apk(device)
    with tempfile.TemporaryDirectory() as folder:
        previous = Path(folder) / 'previous.apk'
        capture('adb', '-s', device, 'pull', before, previous)
        signer, version = apk_info(previous)
        new_signer, new_version = apk_info(APK)
        require(signer == new_signer and version <= new_version, 'signer or version conflict; not updated')
        old = server(device, before)
        expected = digest(APK)
        changed = digest(previous) != expected
        require(shell(device, 'getprop ro.serialno') == serial and base_apk(device) == before, 'Target changed')
        if changed:
            try:
                result = capture('adb', '-s', device, 'install', '-r', APK, timeout=180)
                require('Success' in result, 'Installer did not confirm replacement')
            except subprocess.TimeoutExpired:
                # Verify the actual installed bytes below; do not retry an uncertain installation.
                pass
        path = base_apk(device)
        actual = Path(folder) / 'installed.apk'
        capture('adb', '-s', device, 'pull', path, actual)
        require(digest(actual) == expected, 'Installed APK digest mismatch')
    launch = shell(device, 'am start -W --user 0 -n ro.athena/.MainActivity', timeout=40)
    require('Status: ok' in launch, 'Launcher failed')
    if old:
        if changed:
            restart_server(device, old, path)
        verify_server(device, path)
    require(shell(device, 'pidof ro.athena').isdecimal(), 'App did not stay running')
    return 'APK and activity verified; ' + ('shell server and Binder verified' if old else 'inactive server left off')


def main():
    parser = argparse.ArgumentParser(prog='./dev.sh', description='Build selected targets; deploy preserves user data and never grants permissions.')
    parser.add_argument('action', choices=['build', 'deploy'])
    parser.add_argument('targets', choices=(*DESKTOPS, *PHONES), nargs='+')
    args = parser.parse_args()
    targets = list(dict.fromkeys(args.targets))
    if args.action == 'build':
        build(targets)
        return 0
    mobile = set(targets).intersection(PHONES)
    try:
        devices = phones(mobile) if mobile else {}
    except (OSError, Failure, subprocess.SubprocessError):
        devices = {}
    # The package is built at least as high as the highest one a selected phone holds, so every one of them accepts it.
    build(targets, max((installed_version(found) for found in devices.values() if len(found) == 1), default=0))
    payload = desktop_payload() if set(targets).intersection(DESKTOPS) else None

    def deploy(target):
        try:
            result = desktop(target, payload) if target in DESKTOPS else phone(devices.get(target))
            print(f'{target.upper()}: {result}', flush=True)
            return True
        except (Failure, OSError, subprocess.SubprocessError) as error:
            reason = str(error) if isinstance(error, Failure) else type(error).__name__
            print(f'{target.upper()}: {reason}; deployment incomplete', file=sys.stderr, flush=True)
            return False

    with ThreadPoolExecutor(max_workers=4) as pool:
        results = list(pool.map(deploy, targets))
    return int(not all(results))


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (Failure, OSError, subprocess.SubprocessError) as error:
        sys.exit(str(error) if isinstance(error, Failure) else 'Build or staging failed; no deployments started')
