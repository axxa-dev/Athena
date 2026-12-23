"""Build a project once, then put it on the chosen computers and phones, or its website on Cloudflare.

The same file in every project: dev.toml says what the project is, and targets.toml where things go. Change it in site-kit and
run `bun kit.js update`. Over SSH this file sends itself, so a computer needs only Python 3.11 and systemd.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib


class Failure(Exception):
    pass


def require(ok, message):
    if not ok:
        raise Failure(message)


def digest(path):
    with open(path, 'rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


# ---------- on the computer that gets it: python3 -c <this file> --install <spec> < archive ----------

class Installer:
    """`spec`: name, unit, files [[place in ~/.local, digest, is a program]], and window, services, alone, start, ready."""

    def __init__(self, spec):
        self.spec = spec
        self.home = Path.home()
        self.local = self.home / '.local'
        self.files = [self.local / place for place, _, _ in spec['files']]
        self.expected = [value for _, value, _ in spec['files']]
        self.unit = spec['unit']
        self.window = self.local / 'bin' / spec['window'] if spec['window'] else None
        self.services = [self.local / 'bin' / name for name in spec['services']]
        self.kept = [*self.services, *([self.window] if self.window else [])]

    @staticmethod
    def run(*args, check=True):
        return subprocess.run([str(arg) for arg in args], capture_output=True, text=True, timeout=30, check=check)

    def processes(self, program):
        """Those that run the installed file, and those that run another one of the same name."""
        own, others = [], []
        for pid in self.run('pgrep', '-u', os.getuid(), '-x', program.name[:15], check=False).stdout.split():
            try:
                same = program.exists() and Path('/proc', pid, 'exe').samefile(program)
            except OSError:
                continue
            (own if same else others).append(int(pid))
        return own, others

    def running(self, program):
        return self.processes(program)[0]

    def loaded(self):
        state = self.run('systemctl', '--user', 'show', self.unit, '-p', 'LoadState', '--value').stdout.strip()
        if state == 'not-found':
            return False
        kind = self.run('systemctl', '--user', 'show', self.unit, '-p', 'Transient', '--value').stdout.strip()
        require(state == 'loaded' and kind == 'yes', 'Unmanaged unit')
        return True

    def ready(self):
        if not all(len(self.running(program)) == 1 for program in ([*self.services, self.window] if self.spec['ready'] else [self.window])):
            return False
        if not self.spec['ready']:
            return True
        scope = {}
        exec(self.spec['ready'], scope)  # the project's own check, from the same sender as this file
        try:
            return bool(scope['ready'](self.local))
        except (OSError, ValueError, KeyError):
            return False

    def start(self):
        self.run('systemd-run', '--user', '--quiet', '--collect', '--unit=' + self.unit, '--property=ExitType=cgroup',
                 '--property=Type=exec', self.window)
        if not self.spec['ready']:
            time.sleep(2)  # a window that cannot start ends at once
        deadline = time.monotonic() + 30
        while not self.ready():
            require(time.monotonic() < deadline, 'It did not become ready')
            time.sleep(0.3)

    def stop(self, unit):
        """The unit, and what the person started outside it from the menu. Never a program of the same name from elsewhere."""
        if unit:
            self.run('systemctl', '--user', 'stop', self.unit)
        for program in reversed(self.kept):
            for pid in self.running(program):
                try:
                    os.kill(pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
            deadline = time.monotonic() + 10
            while self.running(program):
                require(time.monotonic() < deadline, f'{program.name} did not stop')
                time.sleep(0.2)

    def stage(self, folder):
        staged = []
        with tarfile.open(fileobj=sys.stdin.buffer, mode='r|') as archive:
            for i, member in enumerate(archive):
                require(i < len(self.files) and member.name == str(i) and member.isfile(), 'Unexpected payload')
                path = folder / str(i) / self.files[i].name
                path.parent.mkdir()
                program = self.spec['files'][i][2]
                with os.fdopen(os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o755 if program else 0o644), 'wb') as out:
                    shutil.copyfileobj(archive.extractfile(member), out)
                require(digest(path) == self.expected[i], 'Transfer digest mismatch')
                if program:
                    require('not found' not in self.run('ldd', path, check=False).stdout, f'{path.name} misses a runtime library')
                elif path.suffix == '.desktop':
                    self.run('desktop-file-validate', path)
                staged.append(path)
        require(len(staged) == len(self.files), 'Incomplete payload')
        if self.spec['help']:
            command = next(path for path in staged if path.name == self.spec['help'])
            require('Usage:' in self.run(command, '--help').stdout, f'{command.name} does not start')
        return staged

    def install(self):
        self.run('systemctl', '--user', 'is-active', '--quiet', 'graphical-session.target')
        for path in self.files:
            require(not path.is_symlink() and path.resolve().is_relative_to(self.home.resolve()), 'Unsafe installation path')
            require(not path.exists() or (path.is_file() and path.stat().st_uid == os.getuid()), 'Unexpected file owner')
        self.local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=self.local, prefix=f'.{self.spec["name"]}-') as folder:
            staged = self.stage(Path(folder))
            unit = self.loaded()
            if self.spec['alone']:
                require(not any(self.processes(program)[1] for program in self.kept), 'Another copy of it is running')
            changed = [i for i, path in enumerate(self.files) if not path.exists() or digest(path) != self.expected[i]]
            was_open = bool(self.window and self.running(self.window))
            wanted = bool(self.window) and (self.spec['start'] == 'always' or was_open)
            if self.spec['dry']:
                return f'{len(changed)} of {len(self.files)} files would change; nothing was touched'
            if not changed and (not wanted or self.ready()):
                return 'already up to date'
            old = [i for i in changed if self.files[i].exists()]
            backup = Path(tempfile.mkdtemp(dir=self.local, prefix=f'.{self.spec["name"]}-previous-')) if old else None
            for i in old:
                os.link(self.files[i], backup / f'{i}-{self.files[i].name}')
            self.stop(unit)
            installed = []
            try:
                for i in changed:
                    self.files[i].parent.mkdir(parents=True, exist_ok=True)
                    os.replace(staged[i], self.files[i])
                    installed.append(i)
                require([digest(path) for path in self.files] == self.expected, 'Installed digest mismatch')
                if wanted:
                    self.start()
            except BaseException:
                self.run('systemctl', '--user', 'stop', self.unit, check=False)
                for i in installed:
                    if i in old:
                        os.replace(backup / f'{i}-{self.files[i].name}', self.files[i])
                    elif digest(self.files[i]) == self.expected[i]:
                        self.files[i].unlink()
                if was_open:
                    self.start()
                raise
        if shutil.which('update-desktop-database'):
            self.run('update-desktop-database', self.local / 'share/applications', check=False)
        return f'{len(changed)} files installed and verified' + ('; running' if wanted else '; not started, as it was not open')


# ---------- on the computer that sends it ----------

class Project:
    def __init__(self, root):
        self.root = root
        self.about = tomllib.loads((root / 'dev.toml').read_text())
        self.name = self.about['name']
        # Destinations belong to the person, not to the project: its own private list, or the one for all projects.
        lists = [root / 'docs/user/deploy.toml', Path.home() / '.config/dev/targets.toml']
        places = next((tomllib.loads(path.read_text()) for path in lists if path.exists()), {})
        self.desktops = places.get('desktops', {'local': ''}) if 'desktop' in self.about else {}
        self.phones = places.get('phones', {}) if 'phone' in self.about else {}
        self.site = (root / 'wrangler.jsonc').exists() and (root / 'site/kit/deploy.js').exists()

    def capture(self, *args, timeout=120, data=None):
        result = subprocess.run([str(arg) for arg in args], cwd=self.root, input=data, capture_output=True, timeout=timeout)
        if result.returncode:
            category = re.search(rb'INSTALL_FAILED_[A-Z_]+', result.stdout + result.stderr)
            why = result.stderr.decode(errors='replace').strip().rpartition('\n')[2]
            raise Failure(category.group().decode() if category else f'{Path(str(args[0])).name} failed ({result.returncode}): {why}')
        return result.stdout.decode().strip()

    def build(self, targets, devices):
        if self.desktops.keys() & targets:
            subprocess.run(self.about['desktop']['build'], cwd=self.root, check=True)
        if self.phones.keys() & targets:
            Phone(self).build(devices)

    # ----- computers -----

    def payload(self, folder, dry):
        about = self.about['desktop']
        # Where cargo built, not a fixed `target/`: CARGO_TARGET_DIR moves it, and an old binary would be sent.
        built = Path(json.loads(self.capture('cargo', 'metadata', '--format-version', '1', '--no-deps'))['target_directory']) / 'release'
        sources = [('bin/' + name, built / name, True) for name in about['programs']]
        for place, source in about['files'].items():
            source = self.root / source
            if source.is_dir():
                sources += [(f'{place}/{file.relative_to(source)}', file, False) for file in sorted(source.rglob('*')) if file.is_file()]
            else:
                sources.append((place, source, False))
        archive = folder / 'payload.tar'
        with tarfile.open(archive, mode='w') as tar:
            for i, (_, source, _) in enumerate(sources):
                tar.add(source, arcname=str(i), recursive=False)
        ready = about.get('ready')
        spec = {'name': self.name.lower(), 'unit': about.get('unit', self.name.lower() + '-desktop.service'),
                'files': [[place, digest(source), program] for place, source, program in sources],
                'window': about.get('window'), 'services': about.get('services', []), 'help': about.get('help'),
                'start': about.get('start', 'if-open'), 'alone': about.get('alone', False),
                'ready': (self.root / ready).read_text() if ready else None, 'dry': dry}
        return archive, json.dumps(spec)

    def desktop(self, target, payload):
        archive, spec = payload
        host = self.desktops[target]
        command = ['python3', '-c', Path(__file__).read_text(), '--install', spec]
        if host:
            command = ['ssh', '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=6', '-o', 'StrictHostKeyChecking=yes', '--', host, shlex.join(command)]
        else:
            command[0] = sys.executable
        return self.capture(*command, data=archive.read_bytes(), timeout=210)


class Phone:
    def __init__(self, project):
        self.project, self.about = project, project.about['phone']
        self.package = self.about['package']
        self.apk = project.root / self.about['apk']
        # What only this project does around an installation: before(phone, device, path) and after(phone, device, path, state, changed).
        self.extra = None
        if 'extra' in self.about:
            found = importlib.util.spec_from_file_location('dev_extra', project.root / self.about['extra'])
            self.extra = importlib.util.module_from_spec(found)
            found.loader.exec_module(self.extra)

    require = staticmethod(require)

    def shell(self, device, command, timeout=20):
        return self.project.capture('adb', '-s', device, 'shell', command, timeout=timeout)

    def tool(self, name):
        require(os.environ.get('ANDROID_HOME'), 'Set ANDROID_HOME first')
        return Path(os.environ['ANDROID_HOME']) / 'build-tools' / self.about['build_tools'] / name

    def build(self, devices):
        environment = dict(os.environ)
        # Only what Android compares at installation: a phone refuses a package below the one it holds, so this one is built
        # at least as high as the highest one a selected phone holds. It is not a build number.
        version = max((self.held(next(iter(found.values()))) for found in devices.values() if len(found) == 1), default=0)
        if version and 'version_code' in self.about:
            environment[self.about['version_code']] = str(version)
        self.tool('zipalign')
        subprocess.run(self.about['build'], cwd=self.project.root, check=True, env=environment)
        self.project.capture(self.tool('zipalign'), '-c', '-P', '16', '4', self.apk)
        self.info(self.apk)

    def held(self, device):
        """The version code of the application a phone holds, 0 when it cannot be read (the phone then refuses by itself)."""
        try:
            listed = self.shell(device, 'pm list packages --show-versioncode ' + self.package)
        except (Failure, OSError, subprocess.SubprocessError):
            return 0
        version = re.search(r'^package:' + re.escape(self.package) + r' versionCode:(\d+)$', listed, re.MULTILINE)
        return int(version[1]) if version else 0

    def info(self, path):
        signing = self.project.capture(self.tool('apksigner'), 'verify', '--print-certs', path)
        certs = re.findall(r'Signer #\d+ certificate SHA-256 digest: ([a-fA-F0-9]{64})', signing)
        badging = self.project.capture(self.tool('aapt2'), 'dump', 'badging', path)
        version = re.search(r"package: name='" + re.escape(self.package) + r"' versionCode='(\d+)'", badging)
        require(len(certs) == 1 and version, 'Unexpected APK identity')
        return certs[0], int(version[1])

    def find(self, requested):
        models, found = self.project.phones, {name: {} for name in requested}
        for row in self.project.capture('adb', 'devices', '-l').splitlines()[1:]:
            match = re.fullmatch(r'(.+?)\s+device\s+(.+)', row)
            if not match:
                continue
            transport, details = match.groups()
            for name in requested:
                if not any(field.startswith('model:' + models[name]) for field in details.split()):
                    continue
                try:
                    model, serial, abi, sdk = self.shell(transport, 'getprop ro.product.model; getprop ro.serialno; '
                                                         'getprop ro.product.cpu.abi; getprop ro.build.version.sdk').splitlines()
                    if model.startswith(models[name]) and serial not in ('', 'unknown') and abi == 'arm64-v8a' and int(sdk) >= self.about['min_sdk']:
                        # Prefer direct transports: replacing an application can interrupt its own tunnel.
                        if serial not in found[name] or not transport.startswith('127.'):
                            found[name][serial] = transport
                except (ValueError, Failure, subprocess.TimeoutExpired):
                    continue
        return found

    def installed(self, device):
        path = self.shell(device, 'pm path ' + self.package)
        require(re.fullmatch(r'package:/[^\n]+/base\.apk', path), 'Expected one installed base APK')
        return path.removeprefix('package:')

    def deploy(self, candidates, dry):
        require(candidates, 'offline; not updated')
        require(len(candidates) == 1, 'ambiguous model; not updated')
        serial, device = next(iter(candidates.items()))
        require(not device.startswith('127.'), 'connect directly over USB or Wireless debugging; not updated')
        capture = self.project.capture
        before = self.installed(device)
        with tempfile.TemporaryDirectory() as folder:
            previous = Path(folder) / 'previous.apk'
            capture('adb', '-s', device, 'pull', before, previous)
            signer, version = self.info(previous)
            new_signer, new_version = self.info(self.apk)
            require(signer == new_signer and version <= new_version, 'signer or version conflict; not updated')
            expected = digest(self.apk)
            changed = digest(previous) != expected
            if dry:
                return ('it would be updated' if changed else 'already up to date') + '; nothing was touched'
            state = self.extra.before(self, device, before) if self.extra else None
            require(self.shell(device, 'getprop ro.serialno') == serial and self.installed(device) == before, 'Target changed')
            if changed:
                try:
                    result = capture('adb', '-s', device, 'install', '-r', self.apk, timeout=180)
                    require('Success' in result, 'Installer did not confirm replacement')
                except subprocess.TimeoutExpired:
                    pass  # The bytes that are installed are checked below; an uncertain installation is not repeated.
            path = self.installed(device)
            actual = Path(folder) / 'installed.apk'
            capture('adb', '-s', device, 'pull', path, actual)
            require(digest(actual) == expected, 'Installed APK digest mismatch')
        launch = self.shell(device, f'am start -W --user 0 -n {self.package}/{self.about["activity"]}', timeout=40)
        require('Status: ok' in launch, 'Launcher failed')
        more = self.extra.after(self, device, path, state, changed) if self.extra else None
        require(self.shell(device, f'pidof {self.package}').isdecimal(), 'App did not stay running')
        return 'APK and activity verified' + (f'; {more}' if more else '')


def main():
    project = Project(Path(__file__).resolve().parents[1])
    names = [*project.desktops, *project.phones, *(['site'] if project.site else [])]
    parser = argparse.ArgumentParser(prog='./dev.sh', description=f'Build {project.name}, or build it and put it on the chosen targets. '
                                     'What a person keeps there is never touched, and no permission is granted.')
    parser.add_argument('action', choices=['build', 'deploy'])
    parser.add_argument('targets', choices=names, nargs='+')
    parser.add_argument('--dry-run', action='store_true', help='build, look at the targets and change nothing on them')
    args = parser.parse_args()
    targets = set(args.targets)
    if 'site' in targets:
        # It goes to Cloudflare, and nothing else is built for it.
        require(targets == {'site'}, 'The site goes by itself: ./dev.sh deploy site')
        step = ['scripts/build-site.js'] if args.action == 'build' else ['site/kit/deploy.js', *(['--dry-run'] if args.dry_run else [])]
        return subprocess.run(['bun', *step], cwd=project.root).returncode
    mobile, devices = project.phones.keys() & targets, {}
    if mobile and args.action == 'deploy':
        try:
            devices = Phone(project).find(mobile)
        except (OSError, Failure, subprocess.SubprocessError):
            pass
    project.build(targets, devices)
    if args.action == 'build':
        return 0

    with tempfile.TemporaryDirectory() as folder, ThreadPoolExecutor(max_workers=4) as pool:
        payload = project.payload(Path(folder), args.dry_run) if project.desktops.keys() & targets else None

        def deploy(target):
            try:
                result = project.desktop(target, payload) if target in project.desktops else Phone(project).deploy(devices.get(target), args.dry_run)
                print(f'{target.upper()}: {result}', flush=True)
                return True
            except (Failure, OSError, subprocess.SubprocessError) as error:
                reason = str(error) if isinstance(error, Failure) else type(error).__name__
                print(f'{target.upper()}: {reason}; deployment incomplete', file=sys.stderr, flush=True)
                return False

        return int(not all(list(pool.map(deploy, dict.fromkeys(args.targets)))))


if __name__ == '__main__':
    try:
        if sys.argv[1:2] == ['--install']:
            print(Installer(json.loads(sys.argv[2])).install())
        else:
            sys.exit(main())
    except Failure as error:
        sys.exit(str(error))
    except (OSError, subprocess.SubprocessError) as error:
        why = f'{Path(str(error.cmd[0])).name} failed' if isinstance(error, subprocess.SubprocessError) else str(error)
        sys.exit(why)
