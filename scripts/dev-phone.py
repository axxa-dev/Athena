"""What dev.py does on a phone for Athena alone: the privileged server that runs outside the application goes on with its new code."""
import shlex
import time


def server(phone, device, path):
    pid = phone.shell(device, 'pidof athena_server || true')
    if not pid:
        return None
    phone.require(pid.isdecimal(), 'Ambiguous server process')
    start = phone.shell(device, f'test "$(stat -c %u /proc/{pid})" = 2000 && '
                        f'grep -Fq -- {shlex.quote(path)} /proc/{pid}/maps && cut -d" " -f22 /proc/{pid}/stat')
    phone.require(start.isdecimal(), 'Cannot verify the running shell server')
    return pid, start


def restart(phone, device, old, path):
    pid, started = old
    current = phone.shell(device, 'pidof athena_server || true')
    if current and current != pid:
        phone.require(server(phone, device, path), 'Server changed during update')
        return
    if current:
        # Android renames the old APK before removing it. Recheck PID, birth time, UID and command.
        phone.shell(device, f'test "$(pidof athena_server)" = {pid} && test "$(stat -c %u /proc/{pid})" = 2000 && '
                    f'test "$(cut -d\' \' -f22 /proc/{pid}/stat)" = {started} && '
                    f'test "$(tr \'\\000\' \'\\n\' </proc/{pid}/cmdline | head -n1)" = athena_server && kill -TERM {pid}')
        deadline = time.monotonic() + 5
        while phone.shell(device, 'pidof athena_server || true'):
            phone.require(time.monotonic() < deadline, 'Old server did not stop')
            time.sleep(0.2)
    phone.require(phone.installed(device) == path, 'Package changed during restart')
    phone.shell(device, f'if ! pidof athena_server >/dev/null; then CLASSPATH={shlex.quote(path)} '
                'setsid nohup app_process /system/bin --nice-name=athena_server ro.athena.server.Server '
                '>/dev/null 2>&1 </dev/null & fi')


def before(phone, device, path):
    return server(phone, device, path)


def after(phone, device, path, old, changed):
    if not old:
        return 'inactive server left off'
    if changed:
        restart(phone, device, old, path)
    reply = phone.shell(device, 'content call --uri content://ro.athena.api --method service')
    phone.require('service=' in reply and 'error=' not in reply and 'service=null' not in reply and server(phone, device, path),
                  'New server or Binder not ready')
    return 'shell server and Binder verified'
