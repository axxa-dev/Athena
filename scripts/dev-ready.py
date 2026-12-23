"""Whether the installed service answers and is the new one. dev.py sends this file with an installation."""
import json
import os
from pathlib import Path
import socket
import stat
import struct


def control(method):
    path = Path.home() / '.local/share/athena/daemon.sock'
    info = path.stat()
    if not (stat.S_ISSOCK(info.st_mode) and info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o600):
        raise ValueError('Unexpected daemon socket owner or permissions')
    with socket.socket(socket.AF_UNIX) as channel:
        channel.settimeout(3)
        channel.connect(str(path))
        data = json.dumps(method).encode()
        channel.sendall(struct.pack('>I', len(data)) + data)
        head = channel.recv(4, socket.MSG_WAITALL)
        if len(head) != 4 or (length := struct.unpack('>I', head)[0]) >= 1024:
            raise ValueError('Invalid daemon response')
        return json.loads(channel.recv(length, socket.MSG_WAITALL))['Ok']


def ready(local):
    return control('Hello') == (local / 'bin/athena-daemon').stat().st_mtime_ns and isinstance(control('HostOn'), bool)
