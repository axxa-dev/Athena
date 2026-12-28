"""What a trial of Athena needs besides a private desktop: the service, another computer beside it, and a pairing.

    cargo build -p athena-desktop -p athena-app
    python3 -B scripts/places open mutter scripts/trial.py
    python3 -B scripts/places say mutter 'service(); window(); sleep(2); picture("begin")'
    python3 -B scripts/places say mutter 'service("other"); pair("other"); click(90, 40); picture("paired")'

`ATHENA_BIN` names another folder than target/debug. Each computer has a state folder of its own in the trial's home, by
its name; `athena` is the one whose window is seen."""

import contextlib
import json
import os
import signal
import socket
import struct

BIN = Path(os.environ.get('ATHENA_BIN', 'target/debug')).resolve()


def close(name=None, program='athena-desktop'):
    """Ends the windows of a computer, or of all of them, also those a service opened. They are known by their state folder,
    never by their name alone: the person's own Athena may run on this machine."""
    for own in Path('/proc').glob('[0-9]*'):
        with contextlib.suppress(OSError):
            state = dict(one.partition(b'=')[::2] for one in (own / 'environ').read_bytes().split(b'\0')).get(b'ATHENA_HOME', b'')
            ours = Path(state.decode()).parent == home and name in (None, Path(state.decode()).name)
            if ours and (own / 'exe').readlink().name.startswith(program):
                os.kill(int(own.name), signal.SIGTERM)


# A window starts its service again when that ended, and one opened by a service is nobody's child.
trial.held.callback(close, program='athena')


def service(name='athena', **settings):
    """Starts the service of a computer, with what its person chose, and waits until it answers."""
    state = home / name
    state.mkdir(mode=0o700, exist_ok=True)
    if settings:
        (state / 'settings').write_text(''.join(f'{key.replace("_", ".")}={value}\n' for key, value in settings.items()))
    running = start(f'{name}-daemon', BIN / 'athena-daemon', ATHENA_HOME=str(state), SHELL='/bin/bash')
    wait_for(f'the service of {name}', (state / 'daemon.sock').is_socket, running)
    call({'SetProfileName': name.capitalize()}, name)


def window(name='athena', *args):
    start(f'{name}-window', BIN / 'athena-desktop', *args, ATHENA_HOME=str(home / name), SHELL='/bin/bash')


def athena(*words, of='athena'):
    """What the command line says of a computer."""
    return run(BIN / 'athena', *words, ATHENA_HOME=str(home / of))


def call(what, name='athena'):
    """Asks the service of a computer what its window would ask (`crates/athena-desktop/src/ipc.rs`)."""
    with socket.socket(socket.AF_UNIX) as line:
        line.connect(str(home / name / 'daemon.sock'))
        body = json.dumps(what).encode()
        line.sendall(struct.pack('>I', len(body)) + body)
        size, = struct.unpack('>I', line.recv(4, socket.MSG_WAITALL))
        answer = json.loads(line.recv(size, socket.MSG_WAITALL))
    assert 'Err' not in answer, answer
    return answer['Ok']


def shows(feed='Devices', name='athena'):
    """What the window of a computer would show."""
    return call({'Snapshot': feed}, name)


def asks(other, name='athena'):
    """Has this computer ask the other one to pair, and waits until both show the numbers. Gives what was asked."""
    key = shows('Computer', other)['identity']
    wait_for(f'{other} is found', lambda: any(one['key'] == key for one in shows(name=name)['nearby'] + shows(name=name)['phones']), timeout=30)
    if not any(one['key'] == key for one in shows(name=name)['phones']):
        call({'AddNearby': key}, name)
    else:
        call({'Pair': key}, name)

    def both():
        there = shows(name=other)['guest_requests']
        here = [one['pairing'] for one in shows(name=name)['phones'] if one['key'] == key]
        return there and here and isinstance(here[0], dict) and (key, there[0]['id'], sorted(here[0]['Choose']))
    return wait_for('both show the numbers', both, timeout=30)


def pair(other, name='athena'):
    """Pairs two computers, as two people do who compare what both show."""
    key, asked, order = asks(other, name)
    call({'AnswerPairing': [key, order]}, name)
    call({'AnswerGuest': [asked, order]}, other)
    wait_for('they are paired', lambda: any(one['key'] == key and one['paired'] for one in shows(name=name)['phones']), timeout=30)
    return key
