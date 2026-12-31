"""Drives the real UanOps window through Rune's test socket, on invented projects in a folder of its own."""
import json, os, re, shutil, signal, socket, stat, subprocess, time, urllib.request
from pathlib import Path

from registry import Registry

# On Windows itself, with projects in its own folders. `--windows` from inside WSL is something else.
HERE = os.name == 'nt'
if HERE:
    import win
    win.lines_as_they_are()

ROOT = Path(__file__).resolve().parents[2]
SYSTEM = '/mnt/c/Windows/System32'
NOWHERE = 'http://127.0.0.1:9/'  # Nothing listens there, so no test asks the internet for anything.


class Failed(Exception):
    pass


def free_port():
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        return s.getsockname()[1]


def web(port, path='/'):
    """What a server says, or None when none answers."""
    try:
        if HERE:
            # Windows tries for 2 s before it says that nothing listens. What does listen here answers at once.
            socket.create_connection(('127.0.0.1', port), timeout=.3).close()
        return urllib.request.urlopen(f'http://127.0.0.1:{port}{path}', timeout=2).read().decode()
    except OSError:
        return None


def alive(pid):
    return win.alive(pid) if HERE else os.path.exists(f'/proc/{pid}')


def kill(pid):
    """At once, without asking it."""
    try:
        os.kill(pid, signal.SIGTERM if HERE else signal.SIGKILL)
    except (ProcessLookupError, PermissionError) if HERE else ProcessLookupError:
        pass


def stand_in(path, code, exe=False):
    """In place of a program, written for `sh`. Windows runs it through the `sh` that comes with Git: from a .cmd, as npm makes them, or from an .exe."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(code)
    path.chmod(0o755)
    if not HERE or not code.startswith('#!'):
        return
    if exe:
        win.launcher(path)
    else:
        path.with_name(path.name + '.cmd').write_text(f'@"{shutil.which("node") if "env node" in code.split(chr(10))[0] else win.SH}" "%~dp0{path.name}" %*\n')


def hold(file):
    """Locks an open file until it is closed."""
    if HERE:
        import msvcrt
        msvcrt.locking(file.fileno(), msvcrt.LK_LOCK, 1)
    else:
        import fcntl
        fcntl.flock(file, fcntl.LOCK_EX)


def link(at, to):
    """A link to a folder, which any program follows."""
    win.junction(at, to) if HERE else at.symlink_to(to)


def remove(folder):
    """Git keeps its objects read-only, and Windows does not delete such files."""
    def again(do, path, _):
        os.chmod(path, stat.S_IWRITE)
        do(path)
    shutil.rmtree(folder, onerror=again) if HERE else shutil.rmtree(folder)


def windows_path(p):
    return subprocess.run(['wslpath', '-w', str(p)], capture_output=True, text=True, check=True).stdout.strip()


class Run:
    """One journey: its folder, screen, checks and everything it started."""

    def __init__(self, name, folder, out, binary, distro=None, windows=None):
        """With a distro, `binary` is the Windows program, its data are in the folder `windows`, and the projects are in this distro."""
        self.name, self.folder, self.out, self.binary = name, Path(folder), Path(out), binary
        self.home, self.data, self.work = (self.folder / n for n in ('home', 'data', 'work'))
        self.distro, self.at = distro, []
        if distro:
            self.data, self.at = Path(windows) / 'data', ['--host', f'wsl:{distro}']
        # Where the machine with the projects keeps logs and results.
        self.kept = self.home / '.local/share/uanops' if distro else self.data
        for d in (self.home, self.data, self.work, self.out):
            d.mkdir(parents=True)
        self.checks, self.warnings, self.ports, self.pictures = [], set(), [], 0
        self.app = self.screen = self.registry_ = None
        # Its own home folder too: no Git settings, npm settings or data of the person who runs this.
        tools = {str(Path(p).parent) for p in map(shutil.which, ('node', 'npm', 'git')) if p}
        path = ':'.join([*sorted(tools), '/usr/local/bin', '/usr/bin', '/bin'])
        if HERE:
            path = os.pathsep.join([*sorted(tools), rf'{os.environ["SystemRoot"]}\System32', os.environ['SystemRoot'], rf'{os.environ["SystemRoot"]}\System32\WindowsPowerShell\v1.0'])
        self.env = {
            'HOME': str(self.home), 'PATH': path, 'LANG': 'C.UTF-8', 'SHELL': '/bin/bash', 'UANOPS_DATA_DIR': str(self.data),
            'DBUS_SESSION_BUS_ADDRESS': 'unix:path=/nonexistent',  # No notifications on the desktop of whoever runs this.
            'UANOPS_RELEASES_URL': NOWHERE, 'npm_config_registry': NOWHERE, 'npm_config_update_notifier': 'false',
        }
        if HERE:
            keep = ('COREPACK_HOME', 'SystemRoot', 'SystemDrive', 'windir', 'ComSpec', 'PATHEXT', 'TEMP', 'TMP', 'ProgramData', 'ProgramFiles', 'ProgramFiles(x86)', 'ProgramW6432', 'NUMBER_OF_PROCESSORS', 'PROCESSOR_ARCHITECTURE', 'OS', 'USERNAME', 'USERDOMAIN')
            for n in ('Roaming', 'Local'):
                (self.home / 'AppData' / n).mkdir(parents=True)
            self.env |= {k: os.environ[k] for k in keep if k in os.environ} | {'USERPROFILE': str(self.home), 'APPDATA': str(self.home / 'AppData/Roaming'), 'LOCALAPPDATA': str(self.home / 'AppData/Local')}
            del self.env['SHELL'], self.env['DBUS_SESSION_BUS_ADDRESS'], self.env['LANG']
        if distro:
            # The helper in the distro gets the home folder of the test, so it never meets the real one.
            self.env |= {'UANOPS_WSL_HOME': str(self.home), 'WSLENV': 'UANOPS_DATA_DIR/p:UANOPS_WSL_HOME:UANOPS_RELEASES_URL:UANOPS_REGISTRY_URL:npm_config_registry:npm_config_update_notifier:npm_config_fetch_retries'}
        (self.home / '.profile').write_text(f'export PATH="{path}"\n')
        (self.home / '.gitconfig').write_text('[user]\n\tname = Test Person\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n' + '[core]\n\tautocrlf = true\n' * HERE)

    # Outside the app.

    def sh(self, *argv, cwd=None, ok=True):
        argv = [str(a) for a in argv]
        if HERE:
            # npm is a .cmd there, which is only found by its whole name.
            argv[0] = shutil.which(argv[0], path=self.env['PATH']) or argv[0]
        r = subprocess.run(argv, cwd=cwd, env=self.env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60, **({'creationflags': win.QUIET} if HERE else {}))
        if ok and r.returncode:
            raise Failed(f'{" ".join(map(str, argv))}: {r.stderr or r.stdout}')
        return r.stdout.strip()

    def opens(self):
        """In place of what opens a web page or a folder. What that is given last is written to the file this returns."""
        shown = self.home / 'shown'
        if HERE:
            # Windows finds its own before anything on the PATH, but looks in the folder of the running program first.
            # So this journey gets such a folder, with UanOps in it.
            bin, names = self.folder / 'program', ('rundll32', 'explorer')
            bin.mkdir()
            os.link(self.binary, bin / 'uanops.exe')
            self.binary = str(bin / 'uanops.exe')
        else:
            bin, names = self.home / 'bin', ('xdg-open', 'explorer.exe')
            self.env['PATH'] = f'{bin}{os.pathsep}{self.env["PATH"]}'
        for name in names:
            stand_in(bin / name, f'#!/bin/sh\nfor last; do :; done\nprintf \'%s\\n\' "$last" > "{shown.as_posix()}"\n', exe=True)
        return shown

    def slow_git(self):
        """While the returned file exists, Git does not answer, for 8 s at most: UanOps gives up after 10."""
        slow, bin = self.folder / 'slow', self.home / 'bin'
        bin.mkdir()
        stand_in(bin / 'git', f'#!/bin/sh\nn=0\nwhile [ -e "{slow.as_posix()}" ] && [ $n -lt 80 ]; do sleep 0.1; n=$((n + 1)); done\nexec "{Path(shutil.which("git")).as_posix()}" "$@"\n')
        self.env['PATH'] = f'{bin}{os.pathsep}{self.env["PATH"]}'
        (self.home / '.profile').write_text(f'export PATH="{self.env["PATH"]}"\n')
        return slow

    def git(self, folder, *argv, ok=True):
        return self.sh('git', *argv, cwd=folder, ok=ok)

    def project(self, name, port=None, server='server.js', commit=True):
        """A tiny server without packages. `/crash` ends it with code 3."""
        port = port or free_port()
        self.ports.append(port)
        d = self.work / name
        d.mkdir(parents=True)
        (d / 'package.json').write_text(json.dumps({'name': re.sub('[^a-z0-9]+', '-', name.lower()).strip('-'), 'private': True, 'scripts': {'dev': f'node {server}'}}, indent=2) + '\n')
        (d / server).write_text('''const http = require('http')
const port = process.env.PORT
if (process.env.STUBBORN || require('fs').existsSync('stubborn')) for (const s of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(s, () => console.log('ignoring', s))
http.createServer((q, r) => {
  console.log(q.method, q.url)
  r.end(`${require('path').basename(__dirname)} ${process.pid}`)
  if (q.url === '/crash') setTimeout(() => { console.error('the tide went out'); process.exit(3) }, 100)
}).listen(port, '127.0.0.1', () => console.log('ready on', port))
''')
        if commit:
            self.first(d)
        return d, port

    def first(self, d):
        self.git(d, 'init', '-q')
        self.git(d, 'add', '-A')
        self.git(d, 'commit', '-qm', 'First')
        if HERE:
            # As a clone has them: Git for Windows ends lines as Windows does, unless it is told otherwise.
            self.git(d, 'rm', '-rqf', '--cached', '.')
            self.git(d, 'reset', '-q', '--hard')

    def npm(self):
        """The registry with invented packages, instead of none at all. For everything that is started from now on."""
        self.registry_ = Registry()
        self.env |= {'npm_config_registry': self.registry_.url, 'UANOPS_REGISTRY_URL': self.registry_.url, 'npm_config_fetch_retries': '0'}
        return self.registry_

    def shop(self, name, lint=True):
        """A project with packages that are behind, and checks that write down each time they run."""
        d, port = self.project(name, commit=False)
        about = json.loads((d / 'package.json').read_text())
        about['scripts'] |= {'test': 'node --test check/test.js', 'build': 'node --test check/build.js'} | ({'lint': 'node --test check/lint.js'} if lint else {})
        (d / 'package.json').write_text(json.dumps(about, indent=2) + '\n')
        (d / 'server.js').write_text((d / 'server.js').read_text().replace('r.end(`', "r.end(`${require('gull').cry()}, "))
        (d / 'check').mkdir()
        for kind, code in (('test', "require('gull').cry()"), ('build', "require('kelp').grow()"), ('lint', "throw new Error('never tidy')")):
            (d / f'check/{kind}.js').write_text(f"require('fs').appendFileSync({json.dumps(str(self.folder / f'{name}.ran'))}, '{kind}\\n')\n{code}\n")
        (d / '.gitignore').write_text('node_modules\n')
        self.sh('npm', 'install', '--no-audit', '--no-fund', 'gull@1.0.0', 'kelp@1.0.0', cwd=d)
        self.first(d)
        self.add(d, port, '--trust')
        return d, port

    def uanops(self, *argv):
        return self.sh(self.binary, *argv, cwd=self.data.parent)

    def add(self, folder, port, *more):
        """Adds a project without the window, for journeys that are about something else."""
        self.uanops('projects', 'add', folder, '--port', port, *self.at, *more)

    def registry(self):
        return (self.saved('registry') or {'projects': []})['projects']

    def saved(self, what):
        """A file of UanOps. Windows refuses to open one while it is being replaced."""
        end = time.monotonic() + 2
        while True:
            try:
                return json.loads((self.data / f'{what}.json').read_text())
            except FileNotFoundError:
                return None
            except PermissionError:
                if not HERE or time.monotonic() > end:
                    raise
                time.sleep(.02)

    # Checks.

    def check(self, what, ok, more=''):
        self.checks.append((what, bool(ok), str(more)))
        print(f'  {"ok  " if ok else "FAIL"} {self.name}: {what}{f" ({str(more)[:400]})" if more and not ok else ""}', flush=True)
        if not ok and self.app:
            self.app.picture('failed')

    def until(self, what, ask, seconds=20):
        """Waits for a result, never for a time. The journey cannot go on without it."""
        end = time.monotonic() + seconds
        while True:
            got = ask()
            if got or time.monotonic() > end:
                break
            time.sleep(.1)
        self.check(what, got, f'not within {seconds} s')
        if not got:
            raise Failed(what)
        return got

    # Beginning and end.

    def open(self):
        if not self.screen and not self.distro and not HERE:
            self.show()
        self.app = App(self)
        return self.app

    def show(self):
        """A virtual screen. `Xvfb -displayfd` would find a number itself, but never ends in WSL, where the folder of the sockets is read-only."""
        def answers(n):
            for place in (f'/tmp/.X11-unix/X{n}', f'\0/tmp/.X11-unix/X{n}'):
                with socket.socket(socket.AF_UNIX) as s:
                    try:
                        s.connect(place)
                        return True
                    except OSError:
                        pass
        # Journeys run side by side, so each begins looking somewhere else.
        for n in range(100 + os.getpid() % 400 * 10, 5000):
            if answers(n):
                continue
            with open(self.out / 'screen.log', 'w') as log:
                screen = subprocess.Popen(['Xvfb', f':{n}', '-screen', '0', '1600x1000x24', '-nolisten', 'tcp'], stdout=log, stderr=log)
            end = time.monotonic() + 10
            while time.monotonic() < end and screen.poll() is None:
                if answers(n):
                    self.screen, self.env['DISPLAY'] = screen, f':{n}'
                    return
                time.sleep(.05)
            if screen.poll() is None:
                screen.kill()
                screen.wait()
                break
        raise Failed('no virtual screen: ' + (self.out / 'screen.log').read_text()[-400:])

    def left(self):
        """Processes that this journey started, directly or through UanOps."""
        if HERE:
            mine, found = f'{self.folder}\\'.lower(), {}
            for pid in win.pids():
                if pid != os.getpid() and (p := win.about(pid)) and ((p[0].rstrip('\\') + '\\').lower().startswith(mine) or f'UANOPS_DATA_DIR={self.data}' in p[2] or f'USERPROFILE={self.home}' in p[2]):
                    found[pid] = p[1][:200]
            return found
        mine, found = f'{self.folder}/'.encode(), {}  # not that of a journey whose name goes on
        for p in Path('/proc').glob('[0-9]*'):
            try:
                if p.stat().st_uid == os.getuid() and (any(x in (b'UANOPS_DATA_DIR=' + str(self.data).encode(), b'HOME=' + str(self.home).encode()) for x in (p / 'environ').read_bytes().split(b'\0')) or (os.readlink(p / 'cwd') + '/').encode().startswith(mine)):
                    found[int(p.name)] = (p / 'cmdline').read_bytes().replace(b'\0', b' ').decode()[:120]
            except OSError:
                pass
        return found

    def end(self):
        if self.app and self.app.alive():
            try:
                self.app.close()
            except (Failed, OSError, ValueError) as e:
                self.check('the window closes', False, e)
                self.app.kill()
        self.app = None
        if self.registry_:
            self.registry_.close()
        # The helper that keeps WSL awake looks every 10 s whether it is still needed.
        for _ in range(250 if self.distro else 30):
            left = self.left()
            if not left:
                break
            time.sleep(.1)
        self.check('no process is left', not left, left)
        for pid in left:
            kill(pid)
        self.check('no port is left open', not [p for p in self.ports if web(p) is not None])
        text = ''.join(f.read_text(errors='replace') for f in sorted(self.out.glob('app-*.log')))
        self.check('nothing panicked', 'panicked at' not in text)
        squeezed = sorted(set(re.findall(r'\(\.scroll at ([^)]*)\) is 0 pt tall', text)))
        self.check('no list is squeezed to nothing', not squeezed, squeezed)
        self.check('nothing is laid out past its edge', not self.warnings, '; '.join(sorted(self.warnings)))
        if self.screen:
            self.screen.terminate()
            self.screen.wait()


class Both:
    """The two ends of a process as one file."""
    def __init__(self, p):
        self.write, self.flush, self.readline = p.stdin.write, p.stdin.flush, p.stdout.readline
        self.close = lambda: (p.stdin.close(), p.stdout.close())


class App:
    """The open window."""
    count = 0

    def __init__(self, run, size=(1200, 860)):
        self.run, self.n = run, 0
        App.count += 1
        if run.distro:
            return self.open_windows(size)
        if HERE:
            return self.open_here(size)
        sock = run.folder / f'{App.count}.sock'
        self.log = open(run.out / f'app-{App.count}.log', 'w')
        self.p = subprocess.Popen([run.binary, '--inspect-socket', str(sock)], env=run.env, cwd=run.folder, stdout=self.log, stderr=self.log)
        end = time.monotonic() + 30
        while True:
            self.c = socket.socket(socket.AF_UNIX)
            try:
                self.c.connect(str(sock))
                break
            except OSError:
                self.c.close()
                if self.p.poll() is not None or time.monotonic() > end:
                    self.kill()
                    raise Failed('UanOps did not open: ' + Path(self.log.name).read_text()[-600:])
                time.sleep(.05)
        self.c.settimeout(40)
        self.f = self.c.makefile('rw')
        self.do('window.resize', width=size[0], height=size[1])

    def open_windows(self, size):
        """The Windows program, on the desktop of whoever runs this. Its test pipe is reached through PowerShell."""
        run, name = self.run, f'{Path(self.run.binary).stem}-{App.count}'
        self.log = open(run.out / f'app-{App.count}.log', 'w')
        self.p = subprocess.Popen([run.binary, '--inspect-socket', rf'\\.\pipe\{name}'], env=run.env, cwd=run.data.parent, stdin=subprocess.DEVNULL, stdout=self.log, stderr=self.log)
        self.c = subprocess.Popen([f'{SYSTEM}/WindowsPowerShell/v1.0/powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', windows_path(Path(run.binary).parent / 'pipe.ps1'), name],
                                  cwd=run.data.parent, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.log, text=True, encoding='utf-8')
        self.f = Both(self.c)
        try:
            self.do('window.resize', width=size[0], height=size[1])
        except (Failed, OSError) as e:
            self.kill()
            raise Failed(f'UanOps did not open: {e} ' + Path(self.log.name).read_text(errors='replace')[-600:])

    def open_here(self, size):
        """On the desktop of whoever is signed in."""
        run, name = self.run, rf'\\.\pipe\uanops-e2e-{os.getpid()}-{App.count}'
        self.log = open(run.out / f'app-{App.count}.log', 'w')
        self.p = subprocess.Popen([run.binary, '--inspect-socket', name], env=run.env, cwd=run.folder, stdin=subprocess.DEVNULL, stdout=self.log, stderr=self.log)
        end = time.monotonic() + 30
        while True:
            try:
                self.c = self.f = win.Pipe(name, self.p)
                break
            except OSError:
                if self.p.poll() is not None or time.monotonic() > end:
                    self.p.kill()
                    self.log.close()
                    raise Failed('UanOps did not open: ' + Path(self.log.name).read_text(errors='replace')[-600:])
                time.sleep(.05)
        self.do('window.resize', width=size[0], height=size[1])

    def do(self, method, **params):
        self.n += 1
        self.f.write(json.dumps({'jsonrpc': '2.0', 'id': self.n, 'method': method, 'params': params}) + '\n')
        self.f.flush()
        while True:
            line = self.f.readline()
            if not line:
                raise Failed(f'UanOps went away during {method}')
            r = json.loads(line)
            if r.get('id') == self.n:
                if 'error' in r:
                    # The answer to input comes with the next picture. A window that is not in front draws none for what changes nothing
                    # to see there, as when an empty field gets the focus or Ctrl A: the input arrived, and the window waits for nothing more.
                    if HERE and method == 'input' and r['error'].get('code') == -32004 and (r['error'].get('data') or {}).get('idle') is True:
                        return {}
                    raise Failed(f"{method} {params}: {r['error']}")
                return r['result']

    def alive(self):
        return self.p.poll() is None

    def all(self):
        t = self.do('tree')['tree']
        # The place, without how far it is off, so one fault is told once.
        self.warned = t.get('warnings', [])
        self.run.warnings |= {re.sub(r' [\d.]+pt', '', w) for w in self.warned}
        return t['elements']

    def texts(self):
        return [e['text'] for e in self.all() if e.get('text')]

    def shows(self, text):
        return any(text in t for t in self.texts())

    def has(self, key):
        return any(e.get('key') == key for e in self.all())

    def can(self, key):
        return any(e.get('key') == key and not e.get('disabled') for e in self.all())

    def named(self, start):
        """The names of everything whose key begins like this, from one look: a list can change between two."""
        todo, out = [self.do('tree')['tree']['accessibility']], {}
        while todo:
            n = todo.pop()
            if (n.get('key') or '').startswith(start):
                out[n['key']] = n.get('name') or ''
            todo += n.get('children', [])
        return out

    def ticked(self, key):
        """The name of what can be ticked and whether it is, as a screen reader is told."""
        todo = [self.do('tree')['tree']['accessibility']]
        while todo:
            n = todo.pop()
            if n.get('key') == key:
                return n.get('name'), 'checked' in n.get('states', [])
            todo += n.get('children', [])
        raise Failed(f'there is no {key}')

    # Like a person: wait until it is there, then use it.

    def see(self, text, seconds=20):
        self.run.until(f'shows "{text}"', lambda: self.shows(text), seconds)

    def tap(self, key, seconds=20):
        end, was, since = time.monotonic() + seconds, None, 0
        # Without a graphics card, as on a test VM, a picture can take longer than one look at it.
        rest = .3 if HERE else 0
        while True:
            # Buttons slide to their place when a page opens. A press on the way there can hit the one beside it.
            # A grey button is there, but not to be pressed yet.
            # A window behind another draws few pictures, so one that slides can be at the same place at two looks: Rune says that it moves.
            now = [e['rect'] for e in self.all() if e.get('key') == key and not e.get('disabled') and not e.get('moving')]
            if now != was:
                since = time.monotonic()
            if now and now == was and time.monotonic() - since >= rest:
                try:
                    return self.do('input', type='tap', key=key)
                except Failed as e:
                    if 'scroll it into view' in str(e):
                        try:
                            self.do('action', action='scrollIntoView', key=key, revision=self.do('tree')['revision'])
                        except Failed as busy:
                            # The window changed between the two questions: look again, as for a button that moves.
                            if 'stale tree revision' not in str(busy):
                                raise
                    elif 'no element with key' not in str(e):
                        raise
            was = now
            if time.monotonic() > end:
                self.picture('failed')
                raise Failed(f'there is no {key} to press')
            time.sleep(.05)

    def place(self, key):
        return next((tuple(map(round, e['rect'].values() if isinstance(e['rect'], dict) else e['rect'])) for e in self.all() if e.get('key') == key), None)

    def still(self, key):
        """Where it is once it no longer moves."""
        end, was = time.monotonic() + 5, None
        while (now := self.place(key)) is None or now != was:
            if time.monotonic() > end:
                raise Failed(f'{key} does not stop moving')
            was = now
            time.sleep(.05)
        return now

    def type(self, text):
        self.do('input', type='type', text=text)

    def press(self, name, **with_):
        self.do('input', events=[{'t': 0, 'type': 'key', 'name': name, **with_}])

    def find(self, name):
        """Opens a project with Ctrl K."""
        self.press('k', cmd=True)
        self.run.until('Ctrl K opens the search', lambda: self.has('finder'))
        self.type(name)
        self.run.until(f'the search finds {name}', lambda: self.has('found-0') and self.shows(name))
        self.press('Enter')
        self.run.until(f'the page of {name} opens', lambda: self.has('tab-0'))

    def picture(self, name):
        self.run.pictures += 1
        # Rune only writes below the folder it was started in, or the one for temporary files.
        made = (self.run.data.parent if self.run.distro else self.run.folder) / f'{self.run.pictures:02}-{name}.png'
        try:
            self.do('snap', path=windows_path(made) if self.run.distro else str(made))
            shutil.move(made, self.run.out)
        except (Failed, OSError, ValueError) as e:
            print(f'       {self.run.name}: no picture of {name}: {e}', flush=True)

    def close(self):
        """As with the X of the window. Servers go on."""
        try:
            self.do('quit', confirm=True)
        except Failed as e:
            if 'went away' not in str(e):
                raise
        self.ended()

    def ended(self):
        try:
            code = self.p.wait(15)
        except subprocess.TimeoutExpired:
            raise Failed('UanOps did not close within 15 s')
        self.f.close(), self.c.close() if not self.run.distro else self.c.wait(15), self.log.close()
        if code:
            raise Failed(f'UanOps ended with code {code}')

    def kill(self):
        """As when the computer has had enough of it."""
        if self.run.distro:
            # Ending the Linux side of a Windows program leaves the program open. No other has this name.
            subprocess.run([f'{SYSTEM}/taskkill.exe', '/F', '/IM', Path(self.run.binary).name], capture_output=True, cwd=self.run.data.parent, timeout=30)
            self.p.wait(15)
            self.c.kill()
            self.c.wait()
        else:
            self.p.kill()
            self.p.wait()
            self.c.close()
        self.log.close()
