"""User-session installer, run locally or over SSH. Accept only the five expected archive members."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import time

HOME = Path.home()
LOCAL = HOME / '.local'
UNIT = 'athena-desktop.service'
FILES = [LOCAL / 'bin' / name for name in ('athena', 'athena-daemon', 'athena-desktop')] + [
    LOCAL / 'share/applications/ro.athena.Desktop.desktop',
    LOCAL / 'share/icons/hicolor/scalable/apps/ro.athena.Desktop.svg',
]


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def run(*args, check=True):
    return subprocess.run(args, capture_output=True, text=True, timeout=30, check=check)


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def running(program):
    ids = run('pgrep', '-u', str(os.getuid()), '-x', program.name, check=False).stdout.split()
    return [Path('/proc', pid, 'exe') for pid in ids]


def control(method):
    path = HOME / '.local/share/athena/daemon.sock'
    info = path.stat()
    require(stat.S_ISSOCK(info.st_mode) and info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o600,
            'Unexpected daemon socket owner or permissions')
    with socket.socket(socket.AF_UNIX) as channel:
        channel.settimeout(3)
        channel.connect(str(path))
        data = json.dumps(method).encode()
        channel.sendall(struct.pack('>I', len(data)) + data)
        length, = struct.unpack('>I', channel.recv(4, socket.MSG_WAITALL))
        require(length < 1024, 'Invalid daemon response')
        return json.loads(channel.recv(length, socket.MSG_WAITALL))['Ok']


def start():
    run('systemd-run', '--user', '--quiet', '--collect', '--unit=' + UNIT,
        '--property=ExitType=cgroup', '--property=Type=exec', str(FILES[2]))
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        try:
            if all(len(ids := running(p)) == 1 and ids[0].samefile(p) for p in FILES[1:3]):
                if control('Hello') == FILES[1].stat().st_mtime_ns and isinstance(control('HostOn'), bool):
                    return
        except (OSError, ValueError, KeyError, struct.error):
            pass
        time.sleep(0.3)
    raise SystemExit('Desktop or daemon failed readiness check')


def stop(active):
    """Stop the unit, and a window or service of the same program that the person started outside it, from the app menu."""
    if active:
        run('systemctl', '--user', 'stop', UNIT)
    for program in reversed(FILES[1:3]):
        for process in running(program):
            os.kill(int(process.parent.name), signal.SIGTERM)
        deadline = time.monotonic() + 10
        while running(program):
            require(time.monotonic() < deadline, 'The running desktop did not stop')
            time.sleep(0.2)


def stage(folder, expected):
    staged = []
    with tarfile.open(fileobj=sys.stdin.buffer, mode='r|') as archive:
        for i, member in enumerate(archive):
            require(i < len(FILES) and member.name == FILES[i].name and member.isfile(), 'Unexpected payload')
            path = folder / member.name
            with os.fdopen(os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o755 if i < 3 else 0o644), 'wb') as out:
                shutil.copyfileobj(archive.extractfile(member), out)
            require(digest(path) == expected[i], 'Transfer digest mismatch')
            staged.append(path)
    require(len(staged) == len(FILES), 'Incomplete payload')
    for binary in staged[:3]:
        require('not found' not in run('ldd', binary).stdout, 'Missing desktop runtime library')
    require('Usage:' in run(staged[0], '--help').stdout, 'CLI startup failed')
    run('desktop-file-validate', staged[3])
    return staged


def install(expected):
    run('systemctl', '--user', 'is-active', '--quiet', 'graphical-session.target')
    for path in FILES:
        require(not path.is_symlink() and path.resolve().is_relative_to(HOME.resolve()), 'Unsafe installation path')
        if path.exists():
            require(path.is_file() and path.stat().st_uid == os.getuid(), 'Unexpected file owner')
        path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=LOCAL, prefix='.athena-') as folder:
        staged = stage(Path(folder), expected)
        unit = run('systemctl', '--user', 'show', UNIT, '-p', 'LoadState', '--value').stdout.strip()
        active = unit == 'loaded'
        require(unit == 'not-found' or (active and run('systemctl', '--user', 'show', UNIT, '-p', 'Transient',
                                                       '--value').stdout.strip() == 'yes'), 'Unmanaged unit')
        for binary in FILES[1:3]:
            processes = running(binary)
            require(all(process.samefile(binary) for process in processes), 'Another desktop process is running')
        changed = [i for i, path in enumerate(FILES) if not path.exists() or digest(path) != expected[i]]
        backup = Path(tempfile.mkdtemp(dir=LOCAL, prefix='.athena-previous-')) if any(FILES[i].exists() for i in changed) else None
        for i in changed:
            if FILES[i].exists():
                os.link(FILES[i], backup / FILES[i].name)
        stop(active)
        installed = []
        try:
            for i in changed:
                os.replace(staged[i], FILES[i])
                installed.append(i)
            require([digest(path) for path in FILES] == expected, 'Installed digest mismatch')
            start()
        except (Exception, SystemExit):
            run('systemctl', '--user', 'stop', UNIT, check=False)
            for i in installed:
                if backup and (backup / FILES[i].name).is_file():
                    os.replace(backup / FILES[i].name, FILES[i])
                elif digest(FILES[i]) == expected[i]:
                    FILES[i].unlink()
            if active:
                start()
            raise


if __name__ == '__main__':
    install(sys.argv[1:])
