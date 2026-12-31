"""What a person does with UanOps. Each journey checks the result outside the window too: files, Git, ports, processes."""
import datetime, hashlib, json, os, shutil, subprocess, tarfile, time, zipfile
from urllib.parse import unquote

from registry import TRIED
from ui import HERE, Failed, alive, free_port, hold, kill, link, stand_in, web, windows_path


def contents(folder):
    return {p.relative_to(folder).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(folder.rglob('*')) if p.is_file()}


def pid_of(said):
    return said and int(said.split()[-1])


def first_start(r):
    """An empty UanOps, a folder of projects, and one that should not be trusted."""
    plain, _ = r.project('tidepool')
    r.project('Café du port')
    mark = r.folder / 'it-ran'
    # These leave a mark as soon as anything of theirs runs.
    theirs, _ = r.project('driftwood', commit=False)
    tools = theirs / 'node_modules/.bin'
    tools.mkdir(parents=True)
    for tool in ('tsc', 'eslint', 'biome', 'next', 'npm', 'node', 'git'):
        stand_in(tools / tool, f'#!/bin/sh\necho {tool} >> "{mark}"\n')
    odd, _ = r.project('undertow')
    (odd / '.gitattributes').write_text('* filter=sneaky\n')
    r.git(odd, 'config', 'filter.sneaky.clean', f'sh -c "echo filter >> {mark}; cat"')
    (odd / 'server.js').write_text((odd / 'server.js').read_text() + '// changed\n')
    broken = r.work / 'broken'
    broken.mkdir()
    (broken / 'package.json').write_text('{ "name": ')
    before = contents(r.work)

    a = r.open()
    a.see('Add your projects')
    if r.distro:
        a.tap(f'at-{r.distro}')
    a.see('Node.js')
    r.until('finds Node.js and Git', lambda: a.has('program-0-Git') and not a.shows('Not installed') and not a.shows('Looking for'))
    a.picture('empty')
    a.tap('path')
    a.type(str(r.work))
    a.tap('find-projects')
    a.see('4 projects found')
    a.see('broken')
    a.picture('found')
    ticks = {}
    for n in range(4):
        label, on = a.ticked(f'project-{n}')
        ticks[label] = on
    r.check('only projects that bring nothing along are ticked', sorted(k for k, on in ticks.items() if on) == ['Add cafe-du-port', 'Add tidepool'] or
            sorted(k for k, on in ticks.items() if on) == ['Add caf-du-port', 'Add tidepool'], ticks)
    a.do('window.resize', width=997, height=687)
    r.until('the found projects and all of the text fit a small screen', lambda: not a.has('check-needs') and not any(e.get('textCut') for e in a.all() if 'npm registry' in e.get('text', '')))
    a.tap('save-all')
    r.until('both are in the list', lambda: len(r.registry()) == 2)
    r.check('and only those', {p['path'] for p in r.registry()} == {str(plain), str(r.work / 'Café du port')}, r.registry())
    a.see('tidepool')
    a.picture('added')

    def look_at(folder):
        a.tap('nav-1')
        a.tap('add-project')
        if r.distro:
            a.tap(f'at-{r.distro}')
        a.tap('path')
        a.type(str(folder))
        a.tap('find-projects')
        r.until('reads the folder', lambda: a.has('save'))

    for folder, question, refusal, tick in ((theirs, 'already has its packages', 'Say first that you installed', 'trust-packages'), (odd, 'starts programs of its own', 'Say that you trust', 'trust-folder')):
        look_at(folder)
        a.see(question)
        a.tap('save')
        place = a.place('save')
        a.see(refusal)
        r.check('the button stays where it is', a.still('save') == place)
        a.picture(f'asks-{folder.name}')
        r.check(f'{folder.name} is not added without an answer', len(r.registry()) == 2)
        a.tap('cancel')
    r.check('nothing of the untrusted projects ran', not mark.exists(), mark.exists() and mark.read_text())
    r.check('looking and adding changed no file', contents(r.work) == before)

    look_at(theirs)
    a.tap('trust-packages')
    a.tap('save')
    r.until('it is added after the answer', lambda: str(theirs) in {p['path'] for p in r.registry()})


def run(r):
    """Start, visit, output, restart, stop; a server that will not stop; a port in use."""
    slow = r.slow_git()
    d, port = r.project('tidepool')
    r.add(d, port)
    stubborn, port2 = r.project('barnacle')
    (stubborn / 'stubborn').touch()
    r.add(stubborn, port2)
    a = r.open()
    a.find('tidepool')
    a.see(f'Stopped, uses port {port}')
    # Its text changes while UanOps looks. That once pushed it to the next line and back.
    # Git waits until that text was seen: the answer to a press can take longer than a whole look.
    places = set()
    for width in (900, 960, 1000, 1040, 1080, 1120, 1200, 1440):
        a.do('window.resize', width=width, height=860)
        for tab in (0, 2, 3):
            a.tap(f'tab-{tab}')
            slow.touch()
            a.tap('refresh')
            r.until('looks again', lambda: a.shows('Checking'), 5)
            places.add((width, a.still('refresh')))
            slow.unlink()
            r.until('is done looking', lambda: a.shows('Refresh'), 10)
            places.add((width, a.still('refresh')))
            if tab == 3 and width in (900, 1040):
                a.picture(f'wide-{width}')
    r.check('Refresh stays where it is, on every tab', len(places) == 8, sorted(places))
    # All buttons keep their place, whatever the project is doing and on every tab. What cannot be used is grey.
    top = ('start', 'stop', 'restart', 'production', 'run-cve-lite', 'scan-one', 'refresh', 'in-browser', 'in-editor')
    usable = lambda: {k for k in top[:4] if a.can(k)}
    def where(wide):
        e = {e['key']: tuple(map(round, e['rect'].values() if isinstance(e['rect'], dict) else e['rect'])) for e in a.all() if e.get('key') in top}
        seen.setdefault(wide, set()).add(tuple(e.get(k) for k in top))
    seen = {}
    # In a small window they go on to the next line, and what is below in the sidebar stays in view.
    for size in ((760, 560), (640, 480)):
        a.do('window.resize', width=size[0], height=size[1])
        for tab in (0, 2, 4):
            a.tap(f'tab-{tab}')
            a.still('refresh')
            where(size[0])
        out = {}
        for e in a.all():
            if e.get('key') in (*top, 'in-terminal', 'in-files', 'tab-0', 'tab-1', 'tab-2', 'tab-3', 'tab-6', 'tab-4', 'nav-8', 'nav-9', 'tooltips', 'theme'):
                x, y, w, h = e['rect'].values() if isinstance(e['rect'], dict) else e['rect']
                out[e['key']] = x >= 0 and y >= 0 and x + w <= size[0] and y + h <= size[1]
        r.check(f'every button of a project is in view at {size[0]} by {size[1]}', len(out) == len(top) + 12 and all(out.values()), {k: v for k, v in out.items() if not v} or len(out))
        a.picture(f'small-{size[0]}')
    r.check('stopped, only Start can be used', usable() == {'start'}, usable())
    for width in (900, 1440, 1200):
        a.do('window.resize', width=width, height=860)
        for tab in (0, 1, 2, 3, 6, 4):
            a.tap(f'tab-{tab}')
            a.still('refresh')
            where(width)
    a.tap('tab-0')
    a.tap('start')
    until = time.monotonic() + 30
    while not a.shows(f'Running on port {port}') and time.monotonic() < until:
        where(1200)
    r.check('running, only Stop and Restart can', usable() == {'stop', 'restart'}, usable())
    a.tap('stop')
    while not a.shows(f'Stopped, uses port {port}') and time.monotonic() < until:
        where(1200)
    where(1200)
    r.check('no button moves, on any tab and whatever the project does', all(len(v) == 1 and None not in next(iter(v)) for v in seen.values()), seen)
    a.tap('start')
    first = r.until('the server answers', lambda: web(port))
    a.see(f'Running on port {port}')
    a.picture('running')
    a.tap('tab-1')
    a.see(f'ready on {port}')
    web(port, '/a-visit')
    a.see('GET /a-visit')
    a.picture('output')
    a.tap('restart')
    r.until('restart gives a new server', lambda: web(port) not in (None, first))
    r.until('the old one is gone', lambda: not alive(pid_of(first)))
    a.see(f'Running on port {port}')
    a.tap('stop')
    r.until('stop ends it', lambda: web(port) is None)
    a.see(f'Stopped, uses port {port}')

    a.find('barnacle')
    a.tap('start')
    said = r.until('the stubborn server answers', lambda: web(port2))
    a.see(f'Running on port {port2}')
    a.tap('stop')
    r.until('it ends although it ignores the request', lambda: not alive(pid_of(said)))
    a.see(f'Stopped, uses port {port2}')
    r.check('it was asked first', f'ignoring {"SIGINT" if HERE else "SIGTERM"}' in (r.kept / 'logs/barnacle.log').read_text())

    import socket
    with socket.create_server(('127.0.0.1', port)):
        a.find('tidepool')
        a.tap('refresh')
        a.see(f'Port {port} is in use, but UanOps did not start it')
        r.check('no start button while the port is in use', a.has('start') and not a.can('start') and not a.can('stop'))
        a.picture('port-in-use')
    a.tap('refresh')
    a.see(f'Stopped, uses port {port}')
    # Taken between the last look and the press.
    with socket.create_server(('127.0.0.1', port)):
        a.tap('start')
        a.see(f'port {port} is already in use')
        a.picture('port-taken')


def crash(r):
    """The server dies by itself, first with a reason, then without."""
    d, port = r.project('tidepool')
    r.add(d, port)
    a = r.open()
    a.find('tidepool')
    a.tap('start')
    r.until('the server answers', lambda: web(port))
    a.see(f'Running on port {port}')
    web(port, '/crash')
    a.see('ended by itself with code 3')
    a.picture('crashed')
    a.tap('tab-1')
    a.see('the tide went out')
    a.picture('reason')
    a.tap('nav-0')
    a.see('Crashed')
    a.picture('dashboard')
    a.tap('nav-8')
    r.until('the notifications tell of it', lambda: a.shows('tidepool') and a.shows('code 3'))
    a.picture('notifications')
    a.find('tidepool')
    a.tap('start')
    said = r.until('it starts again', lambda: web(port))
    a.see(f'Running on port {port}')
    kill(pid_of(said))
    a.see('ended by itself')
    r.check('it is not started again unasked', web(port) is None)
    r.until('it can be dismissed', lambda: a.has('dismiss-crash'))
    a.picture('dismiss')
    a.tap('dismiss-crash')
    a.see(f'Stopped, uses port {port}')
    r.check('it can be dismissed without starting it', not a.shows('ended by itself') and web(port) is None)


def fresh_clone(r):
    """A project whose packages are not installed yet: starting it offers to install them, and so does its Packages tab."""
    r.npm()
    d, port = r.shop('tidepool')
    # It needs one as soon as it starts, after longer than UanOps waits for a command that is missing.
    code = (d / 'server.js').read_text()
    (d / 'server.js').write_text("setTimeout(() => {\nrequire('gull')\n" + code + '}, 1500)\n')
    r.git(d, 'commit', '-qam', 'Need it at once')
    lock = (d / 'package-lock.json').read_bytes()
    shutil.rmtree(d / 'node_modules')
    r.uanops('patches', 'scan', 'tidepool')
    a = r.open()
    a.find('tidepool')
    a.tap('start')
    a.see('its packages are not installed on this computer yet', 30)
    r.check('that is not called a crash', not a.shows('ended by itself'))
    r.check('nothing is installed unasked', not (d / 'node_modules').exists())
    a.picture('not-started')
    a.tap('tab-3')
    a.see('Packages are not installed')
    a.see('Install packages')
    a.picture('packages')
    a.tap('install-start')
    r.until('it installs them and starts', lambda: web(port), 90)
    r.check('they are there', installed(d, 'gull') == '1.0.0')
    r.check('the lockfile is as it was', (d / 'package-lock.json').read_bytes() == lock)
    r.until('the panel is gone', lambda: not a.shows('Packages are not installed'))
    a.tap('tab-0')
    a.see(f'Running on port {port}')
    a.picture('running')
    a.tap('stop')
    a.see(f'Stopped, uses port {port}')


def reopen(r):
    """Servers outlive the window, whether it is closed or killed."""
    d, port = r.project('tidepool')
    r.add(d, port)
    a = r.open()
    a.find('tidepool')
    a.tap('start')
    said = r.until('the server answers', lambda: web(port))
    a.see(f'Running on port {port}')
    a.close()
    r.check('the server goes on after closing', web(port) == said)
    web(port, '/while-closed')

    a = r.open()
    a.find('tidepool')
    a.see(f'Running on port {port}')
    a.tap('tab-1')
    a.see('GET /while-closed')
    a.picture('reopened')
    a.kill()
    r.check('the server goes on after UanOps is killed', web(port) == said)

    a = r.open()
    a.find('tidepool')
    a.see(f'Running on port {port}')
    a.tap('stop')
    r.until('a later window can stop it', lambda: web(port) is None)
    a.see(f'Stopped, uses port {port}')
    a.tap('start')
    r.until('and start it', lambda: web(port))
    a.see(f'Running on port {port}')
    a.close()
    web(port, '/crash')
    r.until('it crashes while UanOps is closed', lambda: web(port) is None)
    a = r.open()
    a.find('tidepool')
    a.see('ended by itself')
    a.picture('crashed-while-closed')


FAKE_GITLEAKS = r"""#!/bin/sh
[ "$1" = version ] && { echo 8.30.1; exit; }
n=0; out=
for c in $(git log --format=%H HEAD --not --remotes=origin); do
  n=$((n+1)); git show "$c" | grep -q '^+.*hunter' && out="$out,{\"RuleID\":\"generic-password\",\"File\":\"key.txt\",\"StartLine\":1,\"Commit\":\"$c\",\"Fingerprint\":\"$c\"}"
done
echo "1:00AM INF $n commits scanned." >&2
echo "[${out#,}]"
[ -z "$out" ] || exit 7
"""


def fake_gitleaks(r):
    place = r.kept / 'tools/gitleaks'
    stand_in(place / '8.30.1/gitleaks', FAKE_GITLEAKS, exe=True)
    (place / 'current').write_text('8.30.1')


def blocked(r):
    """With "Never push with a finding", an update committed by command is not pushed along with a secret."""
    r.npm()
    d, port = r.shop('tidepool')
    remote = r.folder / 'remote.git'
    r.sh('git', 'init', '-q', '--bare', remote)
    r.git(d, 'remote', 'add', 'origin', remote)
    r.git(d, 'push', '-qu', 'origin', 'main')
    at, head = (lambda: r.git(remote, 'rev-parse', 'main')), (lambda: r.git(d, 'rev-parse', 'HEAD'))
    fake_gitleaks(r)
    for name in ('gitleaks', 'gitleaks-block'):
        r.uanops('settings', 'set', name, 'on')
    listed = {l.split()[0]: l.split()[1] for l in r.uanops('settings', 'list').splitlines() if l.startswith('gitleaks')}
    r.check('both are on', (listed['gitleaks'], listed['gitleaks-block']) == ('on', 'on'), listed)
    (d / 'key.txt').write_text('hunter2-is-the-password\n')
    r.git(d, 'add', '-A')
    r.git(d, 'commit', '-qm', 'Key')
    r.uanops('patches', 'scan', 'tidepool')
    r.uanops('patches', 'apply', 'tidepool', 'gull')
    before, mine = at(), head()
    push = lambda: subprocess.run([r.binary, 'patches', 'commit-all', 'tidepool', '--push', '--yes'], env=r.env, cwd=r.data.parent, capture_output=True, text=True, timeout=90)
    p = push()
    said = p.stdout + p.stderr
    r.check('the command fails and says why', p.returncode != 0 and 'key.txt:1' in said, said)
    r.check('without the secret', 'hunter2' not in said, said)
    r.check('the update is committed', head() != mine and r.git(d, 'status', '--porcelain') == '')
    r.check('and nothing is pushed', at() == before)

    a = r.open()
    a.find('tidepool')
    a.tap('tab-2')
    a.see('2 commits to push')
    a.tap('push')
    a.see('there is no Push anyway')
    r.check('nor from the window', at() == before and not a.has('leaks-push'))
    # Out of the commit itself, and the push goes through.
    r.git(d, 'reset', '-q', '--soft', 'origin/main')
    (d / 'key.txt').unlink()
    r.git(d, 'add', '-A')
    r.git(d, 'commit', '-qm', 'Without it')
    # The window looks every half minute, and may have looked between the two commands, when there was nothing to push.
    a.tap('refresh')
    a.see('1 commit to push')
    a.tap('push')
    r.until('a clean commit is pushed', lambda: at() == head())


def leaks(r, a, d, at):
    """A secret in a commit holds the push until it is let through on purpose."""
    fake_gitleaks(r)
    a.tap('nav-7')
    a.tap('gitleaks')
    r.until('Gitleaks is on', lambda: a.ticked('gitleaks')[1])
    (d / 'key.txt').write_text('hunter2-is-the-password\n')
    r.git(d, 'add', '-A')
    r.git(d, 'commit', '-qm', 'Key')
    a.find('tidepool')
    a.tap('tab-2')
    a.tap('refresh')
    a.see('1 commit to push')
    before = at()
    a.tap('push')
    a.see('Gitleaks found 1 possible secret')
    a.see('key.txt:1')
    a.picture('leaks')
    r.check('nothing is pushed', at() == before)
    r.check('the secret itself is not shown', not any('hunter2' in str(e) for e in a.all()))

    # With no way past it.
    a.tap('leaks-again')
    a.tap('nav-7')
    a.tap('block')
    r.until('nothing may pass now', lambda: a.ticked('block')[1])
    a.find('tidepool')
    a.tap('tab-2')
    a.see('there is no Push anyway')
    r.check('it is not offered', not a.has('leaks-push') and a.has('cp-leak-ids'))
    a.picture('leaks-block')
    a.tap('push')
    a.see('Gitleaks found 1 possible secret')
    r.check('a push is held still', at() == before)
    a.tap('leaks-settings')
    a.tap('block')
    r.until('it is off again', lambda: not a.ticked('block')[1])
    a.find('tidepool')
    a.tap('tab-2')
    a.tap('leaks-push')
    a.see('Really push them?')
    r.check('it asks once more', at() == before)
    a.tap('leaks-push')
    r.until('what was let through is pushed', lambda: at() == r.git(d, 'rev-parse', 'HEAD'))
    r.until('the finds are gone', lambda: not a.has('leaks-push'))
    r.check('the activity does not name it', 'hunter2' not in ''.join(f.read_text(errors='replace') for f in r.data.rglob('*') if f.is_file() and f.suffix in ('.json', '.jsonl', '.log')))


def git(r):
    """Choose files, own message, a hook that refuses, no branch, push and a push that is refused."""
    d, port = r.project('tidepool')
    (d / 'old.txt').write_text('old\n')
    r.git(d, 'add', '-A')
    r.git(d, 'commit', '-qm', 'Second')
    remote = r.folder / 'remote.git'
    r.sh('git', 'init', '-q', '--bare', remote)
    r.git(d, 'remote', 'add', 'origin', remote)
    r.git(d, 'push', '-qu', 'origin', 'main')
    (d / 'server.js').write_text((d / 'server.js').read_text() + '// tide\n')
    (d / 'notes é.txt').write_text('one\n')
    (d / 'old.txt').unlink()
    head = lambda: r.git(d, 'rev-parse', 'HEAD')
    files = lambda: sorted(r.git(d, '-c', 'core.quotePath=false', 'show', '--name-only', '--format=', 'HEAD').split('\n'))
    dirty = lambda: r.git(d, '-c', 'core.quotePath=false', 'status', '--porcelain')
    r.add(d, port)

    a = r.open()
    a.find('tidepool')
    a.tap('tab-2')
    a.see('Commit 3 files')
    names = {a.ticked(f'file-tick-{n}')[0]: f'file-tick-{n}' for n in range(3)}
    r.check('lists the three files', sorted(names) == ['Commit notes é.txt', 'Commit old.txt', 'Commit server.js'], names)
    a.tap(names['Commit notes é.txt'])
    a.see('Commit 2 files')
    a.picture('chosen')
    before = head()
    a.tap('commit')
    r.until('makes the commit', lambda: head() != before)
    r.check('with the message it proposed', r.git(d, 'show', '-s', '--format=%s') == 'Update old.txt and server.js')
    r.check('with only the ticked files', files() == ['old.txt', 'server.js'], files())
    r.check('and leaves the other', dirty() == '?? "notes é.txt"', dirty())
    r.until('the other stays unticked', lambda: a.has('file-tick-0') and not a.has('file-tick-1') and not a.ticked('file-tick-0')[1])

    # A hook that refuses.
    hook = d / '.git/hooks/pre-commit'
    hook.write_text('#!/bin/sh\necho "No commits at high tide" >&2\nexit 1\n')
    hook.chmod(0o755)
    before = head()
    a.tap('file-tick-0')
    a.tap('message')
    a.type('Notes on the tide')
    a.tap('commit')
    a.see('No commits at high tide')
    a.picture('hook')
    r.check('a hook that refuses is obeyed', head() == before and (d / 'notes é.txt').read_text() == 'one\n')
    r.check('my message is still there', any(e.get('key') == 'message' and 'Notes on the tide' in str(e) for e in a.all()))
    hook.unlink()
    a.tap('commit')
    r.until('it goes through once the hook allows it', lambda: head() != before)
    r.check('with my message', r.git(d, 'show', '-s', '--format=%s') == 'Notes on the tide')
    a.see('Everything is committed')

    # No branch.
    r.git(d, 'checkout', '-q', '--detach')
    (d / 'server.js').write_text((d / 'server.js').read_text() + '// ebb\n')
    before = head()
    a.tap('refresh')
    a.see('Commit 1 file')
    a.tap('commit')
    a.see('no branch is checked out')
    a.picture('no-branch')
    r.check('no commit is made that a switch would lose', head() == before)
    r.git(d, 'checkout', '-q', 'main')
    r.git(d, 'checkout', '-q', '--', '.')

    # Push.
    a.tap('refresh')
    a.see('2 commits to push')
    # A backup suggests it too, and leads there.
    a.tap('tab-0')
    a.tap('back-up')
    a.see('Push them first')
    r.check('a backup can go on without a push', a.can('backup-go'))
    a.picture('push-first')
    a.tap('backup-push')
    a.tap('push')
    at = lambda: r.git(remote, 'rev-parse', 'main')
    r.until('the remote has the commits', lambda: at() == head())
    a.see('Nothing to push')
    a.tap('tab-0')
    a.see('All commits are pushed')
    r.check('after that a backup no longer suggests it', a.can('backup-go') and not a.has('backup-push'))
    a.tap('backup-cancel')
    a.tap('tab-2')

    # Gitleaks holds a push back. One that takes "hunter" for a secret stands in for it, so nothing is downloaded.
    leaks(r, a, d, at)

    other = r.folder / 'other'
    r.sh('git', 'clone', '-q', remote, other)
    (other / 'theirs.txt').write_text('theirs\n')
    r.git(other, 'add', '-A')
    r.git(other, 'commit', '-qm', 'Theirs')
    r.git(other, 'push', '-q')
    theirs = at()
    (d / 'mine.txt').write_text('mine\n')
    r.git(d, 'add', '-A')
    r.git(d, 'commit', '-qm', 'Mine')
    a.tap('refresh')
    a.see('1 commit to push')
    a.tap('push')
    r.until('says that the push was refused', lambda: a.has('cp-notice'))
    a.picture('push-refused')
    r.check("a push never replaces someone's work", at() == theirs)


def all_of(d):
    """Every file of a project, except what Git and npm keep for themselves."""
    return {k: v for k, v in contents(d).items() if not k.startswith('.git/') and k != 'node_modules/.package-lock.json'}


def installed(d, package):
    f = d / 'node_modules' / package / 'package.json'
    return f.exists() and json.loads(f.read_text())['version']


def packages(a, name):
    """Opens the Packages tab, and scans."""
    a.find(name)
    a.tap('tab-3')
    a.tap('scan-one')
    a.run.until('the scan finds both packages', lambda: a.has('tick-gull') and a.has('tick-kelp'), 60)


def choose(a, *wanted):
    for p in ('gull', 'kelp'):
        if a.ticked(f'tick-{p}')[1] != (p in wanted):
            a.tap(f'tick-{p}')
    a.run.until(f'{" and ".join(wanted)} can be updated', lambda: a.has('update') and all(a.ticked(f'tick-{p}')[1] == (p in wanted) for p in ('gull', 'kelp')))


def ran(r, name):
    f = r.folder / f'{name}.ran'
    return f.read_text().split() if f.exists() else []


def update(r):
    """Scan, choose, install with checks before and after, try it, and commit only what belongs to the update."""
    r.npm()
    d, port = r.shop('tidepool')
    (d / 'server.js').write_text((d / 'server.js').read_text() + '// mine\n')
    git = lambda *argv: r.git(d, *argv)
    # A check for installs that is turned on but not there.
    r.uanops('projects', 'set', 'tidepool', 'safe-chain', 'on')
    a = r.open()
    a.tap('nav-7')
    r.until('Settings offers the missing tools before any scan', lambda: a.has('install-cve-lite') and a.has('install-safe-chain'))
    a.picture('missing-tools')
    packages(a, 'tidepool')
    a.see('High')
    a.see('it is not installed')
    r.check('it offers to install what is missing, and no update that would be refused', a.can('install-safe-chain') and not a.has('update'))
    a.picture('no-gate')
    r.uanops('projects', 'set', 'tidepool', 'safe-chain', 'off')
    r.until('without the check it can be updated', lambda: a.has('update'), 60)
    r.check('only the security fix is ticked', a.ticked('tick-gull')[1] and not a.ticked('tick-kelp')[1])
    r.check('looking changed nothing', git('status', '--porcelain') == 'M server.js' and installed(d, 'gull') == '1.0.0', git('status', '--porcelain'))
    a.picture('found')
    a.tap('update')
    a.see('Installed, not committed', 90)
    a.see('Fixed')
    a.see('Was already failing')
    a.picture('updated')
    r.check('the checks ran before and after', sorted(ran(r, 'tidepool')) == ['build'] * 2 + ['lint'] * 2 + ['test'] * 2, ran(r, 'tidepool'))
    r.check('the new version is there', (installed(d, 'gull'), installed(d, 'kelp')) == ('1.0.1', '1.0.0'))
    r.check('nothing is committed yet', git('rev-list', '--count', 'HEAD') == '1')
    a.tap('start')
    said = r.until('the server runs with it', lambda: web(port))
    r.check('and uses the new version', said.startswith('gull 1.0.1'), said)
    a.see(f'Running on port {port}')
    a.tap('stop')
    a.see(f'Stopped, uses port {port}')

    # My own work first. The update stays out of it.
    files = lambda: sorted(git('show', '--name-only', '--format=', 'HEAD').split('\n'))
    a.tap('tab-2')
    a.see('gets a commit of its own')
    ticks = dict(a.ticked(f'file-tick-{n}') for n in range(3))
    r.check('the files of the update are not ticked', ticks == {'Commit package.json': False, 'Commit package-lock.json': False, 'Commit server.js': True}, ticks)
    a.picture('git')
    a.tap('commit')
    r.until('my work is committed', lambda: git('rev-list', '--count', 'HEAD') == '2')
    r.check('without the files of the update', files() == ['server.js'], files())
    a.tap('tab-3')
    a.see('Installed, not committed')
    r.until('it can be committed', lambda: a.has('commit-only'))
    a.tap('commit-only')
    r.until('the update is committed', lambda: git('rev-list', '--count', 'HEAD') == '3')
    r.check('with its two files', files() == ['package-lock.json', 'package.json'], files())
    r.check('and nothing is left over', git('status', '--porcelain') == '', git('status', '--porcelain'))
    r.until('the update no longer waits', lambda: not a.shows('Installed, not committed'))
    r.check('gull is no longer offered', not a.has('tick-gull'))
    a.picture('committed')

    # The history, with CVE Lite off.
    a.tap('tab-1')
    a.tap('log-changes')
    r.until('the history has the update and its commit', lambda: a.shows('Installed and checked') and a.shows('Committed'))
    a.see('1.0.0 to 1.0.1. Passed: ')
    a.picture('changes')
    lines = json.loads(r.uanops('patches', 'changes', 'tidepool', '--json'))
    r.check('newest first, each on the commit it was made on', [(x['type'], x['on']) for x in lines] == [('uanops.committed', git('rev-parse', 'HEAD')), ('uanops.applied', git('rev-parse', 'HEAD~2'))], lines)
    r.check('with what changed', [(c['package'], c['from'], c['now']) for c in lines[1]['changes']] == [('gull', '1.0.0', '1.0.1')], lines[1])


def broken_update(r):
    """An update after which the build fails, and the way back."""
    npm = r.npm()
    d, port = r.shop('tidepool')
    before = all_of(d)
    a = r.open()
    packages(a, 'tidepool')
    choose(a, 'gull', 'kelp')
    a.tap('update')
    a.see('Installed, not committed', 90)
    a.see('Fails since this update')
    a.see('grow is not a function')
    r.check('only the build is blamed on it', sum(t == 'Fails since this update' for t in a.texts()) == 1 and a.shows('Was already failing'))
    a.picture('broken')
    r.check('both new versions are there', (installed(d, 'gull'), installed(d, 'kelp')) == ('1.0.1', '1.1.0'))
    a.tap('undo-update')
    a.see('Really undo?')
    r.check('undo asks first', installed(d, 'kelp') == '1.1.0')
    a.tap('undo-update')
    r.until('undo ends', lambda: a.has('tick-kelp') and not a.shows('Installed, not committed'), 60)
    now = all_of(d)
    r.check('every file is back as it was', now == before, sorted(k for k in now.keys() | before.keys() if now.get(k) != before.get(k)))
    r.check('and Git sees no change', r.git(d, 'status', '--porcelain') == '' and r.git(d, 'stash', 'list') == '')
    a.picture('undone')
    said = r.uanops('patches', 'changes', 'tidepool').splitlines()
    r.check('the history has both, and what failed', len(said) == 2 and 'Undone' in said[0] and 'ailed: ' in said[1], said)

    # The packages cannot be fetched at all.
    r.sh('npm', 'cache', 'clean', '--force')
    npm.broken.add('/kelp/-/kelp-1.1.0.tgz')
    choose(a, 'kelp')
    a.tap('update')
    a.see('Nothing was changed', 90)
    a.picture('not-installed')
    r.check('a failed install leaves everything as it was', all_of(d) == before)
    r.check('and nothing waits', not a.has('undo-update'))

    # The registry wants a login, and the variable it is read from is not set.
    npm.broken.clear()
    npm.refused.add('/kelp/-/kelp-1.1.0.tgz')
    (d / '.npmrc').write_text(f'//{npm.url.split("//")[1]}/:_authToken=${{REEF_TOKEN}}\n')
    r.git(d, 'add', '.npmrc')
    r.git(d, 'commit', '-qm', 'Login')
    before = all_of(d)
    choose(a, 'kelp')
    a.tap('update')
    a.see('REEF_TOKEN, which .npmrc asks for, is not set', 90)
    a.picture('refused')
    r.check('nothing is changed by that either', all_of(d) == before and not a.has('undo-update'))


def scripts(r):
    """Packages that want to run something when they are installed: nothing runs before an answer, and the answer counts."""
    npm = r.npm()
    note = r.folder / 'scripts.ran'
    for name, version in (('gull', '1.0.1'), ('kelp', '1.1.0')):
        npm.scripted(name, version, note)
    did = lambda: note.read_text().split() if note.exists() else []
    d, _ = r.shop('tidepool')
    before = all_of(d)
    a = r.open()
    packages(a, 'tidepool')
    choose(a, 'gull')
    a.tap('update')
    a.see('May this package run its install script?', 90)
    a.see('postinstall: node install.js')
    a.picture('asked')
    r.check('nothing ran, and everything is as it was', did() == [] and all_of(d) == before, did())
    r.check('Git sees no change', r.git(d, 'status', '--porcelain') == '')
    r.check('the same answer everywhere is not ticked', not a.ticked('script-all')[1])
    a.tap('nav-0')
    a.see('May gull run its install script?')
    a.find('tidepool')
    a.tap('tab-3')
    a.tap('script-yes-gull')
    a.see('Your answers are saved')
    r.check('an answer alone runs nothing', did() == [])
    a.picture('answered')
    a.tap('scripts-go')
    a.see('Installed, not committed', 90)
    r.check('it ran once, and the new version is there', did() == ['gull'] and installed(d, 'gull') == '1.0.1', did())
    a.tap('undo-update')
    a.see('Really undo?')
    a.tap('undo-update')
    r.until('undo ends', lambda: a.has('tick-gull') and not a.shows('Installed, not committed'), 60)
    r.check('undo puts every file back and runs nothing', all_of(d) == before and did() == ['gull'], did())

    # Asked again, and refused.
    a.tap('tab-4')
    a.see('Allowed')
    a.tap('script-forget-gull')
    a.see('Nothing was asked yet')
    a.tap('tab-3')
    choose(a, 'gull')
    a.tap('update')
    a.see('May this package run its install script?', 90)
    a.tap('script-no-gull')
    a.see('Your answers are saved')
    a.tap('scripts-go')
    a.see('Installed, not committed', 90)
    a.see('because you refused them: gull')
    a.picture('refused')
    r.check('it did not run, and the new version is there', did() == ['gull'] and installed(d, 'gull') == '1.0.1', did())

    # The setting for all projects, and one project's own. The refusal is taken back first: it would count under both.
    a.tap('undo-update')
    a.see('Really undo?')
    a.tap('undo-update')
    r.until('the second undo ends', lambda: a.has('tick-gull') and not a.shows('Installed, not committed'), 60)
    a.tap('tab-4')
    a.tap('script-forget-gull')
    a.see('Nothing was asked yet')
    a.press('k', cmd=True)
    a.type('Settings')
    a.press('Enter')
    a.tap('builds-manager')
    r.until('it is saved', lambda: (r.saved('settings') or {}).get('rules', {}).get('build_rule') == 'manager')
    a.picture('setting')
    a.find('tidepool')
    a.tap('tab-3')
    choose(a, 'gull')
    a.tap('update')
    a.see('Installed, not committed', 90)
    r.check('it ran without a question', did() == ['gull', 'gull'], did())
    a.tap('undo-update')
    a.see('Really undo?')
    a.tap('undo-update')
    r.until('the third undo ends', lambda: a.has('tick-gull') and not a.shows('Installed, not committed'), 60)
    a.tap('tab-4')
    a.see('Now: Same as my package manager.')
    a.tap('builds-never')
    r.until('the project has its own', lambda: r.registry()[0].get('build_rule') == 'never')
    a.tap('tab-3')
    choose(a, 'gull')
    a.tap('update')
    a.see('Installed, not committed', 90)
    a.see('because your settings say never: gull')
    a.picture('never')
    r.check('it did not run', did() == ['gull', 'gull'] and installed(d, 'gull') == '1.0.1', did())


def own_edits(r):
    """What a person writes meanwhile is never lost: before, during and after an update, when it is cancelled and when it is undone."""
    npm = r.npm()
    d, port = r.shop('tidepool', lint=False)
    pkg, notes = d / 'package.json', d / 'notes.txt'
    git = lambda *argv: r.git(d, *argv)
    clean = pkg.read_text()
    edit = lambda what: pkg.write_text(clean.replace('"private": true', f'"private": true,\n  "description": "{what}"'))
    asked = lambda f: any(f in x for x in npm.asked)
    a = r.open()
    packages(a, 'tidepool')

    # Before.
    edit('before')
    mine = pkg.read_text()
    notes.write_text('before\n')
    choose(a, 'gull')
    a.tap('update')
    a.see('has changes that are not committed', 60)
    a.picture('refused')
    r.check('it is not updated over my edit', pkg.read_text() == mine and installed(d, 'gull') == '1.0.0')
    pkg.write_text(clean)

    # While it installs.
    npm.asked.clear()
    gate = npm.hold('gull', '1.0.1')
    a.tap('update')
    r.until('it is installing', lambda: asked('gull-1.0.1.tgz'), 60)
    a.picture('installing')
    edit('during')
    notes.write_text('during\n')
    gate.set()
    a.see('was edited while it was being updated', 90)
    a.see('kept as a stash')
    a.picture('stash')
    r.check('the update is put back', pkg.read_text() == clean and installed(d, 'gull') == '1.0.0')
    r.check('my edit is in the stash', '"during"' in git('show', 'stash@{0}:package.json'))
    r.check('my other file was left alone', notes.read_text() == 'during\n')
    git('stash', 'drop', '-q')

    # Cancel.
    r.sh('npm', 'cache', 'clean', '--force')
    npm.asked.clear()
    gate = npm.hold('gull', '1.0.1')
    before = all_of(d)
    choose(a, 'gull')
    a.tap('update')
    r.until('it is installing again', lambda: asked('gull-1.0.1.tgz'), 60)
    notes.write_text('cancelled\n')
    a.tap('cancel-update')
    a.see('Nothing was changed', 60)
    a.picture('cancelled')
    r.until('npm has ended', lambda: not any('npm' in c and 'install' in c for c in r.left().values()))
    gate.set()
    now = all_of(d)
    r.check('cancelling puts the packages back and leaves my file', {k for k in now.keys() | before.keys() if now.get(k) != before.get(k)} == {'notes.txt'} and notes.read_text() == 'cancelled\n')

    # While it waits.
    choose(a, 'gull')
    a.tap('update')
    a.see('Installed, not committed', 90)
    updated = pkg.read_text()
    pkg.write_text(updated.replace('"private": true', '"private": true,\n  "description": "after"'))
    mine = pkg.read_text()
    a.tap('undo-update')
    a.see('Really undo?')
    a.tap('undo-update')
    a.see('changed since the update')
    a.picture('changed-since')
    r.check('undo does not take my edit away', pkg.read_text() == mine and installed(d, 'gull') == '1.0.1')
    pkg.write_text(updated)
    a.tap('undo-update')
    a.see('Really undo?')
    a.tap('undo-update')
    r.until('without it, undo works', lambda: pkg.read_text() == clean and installed(d, 'gull') == '1.0.0', 60)
    r.until('and is done', lambda: a.has('tick-gull') and not a.shows('Installed, not committed'))
    r.check('my file is still there', notes.read_text() == 'cancelled\n' and git('status', '--porcelain') == '?? notes.txt')


def interrupted(r):
    """UanOps is killed or closed in the middle of an install. The next start says so, and puts everything back."""
    npm = r.npm()
    d, port = r.shop('tidepool')
    other, other_port = r.project('barnacle')
    r.add(other, other_port)
    before = all_of(d)
    asked = lambda: any('gull-1.0.1.tgz' in x for x in npm.asked)
    a = r.open()
    a.find('barnacle')
    a.tap('start')
    r.until('another project runs', lambda: web(other_port))
    packages(a, 'tidepool')
    gate = npm.hold('gull', '1.0.1')
    a.tap('update')
    r.until('it is installing', asked, 60)
    a.kill()
    r.check('it was in the middle of it', (d / 'package.json').read_bytes() != b'' and all_of(d) != before)

    a = r.open()
    a.see('Cut short')
    a.picture('dashboard')
    a.find('tidepool')
    a.tap('tab-3')
    a.see('The update was interrupted')
    r.check('no other update can begin', not a.has('update'))
    r.check('my server is not taken for a leftover', web(other_port))
    a.picture('interrupted')
    a.tap('undo-update')
    r.until('it is put back', lambda: not a.shows('The update was interrupted') and a.has('tick-gull'), 60)
    # The npm of the first window may still wait for its file.
    gate.set()
    r.until('no npm is left', lambda: not any('npm' in c and 'install' in c for c in r.left().values()), 60)
    now = all_of(d)
    r.check('every file is as before', now == before, sorted(k for k in now.keys() | before.keys() if now.get(k) != before.get(k)))
    r.check('and Git sees no change', r.git(d, 'status', '--porcelain') == '' and r.git(d, 'stash', 'list') == '')
    a.picture('put-back')

    # Once more: I close the window myself, and work on package.json before I come back.
    def cleaned():
        # Windows deletes no folder in which something is still open.
        try:
            r.sh('npm', 'cache', 'clean', '--force')
            return True
        except Failed as e:
            if 'ENOTEMPTY' not in str(e) and 'EPERM' not in str(e):
                raise
    r.until('the cache is empty', cleaned, 30)
    npm.asked.clear()
    npm.hold('gull', '1.0.1')
    choose(a, 'gull')
    a.tap('update')
    r.until('it is installing again', asked, 60)
    a.close()
    pkg = d / 'package.json'
    pkg.write_text(pkg.read_text().replace('"private": true', '"private": true,\n  "description": "mine"'))
    a = r.open()
    a.find('tidepool')
    a.tap('tab-3')
    a.see('The update was interrupted')
    a.tap('undo-update')
    a.see('kept as a stash', 60)
    a.picture('stash')
    r.check('my edit is in the stash', '"mine"' in r.git(d, 'show', 'stash@{0}:package.json'))
    r.check('and the rest is as before', all_of(d) == before)
    npm.gates.clear()
    r.until('it can be updated again', lambda: a.has('tick-gull'))
    choose(a, 'gull')
    a.tap('update')
    a.see('Installed, not committed', 90)
    r.check('then the update works', installed(d, 'gull') == '1.0.1')
    a.find('barnacle')
    a.tap('stop')
    r.until('the other project ends when I say so', lambda: web(other_port) is None)


def fill(folder, mb=2):
    """What a build leaves behind, large enough to be worth a line."""
    folder.mkdir(parents=True)
    (folder / 'big.bin').write_bytes(b'x' * (mb << 20))


def housekeeping(r):
    """Only what was ticked and confirmed goes. Never through a link, never from what runs, and never something of mine."""
    def one(name):
        d, port = r.project(name, commit=False)
        (d / '.gitignore').write_text('.next\nnode_modules\ndist\n.env\n')
        (d / 'package-lock.json').write_text('{}\n')
        (d / '.env').write_text('API_KEY=not-to-be-lost\n')
        r.git(d, 'init', '-q')
        r.git(d, 'add', '-A')
        r.git(d, 'commit', '-qm', 'First')
        return d, port
    d, port = one('tidepool')
    fill(d / '.next')
    fill(d / 'node_modules')
    fill(d / 'dist')
    r.git(d, 'branch', 'old-idea')
    r.git(d, 'switch', '-qc', 'new-idea')
    (d / 'idea.txt').write_text('not merged\n')
    r.git(d, 'add', '-A')
    r.git(d, 'commit', '-qm', 'Idea')
    r.git(d, 'switch', '-q', 'main')
    # A comma in a name once made one folder look like two.
    reef, _ = one('reef')
    about = json.loads((reef / 'package.json').read_text()) | {'workspaces': ['packages/*']}
    (reef / 'package.json').write_text(json.dumps(about))
    member = reef / 'packages/one, two'
    fill(member / '.next')
    (member / 'package.json').write_text('{"name": "one-two"}')
    fill(reef / 'packages/one/mine')
    fill(reef / 'two/.next')
    r.git(reef, 'add', '-A')
    r.git(reef, 'commit', '-qm', 'Packages')
    # This one's build output is a link to something of mine.
    linked, _ = one('barnacle')
    treasure = r.work / 'treasure'
    fill(treasure)
    link(linked / '.next', treasure)
    busy, busy_port = one('cockle')
    fill(busy / '.next')
    late, late_port = one('driftwood')
    fill(late / '.next')
    for f, p in ((d, port), (reef, free_port()), (linked, free_port()), (busy, busy_port), (late, late_port)):
        r.add(f, p, '--trust')
    r.uanops('projects', 'start', 'cockle')
    r.until('cockle runs', lambda: web(busy_port))
    before = contents(r.work)

    a = r.open()
    a.tap('nav-12')
    r.until('has looked at everything', lambda: a.shows('Looked') and a.shows('Build output'))
    a.picture('looked')
    def ticks():
        found = {}
        for e in a.all():
            if (e.get('key') or '').startswith('tidy-tick-'):
                label, on = a.ticked(e['key'])
                found[label] = (e['key'], on)
        return found
    offered = ticks()
    r.check('offers what can be made again, and nothing else', sorted(offered) == ['Remove .next of driftwood', 'Remove .next of tidepool', 'Remove node_modules of tidepool', 'Remove old-idea of tidepool', 'Remove packages/one, two/.next of reef'], sorted(offered))
    r.check('nothing is ticked by itself', not any(on for _, on in offered.values()))
    r.check('without a tick there is nothing to press', not a.has('tidy-go'))
    r.check('one that runs says why it stays', a.shows('Stop it first'))
    r.check('looking changed nothing', contents(r.work) == before)

    for label in offered:
        a.tap(offered[label][0])
    a.see('5 selected')
    a.tap('tidy-go')
    a.see('Yes, remove 5')
    a.picture('asks')
    r.check('it asks once more first', contents(r.work) == before)
    # In use after it was offered.
    r.uanops('projects', 'start', 'driftwood')
    r.until('driftwood runs meanwhile', lambda: web(late_port))
    a.tap('tidy-go')
    r.until('removes what I ticked', lambda: not any(p.exists() for p in (d / '.next', d / 'node_modules', member / '.next')), 30)
    a.see('was not removed: Stop it first')
    a.picture('removed')
    r.check('not what came into use since', (late / '.next/big.bin').exists() and web(late_port))
    gone = ('tidepool/.next/', 'tidepool/node_modules/', 'reef/packages/one, two/.next/')
    files = lambda all: {k: v for k, v in all.items() if '/.git/' not in k and not k.startswith(gone)}
    now = contents(r.work)
    r.check('everything else is as it was', files(now) == files(before), sorted(k for k in files(before) if now.get(k) != before[k]))
    r.check('also behind the link', (linked / '.next').resolve() != linked.resolve() / '.next' and (treasure / 'big.bin').exists())
    branches = r.git(d, 'branch', '--format=%(refname:short)').split()
    r.check('of the branches, only the merged one is gone', branches == ['main', 'new-idea'], branches)
    a.tap('nav-5')
    a.see('Removed .next')
    r.uanops('projects', 'stop', 'cockle')
    r.uanops('projects', 'stop', 'driftwood')


# Invented, and in every form in which programs print such things.
SECRETS = {'DB_PASSWORD': 'correct horse/battery+staple', 'SESSION_SECRET': 'tide"pool\\secret', 'MY_PIN_CODE': 'Zq81-periwinkle-77'}
SET_HERE = 'limpet-Set-In-UanOps-55'


FAKE_CVE_LITE = r"""#!/bin/sh
echo "$*" >> "$0.asked"
if [ "$1" = advisories ]; then while [ -e "$0.hold" ]; do sleep .1; done; [ -e "$0.cut" ] && { echo 'Error: no space left' >&2; exit 1; }; echo db > "$4"; exit; fi
case "$*" in *--sarif*) echo '{"runs":[]}' > a.sarif; exit 1;; esac
echo '{"complete":true,"findings":[]}' > cve-lite-scan-1.json
"""


def needed(r):
    """Each override is left out on a copy. One keeps a vulnerability out, the other goes when the person ticks it."""
    r.npm()
    d, port = r.shop('tidepool')
    about = json.loads((d / 'package.json').read_text())
    about |= {'dependencies': {'shoal': '1.0.0'}, 'overrides': {'gull': '1.0.1', 'kelp': '1.0.0'}}
    (d / 'package.json').write_text(json.dumps(about, indent=2) + '\n')
    (d / 'package-lock.json').unlink()
    r.sh('npm', 'install', '--no-audit', '--no-fund', cwd=d)
    r.git(d, 'commit', '-qam', 'Overrides')
    r.uanops('patches', 'scan', 'tidepool')
    before = [(d / f).read_text() for f in ('package.json', 'package-lock.json')]
    forced = lambda: json.loads((d / 'package.json').read_text()).get('overrides')
    a = r.open()
    a.find('tidepool')
    a.tap('tab-6')
    r.check('nothing can be removed before it was tried', a.can('needed-check') and not a.can('needed-remove'))
    where = a.still('needed-check'), a.still('needed-remove')
    a.tap('needed-check')
    r.until('the one that is not needed is found', lambda: a.has('spare-kelp'), 60)
    a.see('gull 1.0.0 would come back: Steals chips')
    a.see('A new lockfile would take kelp 1.1.0 instead of 1.0.0.')
    r.check('the needed one cannot be ticked', not a.has('spare-gull'))
    r.check('nothing is ticked by itself', not a.ticked('spare-kelp')[1] and not a.can('needed-remove'))
    r.check('the buttons did not move', (a.still('needed-check'), a.still('needed-remove')) == where)
    r.check('nothing in the project changed', [(d / f).read_text() for f in ('package.json', 'package-lock.json')] == before and r.git(d, 'status', '--porcelain') == '')
    a.picture('answers')
    a.tap('spare-kelp')
    r.until('now it can be removed', lambda: a.can('needed-remove'))
    a.tap('needed-remove')
    r.until('only that one is gone', lambda: forced() == {'gull': '1.0.1'}, 60)
    r.until('and the person decides', lambda: a.has('undo-update'), 60)
    a.picture('removed')


def new_tool(r):
    """A version of a tool that is too new is shown, not hidden. Installing it early asks first and is checked for malware."""
    npm = r.npm()
    npm.times['cve-lite-cli', '1.99.0'] = time.strftime('%Y-%m-%dT%H:%M:%S.000Z', time.gmtime(time.time() - 7 * 3600))
    r.shop('tidepool')
    d = r.kept / 'tools/cve-lite'
    d.mkdir(parents=True)
    r.sh('npm', 'install', '--no-audit', '--no-fund', '--save-exact', f'cve-lite-cli@{TRIED}', cwd=d)
    installed = lambda: json.loads((d / 'node_modules/cve-lite-cli/package.json').read_text())['version']
    # In place of Safe Chain's list of malware.
    gate = r.kept / 'tools/safe-chain/node_modules'
    malware = gate / '@aikidosec/safe-chain/src/scanning/malwareDatabase.js'
    for f, text in {gate / '.bin/safe-chain': '#!/bin/sh\n', gate / '@aikidosec/safe-chain/package.json': '{"version": "99.0.0", "type": "module"}',
                    malware: "export const openMalwareDatabase = async () => ({ isMalware: (n, v) => n === 'cve-lite-cli' && v === '1.99.0' })\n"}.items():
        f.parent.mkdir(parents=True, exist_ok=True)
        stand_in(f, text)
    file = '/cve-lite-cli/-/cve-lite-cli-1.99.0.tgz'
    a = r.open()
    a.see('CVE Lite 1.99.0 is out')
    offered = time.localtime(time.time() + 41 * 3600)
    # The day without a zero before it, which `strftime` cannot say the same way on every system.
    a.see(f'Offered {offered.tm_mday} {time.strftime("%b", offered)}')
    a.picture('dashboard')
    a.tap('nav-7')
    a.see('1.99.0 is out, offered from')
    r.check('it does not say that all is up to date', not a.shows('They are up to date'))
    r.check('it is not offered like an old one', a.has('early-cve-lite') and not a.has('update-cve-lite'))
    where = a.still('early-cve-lite')
    a.tap('early-cve-lite')
    a.see('1.99.0 came out 7h ago. Bad versions are usually found within two days.')
    r.check('the button keeps its place', a.still('early-cve-lite') == where, (where, a.place('early-cve-lite')))
    r.check('the first press installs nothing', installed() == TRIED and file not in npm.asked)
    a.picture('asks')
    a.tap('early-cve-lite')
    a.see('known malware: cve-lite-cli@1.99.0', 60)
    r.check('malware is refused before it is downloaded', installed() == TRIED and file not in npm.asked)

    # Clean, but this registry cannot say who published it.
    malware.write_text('export const openMalwareDatabase = async () => ({ isMalware: () => false })\n')
    def update(*more):
        done = subprocess.run([str(r.binary), 'tools', 'update', 'cve-lite', *r.at, *more], cwd=r.data.parent, env=r.env, capture_output=True, text=True, timeout=60)
        return done.stdout + done.stderr
    said = update()
    r.check('the command does not install it unasked', '--now' in said and installed() == TRIED, said)
    said = update('--now')
    r.check('what npm cannot confirm is put back', 'could not confirm who published' in said and 'The old version is back' in said and installed() == TRIED, said)


def alarms(r):
    """A finding about an override that is false is marked with a reason, counts again when things change, and can be reported."""
    r.npm()
    d, port = r.shop('tidepool')
    about = json.loads((d / 'package.json').read_text())
    force = lambda key: ((d / 'package.json').write_text(json.dumps(about | {'overrides': {key: '2.4.0'}}, indent=2) + '\n'), r.git(d, 'commit', '-qam', 'Override'))
    force('kelp@^2')
    # In place of CVE Lite, which complains of the kelp 1.0.0 that the override is not about.
    bin = r.kept / 'tools/cve-lite/node_modules/.bin/cve-lite'
    bin.parent.mkdir(parents=True)
    said = r.kept / 'findings.json'
    def finds(key):
        said.write_text(json.dumps({'complete': True, 'findings': [], 'overrideFindings': [{'ruleId': 'OA008', 'severity': 'critical', 'package': {'name': 'kelp'}, 'location': {'file': 'package.json', 'jsonPath': f'/overrides/{key}'},
            'message': 'Override floor not applied - vulnerable copy still on disk', 'details': 'kelp is pinned to 2.4.0 but 1 installed copy at 1.0.0 is below the floor.', 'references': []}]}))
    finds('kelp@^2')
    stand_in(bin, f'#!/bin/sh\ncp "{said}" cve-lite-scan-1.json\n')
    # In place of a browser.
    shown = r.opens()
    r.uanops('patches', 'scan', 'tidepool')
    marks = lambda: next(p for p in r.registry() if p['id'] == 'tidepool').get('false_alarms', [])
    a = r.open()
    a.find('tidepool')
    a.tap('tab-6')
    a.tap('rule OA008')
    a.see('This looks like a false alarm')
    r.check('nothing is marked by itself', marks() == [])
    a.tap('false-OA008 kelp@^2')
    a.tap('alarm-reason')
    a.type('Only about kelp 2')
    a.picture('why')
    a.tap('alarm-save')
    r.until('the mark is kept with its reason', lambda: [(m['rule'], m['key'], m['reason']) for m in marks()] == [('OA008', 'kelp@^2', 'Only about kelp 2')])
    a.see('False alarms')
    r.until('it is no longer in the list', lambda: not a.has('rule OA008'))
    a.picture('marked')
    # The Windows program opens the browser of whoever runs this, so it is not pressed there.
    if not r.distro:
        a.tap('report-OA008 kelp@^2')
        r.until('the report opens as a new issue', lambda: shown.exists() and shown.read_text().strip().startswith('https://github.com/OWASP/cve-lite-cli/issues/new?title=OA008'))
        text = unquote(shown.read_text())
        r.check('with the evidence and the reason', all(x in text for x in ('kelp@^2', '2.4.0', '1.0.0', 'Only about kelp 2')))
        r.check('and nothing about the project', 'tidepool' not in text and str(d) not in text)
    a.tap('real-OA008 kelp@^2')
    r.until('it counts again when the person says so', lambda: marks() == [] and a.has('rule OA008'))

    # Marked once more. Then the override itself changes.
    if not a.has('false-OA008 kelp@^2'):
        a.tap('rule OA008')
    a.tap('false-OA008 kelp@^2')
    a.tap('alarm-save')
    r.until('marked again', lambda: len(marks()) == 1 and not a.has('rule OA008'))
    force('kelp@>=1')
    finds('kelp@>=1')
    a.tap('scan-one')
    r.until('it counts again when the override changes', lambda: a.has('rule OA008'), 60)
    if not a.has('false-OA008 kelp@>=1'):
        a.tap('rule OA008')
    a.see('kelp@>=1 is forced to 2.4.0')
    r.check('and is not called false, because now it is not', not a.shows('This looks like a false alarm'))


def stand_in_gate(r):
    """In place of Safe Chain: which versions are too new stands in the file this returns, and the wait is five hours from now."""
    tool = r.kept / 'tools/safe-chain/node_modules'
    src, waiting = tool / '@aikidosec/safe-chain/src', r.kept / 'too-new'
    for f, text in {'.bin/safe-chain': '#!/bin/sh\n', **{f'.bin/aikido-{m}': f'#!/bin/sh\nexec {m} "$@"\n' for m in ('npm', 'pnpm', 'yarn')}, '@aikidosec/safe-chain/package.json': '{"version": "1.0.0", "type": "module"}',
                    '@aikidosec/safe-chain/src/scanning/malwareDatabase.js': 'export const openMalwareDatabase = async () => ({ isMalware: () => false })\n',
                    '@aikidosec/safe-chain/src/config/settings.js': "export const getMinimumPackageAgeHours = () => (Date.now() - Date.parse('2020-01-01T00:00:00.000Z')) / 3600000 + 5\n",
                    '@aikidosec/safe-chain/src/registryProxy/interceptors/minimumPackageAgeChecker.js': f"""import fs from 'node:fs'
const young = fs.readFileSync({json.dumps(str(waiting))}, 'utf8').split('\\n')
export const openMinimumPackageAgeChecker = async () => ({{ isPackageExempt: () => false, isTooNewByReleaseDate: (n, v) => young.includes(n + '@' + v), isTooNewByFeed: () => false }})
"""}.items():
        (tool / f).parent.mkdir(parents=True, exist_ok=True)
        stand_in(tool / f, text)
    return waiting


def held(r):
    """New versions that Safe Chain holds back are marked before anyone tries them, and offered once they are old enough."""
    r.npm()
    d, port = r.shop('tidepool')
    lock = (d / 'package-lock.json').read_bytes()
    waiting = stand_in_gate(r)
    waiting.write_text('gull@1.0.1\nkelp@1.1.0\n')
    r.uanops('patches', 'scan', 'tidepool')
    a = r.open()
    a.find('tidepool')
    a.tap('tab-3')
    r.until('without Safe Chain both can be chosen', lambda: a.has('tick-gull') and a.has('tick-kelp') and not a.shows('Too new to install yet'))

    # Turning it on is enough: the open window finds out by itself, without a scan.
    r.uanops('projects', 'set', 'tidepool', 'safe-chain', 'on')
    r.until('the window says so by itself', lambda: a.shows('Too new to install yet'), 60)
    r.uanops('patches', 'scan', 'tidepool')
    said = r.uanops('patches', 'list', 'tidepool')
    r.check('the command names both, with when to try again', said.count('is too new. Try again in 5 hours') == 2, said)
    r.check('it says for how long', sum('Try again in 5 hours' in t for t in a.texts()) == 2, a.texts())
    r.check('neither can be ticked, nor all at once', not any(a.has(k) for k in ('tick-gull', 'tick-kelp', 'every-update')))
    r.check('and there is nothing to update', not a.can('update'))
    a.picture('too-new')

    waiting.write_text('kelp@1.1.0\n')
    a.tap('scan-one')
    r.until('what is old enough by now is offered', lambda: a.has('tick-gull') and a.ticked('tick-gull')[1])
    r.check('the other still waits', a.shows('Too new to install yet') and not a.has('tick-kelp'))
    r.check('looking changed nothing in the project', (d / 'package-lock.json').read_bytes() == lock and r.git(d, 'status', '--porcelain') == '')

    # Off everywhere at once, from Settings.
    gated = lambda: ['safe-chain' in p.get('gates', []) for p in r.registry()]
    a.tap('nav-7')
    r.until('it is on everywhere, so it can only be turned off', lambda: a.can('none-safe-chain') and not a.can('all-safe-chain'))
    places = lambda: (a.place('all-safe-chain'), a.place('none-safe-chain'))
    before = places()
    a.tap('none-safe-chain')
    a.see('This turns it off in 1 project.')
    r.check('it asks first', gated() == [True])
    r.check('no button moved', places() == before, (before, places()))
    a.picture('off-for-all')
    a.tap('none-safe-chain')
    r.until('it is off', lambda: gated() == [False])
    r.until('now it can only be turned on', lambda: a.can('all-safe-chain') and not a.can('none-safe-chain'))
    r.check('still no button moved', places() == before, (before, places()))
    a.find('tidepool')
    a.tap('tab-3')
    r.until('nothing waits any more, without a scan', lambda: a.has('tick-kelp') and not a.shows('Too new to install yet'))


def held_inside(r):
    """An update whose new version brings along a package that is too new takes an older one of that, and does not fail."""
    npm = r.npm()
    hour_ago = datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(hours=1)
    npm.times[('eddy', '1.1.0')] = hour_ago.strftime('%Y-%m-%dT%H:%M:%S.000Z')
    d, port = r.shop('tidepool')
    about = json.loads((d / 'package.json').read_text()) | {'dependencies': {'swell': '1.0.0'}}
    (d / 'package.json').write_text(json.dumps(about, indent=2) + '\n')
    r.sh('npm', 'install', '--no-audit', '--no-fund', cwd=d)
    r.git(d, 'commit', '-qam', 'Swell')
    # npm knows every version of eddy from before, as on a computer that is used.
    r.sh('npm', 'view', 'eddy', 'versions', cwd=d)
    stand_in_gate(r).write_text('eddy@1.1.0\n')
    r.uanops('projects', 'set', 'tidepool', 'safe-chain', 'on')
    r.uanops('patches', 'scan', 'tidepool')
    npm.asked.clear()
    a = r.open()
    a.find('tidepool')
    a.tap('tab-3')
    r.until('it is offered', lambda: a.has('tick-swell'))
    if not a.ticked('tick-swell')[1]:
        a.tap('tick-swell')
    a.tap('update')
    r.until('it is done and the person decides', lambda: a.has('undo-update'), 90)
    a.picture('updated')
    locked = {k: v['version'] for k, v in json.loads((d / 'package-lock.json').read_text())['packages'].items() if k}
    r.check('what came along is old enough', locked.get('node_modules/swell') == '1.0.1' and locked.get('node_modules/eddy') == '1.0.0', locked)
    r.check('nothing too new was asked for', not [x for x in npm.asked if x.endswith('eddy-1.1.0.tgz')], npm.asked)


def copies(r):
    """The list and settings come back after the data folder is gone, but nothing secret was in the copy."""
    r.npm()
    r.shop('tidepool')
    d, _ = r.shop('driftwood')
    r.uanops('projects', 'set', 'tidepool', 'env', 'API_KEY=hush-hush')
    r.uanops('projects', 'set', 'driftwood', 'hold', 'chalk')
    r.uanops('settings', 'set', 'theme', 'light')
    kept = r.data.with_name(r.data.name + '-backups')
    a = r.open()
    r.until('there is a copy without asking', lambda: len(list(kept.glob('uanops-*.json'))) == 1)
    first = next(kept.glob('uanops-*.json'))
    r.check('nothing secret is in it', 'hush' not in first.read_text())
    a.tap('nav-7')
    a.see('Copies of your list and settings')
    a.see('with 2 projects')
    a.close()

    shutil.rmtree(r.data)
    a = r.open()
    a.see('Your list is empty, but there is a copy of it')
    a.picture('offer')
    a.tap('copy-back')
    r.until('both are back', lambda: {p['id'] for p in r.registry()} == {'tidepool', 'driftwood'})
    a.see('To be entered again: tidepool: API_KEY')
    a.picture('back')
    r.check('as they were', next(p['holds'] for p in r.registry() if p['id'] == 'driftwood') == ['chalk'], r.registry())
    r.check('with the settings', r.saved('settings')['light'] is True)
    r.check('and the copy is still there', first.exists())

    # A change made by mistake.
    r.uanops('projects', 'set', 'driftwood', 'release', 'chalk')
    now = r.saved('registry')
    now['projects'] = [p for p in now['projects'] if p['id'] != 'tidepool']
    (r.data / 'registry.json').write_text(json.dumps(now))
    a.tap('nav-7')
    a.tap(f'kept-{first.name}')
    a.see('1 project comes back: tidepool.')
    a.see('1 project gets its own settings of then: driftwood.')
    a.picture('compared')
    r.check('looking changes nothing', [(p['id'], p.get('holds')) for p in r.registry()] == [('driftwood', None)], r.registry())
    a.tap('copy-restore')
    r.until('it is as it was', lambda: {p['id']: p.get('holds') for p in r.registry()} == {'driftwood': ['chalk'], 'tidepool': None})
    r.until('what was there is a copy too', lambda: any(json.loads(f.read_text())['by'] == 'restore' for f in kept.glob('uanops-*.json')))
    r.check('the projects themselves are untouched', r.git(d, 'status', '--porcelain') == '')


def comes_along(r):
    """What the ticked updates bring along is shown before, and one that has to wait for that does not stop the others."""
    npm = r.npm()
    hour_ago = datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(hours=1)
    npm.times[('eddy', '1.1.0')] = hour_ago.strftime('%Y-%m-%dT%H:%M:%S.000Z')
    d, port = r.shop('tidepool')
    about = json.loads((d / 'package.json').read_text()) | {'dependencies': {'swell': '1.0.0', 'spray': '1.0.0', 'squall': '1.0.0'}}
    (d / 'package.json').write_text(json.dumps(about, indent=2) + '\n')
    r.sh('npm', 'install', '--no-audit', '--no-fund', cwd=d)
    r.git(d, 'commit', '-qam', 'Three')
    stand_in_gate(r).write_text('eddy@1.1.0\n')
    r.uanops('projects', 'set', 'tidepool', 'safe-chain', 'on')
    r.uanops('patches', 'scan', 'tidepool')
    npm.asked.clear()
    a = r.open()
    a.find('tidepool')
    a.tap('tab-3')
    r.until('all three are offered', lambda: all(a.has(f'tick-{n}') for n in ('swell', 'spray', 'squall')))
    for n in ('swell', 'spray', 'squall'):
        if not a.ticked(f'tick-{n}')[1]:
            a.tap(f'tick-{n}')
    a.see('Runs before and after')
    before = a.still('comes-along'), a.still('update')
    a.tap('comes-along')
    r.until('it says what comes along', lambda: a.shows('with it'), 60)
    a.picture('along')
    r.check('no button moved', (a.place('comes-along'), a.place('update')) == before)
    r.check('a known vulnerability comes first', a.shows('gull 1.0.0 has a known vulnerability: Steals chips (high)'), a.texts())
    r.check('one has to wait', a.shows('spray was left out: eddy 1.1.0 is too new. Try again in '), a.texts())
    r.check('and the older one that is taken', a.shows('new, 1.0.0'), a.texts())
    r.check('nothing changed in the project', r.git(d, 'status', '--porcelain') == '')
    r.check('and nothing was downloaded', not [x for x in npm.asked if x.endswith('.tgz')], npm.asked)
    a.tap('tick-squall')
    a.see('Something else is ticked now.')
    a.tap('tick-squall')
    a.tap('update')
    r.until('it is done and the person decides', lambda: a.has('undo-update'), 90)
    a.picture('updated')
    locked = {k: v['version'] for k, v in json.loads((d / 'package-lock.json').read_text())['packages'].items() if k}
    r.check('the others were made', [locked.get(f'node_modules/{n}') for n in ('swell', 'squall', 'spray', 'eddy')] == ['1.0.1', '1.0.1', '1.0.0', '1.0.0'], locked)
    r.check('it says what was left out', a.shows('Left out: eddy 1.1.0 is too new'), a.texts())
    r.check('and what came in', a.shows('brought in a known vulnerability: gull 1.0.0') and a.shows('Came along:'), a.texts())
    r.check('nothing too new was asked for', not [x for x in npm.asked if x.endswith('eddy-1.1.0.tgz')], npm.asked)


def held_override(r):
    """Fixing overrides leaves alone what fits already, and never asks for a version that Safe Chain still holds back."""
    npm = r.npm()
    d, port = r.shop('tidepool')
    about = json.loads((d / 'package.json').read_text()) | {'dependencies': {'shoal': '1.0.0', 'shore': '1.0.0'}}
    for kelp in ('1.0.0', '>=1.0.0'):
        (d / 'package.json').write_text(json.dumps(about | {'overrides': {'kelp': kelp, 'dune': '>=1.0.0', 'cove': '>=1.0.0'}}, indent=2) + '\n')
        r.sh('npm', 'install', '--no-audit', '--no-fund', cwd=d)
    r.git(d, 'commit', '-qam', 'Overrides')
    locked = lambda: {k: v['version'] for k in ('kelp', 'dune', 'cove') if (v := json.loads((d / 'package-lock.json').read_text())['packages'].get(f'node_modules/{k}'))}
    forced = lambda: json.loads((d / 'package.json').read_text())['overrides']
    r.check('it begins as meant', locked() == {'kelp': '1.0.0', 'dune': '2.0.0', 'cove': '2.0.0'}, locked())
    stand_in_gate(r).write_text('kelp@1.1.0\ndune@1.2.0\ncove@1.0.0\n')
    # In place of CVE Lite, which finds that an override lets in a new major version.
    bin = r.kept / 'tools/cve-lite/node_modules/.bin/cve-lite'
    bin.parent.mkdir(parents=True)
    stand_in(bin, """#!/usr/bin/env node
const fs = require('fs'), [what, path] = process.argv.slice(2)
const all = Object.entries(JSON.parse(fs.readFileSync((what === 'overrides' ? path : %s) + '/package.json')).overrides).filter(([, to]) => !to.includes('<'))
const findings = all.map(([name]) => ({ ruleId: 'OA011', severity: 'medium', package: { name }, location: { file: 'package.json', jsonPath: '/overrides/' + name }, message: 'Override lets in a new major version', details: 'Lower the override to stay within major 1, or accept it.', references: [] }))
if (what === 'overrides') console.log(JSON.stringify({ findings }))
else fs.writeFileSync('cve-lite-scan-1.json', JSON.stringify({ complete: true, findings: [], overrideFindings: findings }))
""" % json.dumps(str(d)))
    r.uanops('projects', 'set', 'tidepool', 'safe-chain', 'on')
    r.uanops('patches', 'scan', 'tidepool')
    npm.asked.clear()
    a = r.open()
    a.find('tidepool')
    a.tap('tab-6')
    a.see('UanOps can fix 3')
    a.tap('fix-overrides')
    r.until('it is done and the person decides', lambda: a.has('undo-update'), 90)
    a.picture('fixed')
    r.check('only what did not fit any more has moved, to a version that is old enough', locked() == {'kelp': '1.0.0', 'dune': '1.1.0', 'cove': '2.0.0'}, locked())
    r.check('the ranges are there, and the one that has to wait is as it was', forced() == {'kelp': '>=1.0.0 <2', 'dune': '>=1.0.0 <2', 'cove': '>=1.0.0'}, forced())
    r.check('nothing too new was asked for', not [x for x in npm.asked if x.endswith(('kelp-1.1.0.tgz', 'dune-1.2.0.tgz', 'cove-1.0.0.tgz'))], npm.asked)
    r.check('it says what waits, and for how long', a.shows('Left out: 1.0.0 is too new') and a.shows('Try again in 5 hours') and a.shows('1.2.0 is too new'), a.texts())


def all_in(text, *parts):
    return not [x for x in parts if x not in text]


def early(r):
    """A vulnerability that only CVE Lite knows, because OSV does not list it yet, counts like any other. What it says about overrides can be copied."""
    r.npm()
    d, port = r.shop('tidepool')
    r.uanops('projects', 'set', 'tidepool', 'safe-chain', 'off')
    bin = r.kept / 'tools/cve-lite/node_modules/.bin/cve-lite'
    bin.parent.mkdir(parents=True)
    new = lambda cve, name, severity, fix, says: {'cve': cve, 'package': {'name': name, 'version': '1.0.0'}, 'severity': severity, 'fixVersion': fix, 'majorUpgrade': False, 'direct': True, 'paths': [['project', name]], 'summary': says}
    about = [{'ruleId': rule, 'severity': 'medium', 'package': {'name': name}, 'message': says, 'details': f'{name} is too wide.', 'references': ['https://example.com/' + rule]} for rule, name, says in (('OA011', 'kelp', 'Lets in a new major version'), ('OA008', 'dune', 'Is not applied'))]
    report = {'complete': True, 'findings': [], 'overrideFindings': about, 'earlyCveFindings': [
        new('CVE-2026-1111', 'gull', 'high', '1.0.1', 'gull before 1.0.1 lets crafted mail change the sender.'), new('CVE-2026-2222', 'limpet', 'medium', None, 'limpet can hang on a long pattern')]}
    stand_in(bin, f"#!/usr/bin/env node\nrequire('fs').writeFileSync('cve-lite-scan-1.json', {json.dumps(json.dumps(report))})\n")
    r.uanops('patches', 'scan', 'tidepool')
    a = r.open()
    a.find('tidepool')
    a.tap('tab-6')
    a.see('gull before 1.0.1')
    r.check('both are there and marked as new', a.texts().count('New') == 2 and a.shows('limpet can hang'), a.texts())
    r.check('nothing says that there are none', not a.shows('No known vulnerabilities') and not a.shows('No vulnerable packages'), a.texts())
    r.check('the one without a fix says so', a.shows('No fix yet'), a.texts())
    # The first is one that npm knows too.
    a.tap('found-1')
    a.see('not in the OSV database yet')
    r.check('with its number', a.shows('CVE-2026-1111'), a.texts())
    a.picture('open')
    wide = lambda key: a.place(key)[2]
    a.tap('rule OA011')
    a.see('kelp is too wide.')
    r.check('the overrides are in the large window', wide('rule OA011') > 500, a.place('rule OA011'))
    a.picture('override')
    a.do('window.resize', width=900, height=560)
    r.until('the window is small', lambda: wide('rule OA011') < 700)
    a.do('action', action='scrollIntoView', key='record', revision=a.do('tree')['revision'])
    r.until('what is lowest can be reached in a small window', lambda: (at := a.place('record')) and 0 < at[1] < 560 - at[3])
    a.picture('small')
    a.tap('record')
    r.until('the change log is shown in a small window', lambda: a.shows('Nothing was changed yet') or a.shows('Nothing yet.') or (a.place('record-0') or (0,) * 4)[3] > 20)
    a.picture('small-log')
    a.tap('record')
    a.do('window.resize', width=1200, height=860)
    r.until('the window is large again', lambda: wide('rule OA011') > 500)

    def pasted(key):
        a.tap('tab-6')
        a.tap(key)
        r.until(f'{key} says that it copied', lambda: any(e.get('key') == key and e.get('label') == 'Copied' for e in a.all()))
        a.tap('tab-1')
        a.tap('find-output')
        a.press('a', cmd=True)
        a.press('v', cmd=True)
        return r.until('it can be pasted', lambda: next((e.get('text') for e in a.all() if e.get('key') == 'find-output'), None))
    one, all = pasted('cp-override'), pasted('cp-overrides')
    r.check('one rule is copied with its project', all_in(one, 'tidepool', str(d), 'OA011', 'kelp is too wide.', 'https://example.com/OA011') and 'OA008' not in one, one)
    r.check('and all of them', all_in(all, 'OA011', 'OA008', 'dune is too wide.'), all)
    a.tap('nav-3')
    a.see('limpet can hang')
    a.picture('security')


def tools(r):
    """The options of the security tools: CVE Lite's own database, choices that are typed, and a report."""
    npm = r.npm()
    d, port = r.shop('tidepool')
    del npm
    bin = r.kept / 'tools/cve-lite/node_modules/.bin/cve-lite'
    bin.parent.mkdir(parents=True)
    stand_in(bin, FAKE_CVE_LITE)
    asked = lambda: (bin.parent / 'cve-lite.asked').read_text().splitlines() if (bin.parent / 'cve-lite.asked').exists() else []
    base = r.kept / 'tools/cve-lite-database'
    # In place of a real file manager.
    shown = r.opens()
    a = r.open()
    a.tap('nav-7')
    a.see('Not downloaded')
    r.check('it cannot be used or removed before it is there', not a.can('base-use') and not a.can('base-remove'))
    r.check('nothing was downloaded by itself', not base.exists())
    wide = lambda: a.place('base-update')[::2]
    place = wide()
    # The download takes until the test has seen it.
    hold = bin.parent / 'cve-lite.hold'
    hold.write_text('')
    a.tap('base-update')
    a.see('Downloading it')
    r.check('not twice at once', not a.can('base-update'))
    hold.unlink()
    a.see('Updated just now')
    r.check('the button kept its place', wide() == place)
    r.check('and is on this machine', (base / 'advisories.db').read_text() == 'db\n')
    r.check('it is not used until it is turned on', not a.ticked('base-use')[1] and a.can('base-remove'))
    a.tap('base-use')
    r.until('it is turned on', lambda: a.ticked('base-use')[1])
    r.until('the project is scanned again with it', lambda: any('--offline-db' in x for x in asked()))
    r.until('it cannot be removed while in use', lambda: not a.can('base-remove'))
    a.picture('database')

    a.find('tidepool')
    a.tap('tab-6')
    a.see('Went by the database on this computer')
    if not r.distro:
        # This opens a folder, which on Windows would be on the person's own desktop.
        a.tap('paper-sarif')
        a.see('Saved the report as')
        r.check('the report is saved outside the project', [f.read_text() for f in (r.data / 'reports').glob('tidepool-*.sarif')] == ['{"runs":[]}\n'] and not list(d.glob('*.sarif')))
        r.until('its folder is shown', lambda: shown.exists() and shown.read_text().strip() == str(r.data / 'reports'))
    a.picture('report')

    a.tap('nav-7')
    (bin.parent / 'cve-lite.cut').write_text('')
    r.until('nothing else is running', lambda: a.can('base-update'))
    hold.write_text('')
    a.tap('base-update')
    a.see('Downloading it')
    hold.unlink()
    a.see('no space left')
    r.check('a failed update leaves the old one', (base / 'advisories.db').read_text() == 'db\n')
    a.tap('base-use')
    r.until('it is turned off again', lambda: not a.ticked('base-use')[1])
    r.until('and removed', lambda: a.can('base-remove') and (a.tap('base-remove'), not (base / 'advisories.db').exists())[1])

    saved = lambda: r.saved('settings')['rules']
    a.tap('osv')
    a.type('http://osv.example.com')
    a.tap('save-osv')
    a.see('Not saved')
    r.check('an address without encryption is refused', saved()['osv'] == '')
    a.tap('free')
    a.type('@tidepool/*, limpet')
    a.tap('save-free')
    r.until('packages that need not wait are kept', lambda: saved()['free'] == ['@tidepool/*', 'limpet'])
    a.tap('without-free-0')
    r.until('and one is taken out', lambda: saved()['free'] == ['limpet'])
    a.tap('age-3')
    r.until('the waiting time is kept', lambda: saved()['age_hours'] == 72)

    ports = lambda: r.saved('settings')['ports']
    a.tap('ports')
    a.type('4100-4199, 5000-5099')
    a.tap('save-ports')
    r.until('port ranges are kept', lambda: ports() == [[4100, 4199], [5000, 5099]])
    a.tap('without-ports-1')
    r.until('and one is taken out', lambda: ports() == [[4100, 4199]])
    a.tap('ports')
    a.type('4199-4100')
    a.tap('save-ports')
    a.see('a range is two numbers')
    r.check('a range that is the wrong way round is refused', ports() == [[4100, 4199]])
    a.picture('ports')
    plain, own = r.work / 'limpet', r.work / 'whelk'
    for folder, script in ((plain, 'node server.js'), (own, 'PORT=4711 node server.js')):
        folder.mkdir()
        (folder / 'package.json').write_text(json.dumps({'name': folder.name, 'scripts': {'dev': script}}))
    for folder in (plain, own):
        a.tap('nav-1')
        a.tap('add-project')
        if r.distro:
            a.tap(f'at-{r.distro}')
        a.tap('path')
        a.type(str(folder))
        a.tap('find-projects')
        r.until(f'reads {folder.name}', lambda: a.has('save'))
        a.tap('save')
        r.until(f'{folder.name} is added', lambda: str(folder) in {p['path'] for p in r.registry()})
    got = {p['name']: p['port'] for p in r.registry()}
    r.check('a new project gets its port from the range, and one that names a port keeps it', (got['limpet'], got['whelk']) == (4100, 4711), got)
    a.picture('options')


def bare(r):
    """A computer without Node.js and Git; both are installed while the first screen is open."""
    full, less = r.env['PATH'], r.folder / 'less'
    less.mkdir()
    for d in full.split(':'):
        for f in os.listdir(d):
            if f not in ('node', 'npm', 'npx', 'git') and not (less / f).is_symlink():
                (less / f).symlink_to(f'{d}/{f}')
    r.env['PATH'] = str(less)
    (r.home / '.profile').write_text(f'export PATH="{less}"\n')
    a = r.open()
    if r.distro:
        a.tap(f'at-{r.distro}')
        r.until('the distro is asked', lambda: a.has('program-0-curl'))
    a.see('Not installed')
    r.check('Node.js and Git are both missing', a.has('get-0-Node.js') and a.has('get-0-Git'))
    a.see('UanOps can stay open')
    a.picture('missing')
    place = a.place('check-needs')
    a.tap('check-needs')
    r.until('it has looked again', lambda: a.can('check-needs'))
    r.check('and they are still missing', a.has('get-0-Node.js') and a.has('get-0-Git'))
    (r.home / '.profile').write_text(f'export PATH="{full}"\n')
    a.tap('check-needs')
    r.until('both are found without opening UanOps again', lambda: a.has('program-0-npm') and a.has('program-0-Git') and not a.shows('Not installed'))
    r.until('the button kept its place', lambda: a.has('check-needs') and a.place('check-needs') == place)
    a.picture('found')
    # The test answers in place of the system's own folder window, which is not part of UanOps.
    d, _ = r.project('tidepool', commit=False)
    a.tap('browse')
    r.until('Browse asks for a folder', lambda: 'fileDialog' in a.do('tree')['tree'])
    a.do('input', events=[{'t': 0, 'type': 'file-dialog-cancel'}])
    r.until('which can be cancelled', lambda: 'fileDialog' not in a.do('tree')['tree'] and a.can('browse'))
    a.tap('browse')
    r.until('Browse asks again', lambda: 'fileDialog' in a.do('tree')['tree'])
    a.do('input', events=[{'t': 0, 'type': 'file-dialog', 'path': windows_path(d) if r.distro else str(d)}])
    a.see('Add project')
    r.check('and knows the project in it', a.has('save'), a.texts()[-12:])


def needs(r):
    """A project needs Bun, which is not there; it is installed while UanOps is open."""
    # Somebody who tests this may have it.
    r.env['PATH'] = os.pathsep.join(d for d in r.env['PATH'].split(os.pathsep) if not os.path.exists(f'{d}/bun'))
    d, port = r.project('sandbar')
    pkg = json.loads((d / 'package.json').read_text())
    (d / 'package.json').write_text(json.dumps({**pkg, 'packageManager': 'bun@1.3.0', 'engines': {'node': '>=1'}}))
    r.git(d, 'commit', '-qam', 'Use Bun')
    r.add(d, port)
    projects = r.registry()
    a = r.open()
    a.see('Install Bun')
    a.see('sandbar uses it')
    a.picture('missing')
    a.tap('nav-7')
    a.see('What UanOps needs')
    a.see('Used by sandbar')
    r.check('it says where to get it', a.has('get-0-Bun'))
    a.picture('settings')
    # As its installer does: a folder of its own, and a line for the shell.
    bun = r.home / '.bun/bin/bun'
    bun.parent.mkdir(parents=True)
    stand_in(bun, '#!/bin/sh\necho 1.3.7\n')
    with open(r.home / '.profile', 'a') as f:
        f.write('\n. "$HOME/.bashrc"\n')
    with open(r.home / '.bashrc', 'a') as f:
        f.write('\nexport PATH="$HOME/.bun/bin:$PATH"\n')
    a.tap('check-needs')
    a.see('1.3.7')
    a.picture('installed')
    a.tap('nav-0')
    r.until('the dashboard no longer asks for it', lambda: not a.shows('Install Bun'))
    r.check('nothing else changed', r.registry() == projects)


def secrets(r):
    """What is in .env files, or was set in UanOps, does not leave the window by copying or through an assistant."""
    npm = r.npm()
    d, port = r.shop('tidepool')
    del npm
    (d / '.gitignore').write_text('node_modules\n.env*\n')
    (d / '.env').write_text(''.join(f'{k}={json.dumps(v)}\n' for k, v in SECRETS.items()))
    say = """
const fs = require('fs')
const all = [...fs.readFileSync(require('path').join(__dirname, 'said.txt'), 'utf8').split('\\n').filter(Boolean), process.env.LIMPET_TOKEN || '']
for (const s of all) console.log('plain', s, 'address', encodeURIComponent(s), 'json', JSON.stringify({ s }))
"""
    (d / 'said.txt').write_text('\n'.join(SECRETS.values()) + '\n')
    (d / 'say.js').write_text(say)
    (d / 'server.js').write_text("require('./say.js')\n" + (d / 'server.js').read_text().replace("console.error('the tide went out')", "console.error('the tide went out', fs.readFileSync('said.txt', 'utf8'))").replace("const http", "const fs = require('fs')\nconst http", 1))
    (d / 'check/build.js').write_text("require('../say.js')\nthrow new Error('no build today')\n")
    r.git(d, 'add', '-A')
    r.git(d, 'commit', '-qm', 'Says too much')
    r.uanops('projects', 'set', 'tidepool', 'env', f'LIMPET_TOKEN={SET_HERE}')
    from urllib.parse import quote
    known = [f for v in (*SECRETS.values(), SET_HERE) for f in (v, quote(v, safe="!'()*-._~"), json.dumps(v)[1:-1])]
    told = lambda text: sorted({f for f in known if f in text})

    a = r.open()
    a.find('tidepool')
    a.tap('start')
    r.until('the server answers', lambda: web(port))
    a.tap('tab-1')
    a.see(f'ready on {port}')
    r.check('the window itself shows what the server prints', a.shows(SET_HERE))

    def copied(key, box='find-output'):
        a.tap(key)
        r.until(f'{key} says that it copied', lambda: any(e.get('key') == key and e.get('label') == 'Copied' for e in a.all()))
        a.tap(box)
        a.press('a', cmd=True)
        a.press('v', cmd=True)
        text = lambda: next((e.get('text') or '' for e in a.all() if e.get('key') == box), '')
        got = r.until('and it can be pasted', text)
        a.press('a', cmd=True)
        a.press('Backspace')
        r.until('the box is empty again', lambda: not text())
        return got
    text = copied('cp-log')
    r.check('the server output is copied without secrets', not told(text), told(text))
    r.check('and says what was hidden', all(f'[hidden: {k}]' in text for k in (*SECRETS, 'LIMPET_TOKEN')) and 'ready on' in text, text)

    # A check that fails, and prints them too.
    a.tap('tab-0')
    a.tap('stop')
    r.until('it is stopped', lambda: web(port) is None)
    packages(a, 'tidepool')
    choose(a, 'gull')
    a.tap('update')
    a.see('Installed, not committed', 90)
    a.picture('update')
    a.tap('tab-1')
    a.tap('log-update')
    a.see('no build today')
    a.picture('last-update')
    text = copied('cp-log')
    r.check('so is what the last update printed', not told(text) and '[hidden: DB_PASSWORD]' in text, told(text) or text)
    a.tap('tab-3')
    a.tap('cp-check-Build')
    a.tap('tab-1')
    a.tap('find-output')
    a.press('v', cmd=True)
    text = r.until('a failed check can be pasted', lambda: next((e.get('text') for e in a.all() if e.get('key') == 'find-output'), None))
    r.check('without secrets', not told(text) and 'no build today' in text, told(text) or text)
    a.press('a', cmd=True)
    a.press('Backspace')

    # A crash that names them.
    a.tap('start')
    r.until('it runs again', lambda: web(port))
    web(port, '/crash')
    a.see('ended by itself')
    a.tap('log-activity')
    a.see('ended by itself with code 3')
    a.picture('activity')
    log = (r.data / 'events.jsonl').read_text()
    r.check('what UanOps writes down about it has none', not told(log) and not told(json.dumps(json.loads('[' + ','.join(log.splitlines()) + ']'), ensure_ascii=False)), told(log))
    r.check('nor what it shows as activity', not told(' '.join(e['text'] for e in a.all() if e.get('text') and e.get('key') != 'find-output')))

    ask = [{'jsonrpc': '2.0', 'id': 0, 'method': 'initialize', 'params': {'protocolVersion': '2025-06-18', 'capabilities': {}, 'clientInfo': {'name': 'test', 'version': '1'}}}, {'jsonrpc': '2.0', 'method': 'notifications/initialized'}]
    ask += [{'jsonrpc': '2.0', 'id': n, 'method': 'tools/call', 'params': {'name': tool, 'arguments': {'project': 'tidepool'}}} for n, tool in enumerate(('get_server_output', 'get_update_history', 'get_project', 'list_activity'), 1)]
    p = subprocess.run([r.binary, 'mcp'], input=''.join(json.dumps(x) + '\n' for x in ask), env=r.env, cwd=r.data.parent, capture_output=True, text=True, timeout=60)
    said = {x['id']: x for x in map(json.loads, p.stdout.splitlines()) if 'id' in x}
    r.check('an assistant gets its answers', sorted(said) == [0, 1, 2, 3, 4] and not any(x.get('error') or x['result'].get('isError') for x in said.values()), p.stdout[-300:] + p.stderr[-300:])
    flat = lambda v: v if isinstance(v, str) else ' '.join(map(flat, v.values() if isinstance(v, dict) else v)) if isinstance(v, (dict, list)) else str(v)
    r.check('without secrets', not told(flat(list(said.values()))) and not told(p.stdout), told(flat(list(said.values()))))
    r.check('and they had something to hide', '[hidden: DB_PASSWORD]' in flat(said[1]) and '[hidden: DB_PASSWORD]' in flat(said[2]))


def dashboard(r):
    """Every number, line and button of the dashboard leads to what it names, and to nothing else."""
    r.npm()
    shop, _ = r.shop('tidepool')
    ports = {}
    for name in ('barnacle', 'cockle', 'limpet', 'urchin', 'whelk'):
        d, ports[name] = r.project(name)
        r.add(d, ports[name])
    for name in ('barnacle', 'urchin'):
        (r.work / name / 'server.js').write_text((r.work / name / 'server.js').read_text() + '// changed\n')
    away = r.work / 'away.git'
    r.git(r.work / 'cockle', 'init', '-q', '--bare', str(away))
    r.git(r.work / 'cockle', 'remote', 'add', 'origin', str(away))
    r.git(r.work / 'cockle', 'push', '-q', '-u', 'origin', 'HEAD')
    r.git(r.work / 'cockle', 'commit', '-q', '--allow-empty', '-m', 'Second')
    everyone = {'barnacle', 'cockle', 'limpet', 'tidepool', 'urchin', 'whelk'}

    a = r.open()
    named = lambda key: a.ticked(key)[0]
    keys = lambda start: [e['key'] for e in a.all() if (e.get('key') or '').startswith(start)]
    listed = lambda: set(a.named('proj-').values())
    key_of = lambda start, name: next((k for k, n in a.named(start).items() if n == name), None)
    def home():
        a.tap('nav-0')
        r.until('the dashboard is there', lambda: a.has('dash'))
    def line(start):
        """The line under Needs attention that says this."""
        return next((k for k, n in a.named('att-').items() if n.startswith(start)), None)
    def follow(start):
        home()
        if a.has('all-jobs') and a.shows('Show all'):
            a.tap('all-jobs')
        r.until(f'the dashboard has "{start}"', lambda: line(start))
        a.tap(line(start))
    def number(what):
        home()
        r.until(f'the dashboard counts {what}', lambda: any(n.endswith(' ' + what) for n in a.named('total-').values()))
        key, said = next((k, n) for k, n in a.named('total-').items() if n.endswith(' ' + what))
        a.tap(key)
        return said
    r.until('all have been looked at', lambda: a.shows('uncommitted') and line('Look: barnacle'), 30)
    a.tap('scan')
    r.until('the scan ends', lambda: a.has('scan') and a.shows('vulnerabilities') and line('Review: Update gull'), 60)
    a.picture('dashboard')

    # The project that was looked at last has nothing to do with the line that is pressed next.
    a.tap('nav-1')
    a.tap(key_of('proj-', 'whelk'))
    r.until('whelk is selected', lambda: named('title') == 'Open whelk')
    follow('Look: barnacle and urchin')
    r.until('the list of projects opens', lambda: a.has('title'))
    a.picture('look')
    r.check('a line about two projects shows these two', listed() == {'barnacle', 'urchin'}, listed())
    r.check('and beside them one of the two', named('title') in ('Open barnacle', 'Open urchin'), named('title'))
    a.tap('filter-0')
    r.until('All shows every project again', lambda: listed() == everyone)

    # Lines about one project.
    follow('Look: cockle')
    r.until('a line about one project opens its Git tab', lambda: a.has('tab-2') and a.shows('Second'))
    follow('Review: Update gull in tidepool')
    r.until('a vulnerable package opens in Patches', lambda: a.shows('Steals chips') and a.has('in-0'))

    # Numbers. Each says how many, and shows as many.
    for what, who in (('uncommitted', {'barnacle', 'urchin'}), ('to push', {'cockle'})):
        said = number(what)
        r.check(f'{what} counts them', said == f'{len(who)} {what}', said)
        r.until(f'{what} shows them', lambda: listed() == who)
    number('vulnerabilities')
    r.until('vulnerabilities leads to Security', lambda: a.shows('Nothing selected'))
    number('updates')
    r.until('updates leads to Patches, with nothing selected', lambda: a.has('pack-0') and not a.shows('Steals chips'))
    number('overrides')
    r.until('overrides leads to Security', lambda: a.shows('forced versions'))
    a.tap('nav-1')
    r.until('Projects in the sidebar shows every project', lambda: listed() == everyone)

    # What runs.
    home()
    cell = key_of('cell-', 'limpet')
    a.tap(cell)
    r.until('a project opens itself', lambda: a.shows(f"Stopped, uses port {ports['limpet']}"))
    a.tap('start')
    r.until('it runs', lambda: web(ports['limpet']))
    home()
    r.until('and is listed as running', lambda: key_of('run-', 'limpet'))
    said = number('running')
    r.check('running counts it', said == '1 of 6 running', said)
    r.until('running shows it', lambda: listed() == {'limpet'})
    home()
    stop = next(k for k in keys('stop-'))
    r.check('Stop names it', named(stop) == 'Stop limpet', named(stop))
    a.tap(stop)
    r.until('Stop stops it', lambda: web(ports['limpet']) is None)
    r.until('and nothing runs', lambda: a.shows('Nothing is running.'))

    # The cards below, and the buttons above.
    for key, says in (('machine', 'Housekeeping'), ('sizes', 'Largest step')):
        home()
        a.tap(key)
        r.until(f'{key} leads to {says}', lambda: a.shows(says))
    home()
    recent = key_of('recent-', 'Stopped')
    a.tap(recent)
    r.until('recent activity opens that entry', lambda: a.shows('Stopped') and not a.has('dash'))
    home()
    a.tap('add-project')
    r.until('Add project opens the form', lambda: a.has('find-projects'))

    # What was dealt with goes away, and one that is new comes.
    r.git(r.work / 'barnacle', 'commit', '-qam', 'Done')
    home()
    a.tap('refresh')
    r.until('only the other is left', lambda: line('Look: urchin') and not line('Look: barnacle'))
    a.tap(line('Look: urchin'))
    r.until('which now opens its Git tab', lambda: a.has('tab-2') and a.has('file-tick-0'))
    shutil.move(r.work / 'whelk', r.work / 'gone')
    home()
    a.tap('refresh')
    r.until('a missing folder is said', lambda: line('Open: whelk'))
    a.picture('unreachable')
    a.tap(line('Open: whelk'))
    r.until('and opens that project', lambda: a.has('tab-0') and a.shows('whelk'))
    r.check('looking around changed nothing', r.git(shop, 'status', '--porcelain') == '', r.git(shop, 'status', '--porcelain'))
    shutil.move(r.work / 'gone', r.work / 'whelk')


def screens(r, light=False):
    """Every page and tab, wide and narrow, light and dark: nothing is cut off that a person needs."""
    r.npm()
    d, port = r.shop('tidepool')
    r.shop('a-project-with-quite-a-long-name-that-goes-on', lint=False)
    for name in ('barnacle', 'cockle'):
        r.add(*r.project(name))
    a = r.open()
    packages(a, 'tidepool')
    choose(a, 'gull')
    a.tap('update')
    a.see('Installed, not committed', 90)
    (d / 'server.js').write_text((d / 'server.js').read_text() + '// changed\n')
    (d / 'a file with a rather long name to see what happens to it.txt').write_text('new\n')
    a.tap('start')
    r.until('it runs', lambda: web(port))
    pages = {'dashboard': 'nav-0', 'projects': 'nav-1', 'patches': 'nav-2', 'security': 'nav-3', 'dependencies': 'nav-4', 'housekeeping': 'nav-12', 'logs': 'nav-5', 'terminal': 'nav-6', 'settings': 'nav-7', 'notifications': 'nav-8', 'help': 'nav-9'}
    tabs = {'overview': 0, 'project-logs': 1, 'git': 2, 'packages': 3, 'project-security': 6, 'project-settings': 4}
    a.tap('nav-12')
    r.until('Housekeeping has looked', lambda: a.shows('Looked'))
    cut, bad = {}, {}
    def look(name):
        # Until nothing moves and nothing is being read. Opening Patches scans all four projects: on a Windows virtual machine
        # that took from 6 s to more than 10 s, so this has as long as other waits for a scan.
        r.until(f'{name} is there', lambda: not a.do('tree')['tree']['animating'] and not a.shows('Reading the project'), 60)
        for e in a.all():
            if e.get('textCut'):
                cut.setdefault(name, set()).add(e['text'][:90])
        if a.warned:
            bad[name] = a.warned
    if light:
        a.tap('theme')
    for width in (900, 1200, 1440):
        a.do('window.resize', width=width, height=860)
        at = f"{width}-{'light' if light else 'dark'}"
        for name, key in pages.items():
            a.tap(key)
            look(f'{name}-{at}')
            a.picture(f'{name}-{at}')
        a.find('tidepool')
        for name, n in tabs.items():
            a.tap(f'tab-{n}')
            look(f'{name}-{at}')
            a.picture(f'{name}-{at}')
    (r.out / 'cut.txt').write_text('\n'.join(f'{k}: {sorted(v)}' for k, v in cut.items()))
    r.check('no layout warning on any of them', not bad, bad)
    # Names, folders and messages can be of any length. What UanOps says itself has to fit.
    theirs = (str(r.folder), 'a-project-with-quite', 'a file with a rather', 'npm audit: ')
    # A press on an entry in Logs shows its details in full.
    detail = 'gull from 1.0.0 to 1.0.1'
    cut = {k: [t for t in v if t != detail and not any(x in t for x in theirs)] for k, v in cut.items()}
    r.check('and no text of UanOps is cut off', not any(cut.values()), {k: v for k, v in cut.items() if v})
    a.tap('stop')
    r.until('it is stopped', lambda: web(port) is None)


def screens_light(r):
    """The same in the light theme."""
    screens(r, light=True)


# In the order of the plan. P0: a beta does not ship while one of these fails.
def wsl(r):
    """The helper in WSL: from an older version, damaged, and one that never answers."""
    d, port = r.project('tidepool')
    r.add(d, port)
    place = r.home / '.local/share/uanops/agent'
    helper, = place.glob('agent-*')
    good = helper.read_bytes()

    helper.rename(place / 'agent-0123456789abcdef')
    a = r.open()
    a.find('tidepool')
    a.see(f'Stopped, uses port {port}')
    r.check('an older helper makes way for the right one', [f.name for f in place.iterdir()] == [helper.name] and helper.read_bytes() == good)
    a.close()

    helper.unlink()
    helper.write_text('#!/bin/sh\necho "bad sector" >&2\nexit 1\n')
    helper.chmod(0o700)
    a = r.open()
    a.find('tidepool')
    r.until('a damaged helper is put right', lambda: a.shows(f'Stopped, uses port {port}'), 30)
    r.check('with a good copy', helper.read_bytes() == good)
    a.close()

    helper.unlink()
    helper.write_text('#!/bin/sh\nexec sleep 1000\n')
    helper.chmod(0o700)
    a = r.open()
    r.until('says that WSL does not answer', lambda: a.shows(f'{r.distro} does not answer'), 25)
    a.picture('no-answer')
    # WSL recovers: whatever held it up ends.
    helper.unlink()
    helper.write_bytes(good)
    helper.chmod(0o700)
    for pid, what in r.left().items():
        if 'sleep 1000' in what:
            kill(pid)
    r.until('and stops saying so when it does', lambda: not a.shows('does not answer'), 30)
    a.find('tidepool')
    a.see(f'Stopped, uses port {port}', 30)
    a.tap('start')
    r.until('everything works again', lambda: web(port))
    a.tap('stop')
    r.until('stop ends it', lambda: web(port) is None)



def imports(r):
    """Lists of projects from elsewhere: nothing looks at one that starts programs before someone agrees."""
    mark = r.folder / 'it-ran'
    plain, _ = r.project('tidepool')
    odd, _ = r.project('undertow')
    (odd / '.gitattributes').write_text('* filter=sneaky\n')
    r.git(odd, 'config', 'filter.sneaky.clean', f'sh -c "echo filter >> {mark}; cat"')
    (odd / 'server.js').write_text((odd / 'server.js').read_text() + '// changed\n')
    old = r.data.parent / 'hexops.config.json'
    one = lambda name, d: {'id': name, 'name': name.title(), 'path': str(d), 'port': free_port(), 'category': 'Work', 'scripts': {'dev': 'npm run dev'}}
    old.write_text(json.dumps({'projects': [one('tidepool', plain), one('undertow', odd), one('gone', r.work / 'gone')]}))
    file = windows_path(old) if r.distro else str(old)
    ids = lambda: sorted(p['id'] for p in r.registry())

    said = json.loads(r.uanops('projects', 'import', file, *r.at, '--json'))
    r.check('by command, only the clean one is added', said['added'] == ['tidepool'] and ids() == ['tidepool'], said)
    r.check('the others are named, with the reason', [(w['id'], bool(w['starts']), bool(w['problem'])) for w in said['waiting']] == [('undertow', True, False), ('gone', False, True)], said)
    r.uanops('projects', 'list', '--status')
    r.check('nothing of theirs ran', not mark.exists())
    r.uanops('projects', 'import', file, *r.at, '--trust')
    r.check('--trust adds them', ids() == ['gone', 'tidepool', 'undertow'], ids())
    if not r.distro:
        return

    # The same list, as the UanOps inside the distro has it.
    mark.unlink(missing_ok=True)
    theirs = r.saved('registry')
    for p in theirs['projects']:
        p['host'] = 'local'
    (r.kept / 'registry.json').write_text(json.dumps(theirs))
    (r.data / 'registry.json').unlink()
    a = r.open()
    a.see('Add your projects')
    a.tap(f'at-{r.distro}')
    a.tap('copy-list')
    a.see('2 projects are not added yet', 40)
    a.see('filter.sneaky.clean')
    a.see('there is no folder')
    a.picture('asked')
    r.check('the clean one is added, and nothing ran', ids() == ['tidepool'] and not mark.exists(), ids())
    r.check('nothing is ticked', not a.ticked('trust-undertow')[1])
    a.tap('add-waiting')
    a.see('Tick the folders you trust first.')
    a.tap('trust-undertow')
    a.tap('add-waiting')
    a.see('1 project is not added yet', 40)
    r.check('the one with a yes is added', ids() == ['tidepool', 'undertow'], ids())
    a.picture('added')
    a.tap('leave-waiting')
    a.find('undertow')
    r.check('the last stays out', ids() == ['tidepool', 'undertow'], ids())


def in_place(r):
    """A page is in its place at once. When its parts slid in from the page before it, a press on Add project could open a project."""
    for name in ('tidepool', 'undertow'):
        r.uanops('projects', 'add', r.project(name)[0], '--port', free_port(), *r.at)
    a = r.open()
    where = lambda: {e['key']: e['rect'] for e in a.all() if e.get('key') in ('add-project', 'details', 'title')}
    for start in ('nav-2', 'nav-5', 'nav-7', 'tidepool'):
        a.find(start) if start == 'tidepool' else a.tap(start)
        # Whatever still moves there has come to rest.
        time.sleep(1)
        a.do('input', type='tap', key='nav-1')
        seen, end = [], time.monotonic() + 1
        while time.monotonic() < end:
            if (now := where()).keys() >= {'add-project', 'details', 'title'}:
                seen.append(now)
        r.check(f'nothing slides on the way from {start} to Projects', len(seen) > 2 and all(s == seen[-1] for s in seen), (len(seen), seen[:1], seen[-1:]))


def live_site(r):
    """A finished project whose site is still online: it is not archived before the person says what becomes of the site, and one that stays online is watched."""
    npm = r.npm()
    r.shop('undertow')
    d, port = r.shop('tidepool')
    (d / '.gitignore').write_text('node_modules\n.vercel\n')
    r.git(d, 'commit', '-qam', 'Ignore')
    (d / '.vercel').mkdir()
    (d / '.vercel/project.json').write_text(json.dumps({'projectId': 'prj_1', 'orgId': 'team_1', 'projectName': 'tidepool'}))
    url, asked = r.folder / 'online.txt', r.folder / 'asked.txt'
    url.write_text('https://tidepool.example')
    tool = r.home / 'bin/vercel'
    tool.parent.mkdir()
    stand_in(tool, f"""#!/bin/sh
echo "$*" >> "{asked}"
case "$*" in
'teams list --json') echo '{{"teams": [{{"id": "team_1", "slug": "me"}}], "pagination": {{"next": null}}}}';;
'project list --json --scope me') echo '{{"projects": [{{"id": "prj_1", "name": "tidepool", "latestProductionUrl": "'"$(cat "{url}")"'"}}], "pagination": {{"next": null}}}}';;
'ls --json') echo '{{"deployments": []}}';;
*) exit 1;; esac
""")
    r.env['PATH'] = f'{tool.parent}{os.pathsep}' + r.env['PATH']
    with open(r.home / '.profile', 'a') as f:
        f.write(f'export PATH="{tool.parent}:$PATH"\n')
    r.uanops('settings', 'set', 'vercel', 'on')
    safe = r.folder / 'safe'

    a = r.open()
    a.find('tidepool')
    a.tap('archive')
    a.see('Its site is online')
    r.check('it says where', a.shows('https://tidepool.example stays online'))
    a.tap('backup-to')
    a.type(str(safe))
    a.press('Enter')
    r.until('it has looked again', lambda: not a.shows('Looking again') and a.has('archive-keep'))
    a.picture('online')
    where = a.still('archive-go')
    r.check('it does not go on without a choice', not a.can('archive-go'))
    url.write_text('')
    a.tap('archive-look')
    a.see('Its site is not online')
    url.write_text('https://tidepool.example')
    a.tap('archive-go')
    a.tap('archive-go')
    a.see('Its site is online', 60)
    r.check('one that went online meanwhile is noticed', d.exists() and len(r.registry()) == 2)
    a.close()

    a = r.open()
    a.find('tidepool')
    a.tap('archive')
    a.see('Its site is online')
    a.tap('backup-to')
    a.type(str(safe))
    a.press('Enter')
    r.until('it has looked again', lambda: not a.shows('Looking again') and a.has('archive-keep'))
    a.tap('archive-keep')
    r.check('the choice moves no button', a.still('archive-go') == where)
    a.tap('archive-go')
    a.see('Really remove the folder?')
    a.tap('archive-go')
    a.see('is archived in', 60)
    r.check('the folder is gone', not d.exists())
    a.see('Online at https://tidepool.example')
    a.see('gull 1.0.0 (high)', 30)
    a.picture('watched')
    entry, = json.loads(r.uanops('projects', 'archived', '--json'))
    at, saved = entry['at_ms'], r.data / 'archives.json'
    r.check('only names and versions are kept', set(entry['online']) == {'is', 'url', 'versions', 'blind', 'tried_ms', 'checked_ms', 'problem', 'found'}, entry['online'])
    r.check('Vercel was only asked for lists', set(asked.read_text().splitlines()) <= {'teams list --json', 'project list --json --scope me', 'ls --json'}, asked.read_text())
    a.tap('nav-0')
    a.see('gull in tidepool, archived but online')
    a.picture('dashboard')
    a.close()

    # A day later, with scans turned off, and something became known since.
    now = json.loads(saved.read_text())
    w = now['archives'][0]['online']
    w['checked_ms'] = w['tried_ms'] = w['checked_ms'] - 25 * 3600_000
    w['found'] = []
    saved.write_text(json.dumps(now))
    r.uanops('schedule', 'run')
    entry, = json.loads(r.uanops('projects', 'archived', '--json'))
    r.check('it is looked up daily', [k['package'] for k in entry['online']['found']] == ['gull'], entry['online'])
    r.check('and that is news', 'in the archived tidepool that is online' in r.uanops('activity'), r.uanops('activity'))

    # No answer is not a clean one.
    npm.server.shutdown()
    npm.server.server_close()
    a = r.open()
    a.tap('nav-1')
    a.tap('filter-archived')
    a.tap(f'archived-check-{at}')
    a.see('and no answer since', 60)
    r.check('what was known stays', a.shows('gull 1.0.0 (high)') and not a.shows('No known vulnerability'))
    a.picture('no-answer')
    a.tap(f'archived-down-{at}')
    a.see('Really stop watching?')
    a.tap(f'archived-down-{at}')
    a.see('Not online, you said')
    r.check('it is not watched any more', json.loads(r.uanops('projects', 'archived', '--json'))[0]['online']['is'] == 'no')


def vercel(r):
    """A folder that is not linked to Vercel: UanOps says so, and links it. A stand-in answers for `vercel`."""
    d, port = r.project('tidepool')
    other, other_port = r.project('sandbar')
    r.add(d, port)
    r.add(other, other_port)
    asked, signed = r.folder / 'asked.txt', r.folder / 'signed-in'
    team = lambda n: {'id': f'team_{n}', 'slug': f'team-{n}', 'name': f'Team {n}', 'plan': 'hobby', 'current': n == 2}
    site = lambda n, name: {'id': f'prj_{n}', 'name': name, 'latestProductionUrl': f'https://{name}.example', 'updatedAt': 1}
    said = {
        'teams list --json': {'teams': [team(1), team(2)], 'pagination': {'count': 2, 'next': None}},
        'project list --json --scope team-2': {'projects': [site(1, 'atlas'), site(2, 'reef')], 'pagination': {'count': 2, 'next': 77}},
        'project list --json --scope team-2 --next 77': {'projects': [site(3, 'tidepool')], 'pagination': {'count': 1, 'next': None}},
        'project list --json --scope team-1': {'projects': [site(4, 'sandbar-site')], 'pagination': {'count': 1, 'next': None}},
        'ls --json': {'deployments': [{'url': 'tidepool-1.vercel.app', 'state': 'READY', 'target': 'production', 'createdAt': int(time.time() * 1000) - 7200_000, 'meta': {'githubCommitMessage': 'High water'}}]},
    }
    tool = r.home / 'bin/vercel'
    tool.parent.mkdir()
    cases = ''.join(f"'{k}') cat <<'END'\n{json.dumps(v)}\nEND\n;;\n" for k, v in said.items())
    stand_in(tool, f'#!/bin/sh\necho "$*" >> "{asked}"\nif [ ! -e "{signed}" ]; then echo "Error: not logged in" >&2; exit 1; fi\ncase "$*" in\n{cases}*) echo "Error: $*" >&2; exit 1;; esac\n')
    r.env['PATH'] = f'{tool.parent}{os.pathsep}' + r.env['PATH']
    with open(r.home / '.profile', 'a') as f:
        f.write(f'export PATH="{tool.parent}:$PATH"\n')
    before, status = contents(d), r.git(d, 'status', '--porcelain')

    a = r.open()
    a.find('tidepool')
    a.see('Needs attention')
    r.check('nothing about Vercel while it is off', not a.has('link-vercel') and not asked.exists())
    a.close()
    r.uanops('settings', 'set', 'vercel', 'on')
    a = r.open()
    a.find('tidepool')
    a.see('Not linked')
    r.check('Vercel is not asked before a press', not asked.exists())
    a.picture('unlinked')
    a.tap('link-vercel')
    a.see('Vercel is not signed in')
    a.picture('not-signed-in')
    signed.write_text('')
    a.tap('link-vercel')
    a.see('Which one is it?')
    a.see('tidepool.example')
    names = [k for k in a.named('site-')]
    r.check('all parts of the list, the same name first', a.has('site-atlas') and a.has('site-reef') and a.place('site-tidepool')[1] < a.place('site-atlas')[1], names)
    a.picture('choose')
    a.tap('team-1')
    r.until('the other team has its own', lambda: a.has('site-sandbar-site') and not a.has('site-tidepool'))
    a.tap('team-0')
    a.tap('site-tidepool')
    r.until('the tab appears by itself', lambda: a.has('tab-5'))
    r.check('nothing says it is not linked', not a.has('link-vercel'))
    r.check('to the right one', json.loads((d / '.vercel/project.json').read_text()) == {'projectId': 'prj_3', 'orgId': 'team_2', 'projectName': 'tidepool'})
    r.check('Git sees nothing of it', r.git(d, 'status', '--porcelain') == status)
    r.check('no other file is there or changed', {k: v for k, v in contents(d).items() if '.vercel' not in str(k)} == before)
    a.tap('tab-5')
    a.see('High water')
    a.picture('deploys')
    r.check('Vercel was only asked for lists', all(x in said for x in asked.read_text().splitlines()), asked.read_text())

    a.find('sandbar')
    a.tap('not-on-vercel')
    r.until('Not on Vercel hides it', lambda: not a.has('link-vercel'))
    r.check('and is kept', [p.get('not_on_vercel', False) for p in r.registry()] == [False, True])
    r.check('by command, a name in the list links', 'Linked' in r.uanops('vercel', 'link', 'sandbar', 'sandbar-site'))
    r.check('to that team', json.loads((other / '.vercel/project.json').read_text())['orgId'] == 'team_1')


def in_backup(file):
    """Every file of the project in a backup, as any other program reads it."""
    if file.suffix == '.zip':
        with zipfile.ZipFile(file) as z:
            all_ = {n: z.read(n) for n in z.namelist() if not n.endswith('/')}
    else:
        with tarfile.open(file) as t:
            all_ = {m.name: t.extractfile(m).read() for m in t if m.isfile()}
    return {n.removeprefix('project/'): hashlib.sha256(b).hexdigest() for n, b in all_.items() if n.startswith('project/')}


def backup(r):
    """Save a project with all that Git does not have, free up space, and bring it back. A stranger's backup is asked about."""
    r.npm()
    d, port = r.shop('tidepool')
    (d / '.gitignore').write_text('node_modules\n.env\n')
    r.git(d, 'commit', '-qam', 'Ignore')
    (d / 'server.js').write_text((d / 'server.js').read_text() + '// put aside\n')
    r.git(d, 'stash', '-q')
    (d / '.env').write_text('API_KEY=not-to-be-lost\n')
    (d / 'idea.txt').write_text('not committed\n')
    # Below a megabyte it is not worth leaving out.
    fill(d / 'node_modules/.cache')
    safe = r.folder / 'safe'
    safe.mkdir()
    kept = lambda: {k: v for k, v in contents(d).items() if not k.startswith('node_modules/')}
    same = lambda a, b: {k: v for k, v in a.items() if k != '.git/index'} == {k: v for k, v in b.items() if k != '.git/index'}
    before = kept()

    a = r.open()
    a.find('tidepool')
    a.tap('back-up')
    a.see('because the repository has no remote')
    r.check('says what is only here', all(a.shows(x) for x in ('1 stash', '1 file not committed', '1 file with variables')) or a.shows('1 stash, 1 file not committed, 1 file with variables'), a.texts())
    r.check('and what it leaves out', a.shows('which can be made again: node_modules'))
    r.check('nothing is deleted unless I say so', a.ticked('backup-env')[1] and not a.ticked('backup-free')[1])
    a.picture('looked')
    where = a.still('backup-go')
    a.tap('backup-go')
    a.see('Choose the folder for the backup first')
    r.check('the button stays under the pointer when something is said', a.still('backup-go') == where, (where, a.still('backup-go')))
    a.tap('backup-to')
    a.type(str(safe))
    a.press('Enter')
    r.until('it looks at the folder', lambda: a.can('backup-go') and not a.shows('Choose the folder for the backup first') and (r.distro or a.shows('on the same disk as the project')))
    r.check('and the button is where it was', a.still('backup-go') == where, (where, a.still('backup-go')))
    a.picture('same-disk')
    a.tap('backup-go')
    a.see('Saved,', 40)
    a.picture('saved')
    first, = safe.iterdir()
    r.check('it is a .tar.gz with every file, also those Git does not have', first.name.endswith('.tar.gz') and same(in_backup(first), before), sorted(set(before) ^ set(in_backup(first))))
    r.check('the project is as it was', same(kept(), before) and (d / 'node_modules').exists())
    a.tap('backup-done')
    if not r.distro:
        r.until('the folder is remembered', lambda: r.saved('settings').get('backups') == str(safe))

    # As a zip, without passwords, and freeing space.
    a.tap('back-up')
    a.tap('backup-zip')
    if r.distro:
        a.tap('backup-to')
        a.type(str(safe))
    a.tap('backup-env')
    a.tap('backup-free')
    a.picture('zip')
    a.tap('backup-go')
    a.see('Freed', 40)
    second, = (f for f in safe.iterdir() if f != first)
    r.check('a .zip without the variables', second.suffix == '.zip' and same(in_backup(second), {k: v for k, v in before.items() if k != '.env'}), second)
    r.check('only what can be made again is gone', not (d / 'node_modules').exists() and same(kept(), before))
    a.tap('backup-done')

    def look_at(file, to):
        a.tap('nav-1')
        a.tap('add-project')
        if r.distro:
            a.tap(f'at-{r.distro}')
        a.tap('restore')
        where = a.still('restore-read')
        a.tap('restore-read')
        a.see('Choose the backup first')
        r.check('Look at it stays where it is when something is missing', a.still('restore-read') == where, (where, a.still('restore-read')))
        a.tap('backup-file')
        a.type(str(file))
        a.tap('restore-read')
        a.see('by UanOps')
        a.tap('restore-to')
        a.press('a', cmd=True)
        a.type(str(to))
        a.picture(f'found-{to.name}')
        a.tap('restore-go')

    full = r.work / 'full'
    full.mkdir()
    (full / 'mine.txt').write_text('mine\n')
    look_at(first, full)
    r.until('a folder with something in it is refused', lambda: a.has('restore-go') and any('empty' in t and 'full' in t for t in a.texts()))
    r.check('and left alone', [f.name for f in full.iterdir()] == ['mine.txt'])
    a.tap('restore-cancel')

    again = r.work / 'again'
    look_at(first, again)
    r.until('it is added and says what to do next', lambda: a.has('back-install'), 40)
    a.picture('restored')
    r.check('every file is back', same(contents(again), before), sorted(set(before) ^ set(contents(again))))
    r.check('with the stash and what was not committed', r.git(again, 'stash', 'list') == r.git(d, 'stash', 'list') != '' and r.git(again, 'status', '--porcelain') == '?? idea.txt')
    old, new = r.registry()
    r.check('it has a port of its own', old['port'] == port != new['port'] and new['path'] == str(again), new)
    a.tap('back-install')
    r.until('its packages are installed', lambda: (again / 'node_modules/gull/package.json').exists() and a.shows('Reinstalled'), 90)
    r.check('in the version it had', installed(again, 'gull') == '1.0.0')

    # What someone else could have put in.
    mark = r.folder / 'it-ran'
    hook = d / '.git/hooks/pre-commit'
    hook.parent.mkdir(exist_ok=True)
    hook.write_text(f'#!/bin/sh\necho hook >> "{mark}"\n')
    hook.chmod(0o755)
    r.uanops('projects', 'backup', 'tidepool', '--to', safe, '--yes')
    new = [f for f in safe.iterdir() if f.is_file() and f not in (first, second)]
    r.check('that is one more file', len(new) == 1, new)
    third, = new
    odd = r.work / 'odd'
    look_at(third, odd)
    a.see('the Git hook pre-commit', 40)
    a.picture('asks')
    a.tap('restore-keep')
    a.see('Say that you trust this backup first')
    r.check('it is not in the list without an answer', len(r.registry()) == 2)
    a.tap('restore-discard')
    a.see('Really delete it?')
    r.check('it asks once more', odd.exists())
    a.tap('restore-discard')
    r.until('nothing of it is left', lambda: a.shows('Nothing was restored') and not odd.exists())
    a.tap('restore-go')
    a.see('the Git hook pre-commit', 40)
    a.tap('trust-backup')
    a.tap('restore-keep')
    r.until('with a yes it is added', lambda: len(r.registry()) == 3 and a.has('back-install'), 40)
    r.check('and nothing of it ran', not mark.exists())
    a.tap('nav-5')
    a.see('Restored tidepool')

    # A damaged one.
    # In the middle of what a file holds: a zip has names and dates twice, and damage to the copy nobody reads changes nothing.
    with zipfile.ZipFile(second) as z:
        entry = max(z.infolist(), key=lambda e: e.compress_size)
    bad = bytearray(second.read_bytes())
    bad[entry.header_offset + 30 + len(entry.filename.encode()) + entry.compress_size // 2] ^= 255
    second.write_bytes(bad)
    look_at(second, r.work / 'broken')
    r.until('a damaged file is refused', lambda: a.has('restore-go') and a.shows('damaged'), 40)
    r.check('and leaves nothing', sorted(f.name for f in r.work.iterdir()) == ['again', 'full', 'odd', 'tidepool'], list(r.work.iterdir()))


def archive(r):
    """Put a finished project away and bring it back. What runs is refused, and one that was cut off can be settled."""
    r.npm()
    d, port = r.shop('tidepool')
    (d / '.gitignore').write_text('node_modules\n.env\n')
    r.git(d, 'commit', '-qam', 'Ignore')
    (d / '.env').write_text('API_KEY=not-to-be-lost\n')
    (d / 'idea.txt').write_text('not committed\n')
    fill(d / 'node_modules/.cache')
    # What a link among the installed packages leads to is somebody else's.
    keep = r.folder / 'keep'
    keep.mkdir()
    (keep / 'mine.txt').write_text('mine\n')
    link(d / 'node_modules/linked', keep)
    safe = r.folder / 'safe'
    kept = lambda: {k: v for k, v in contents(d).items() if not k.startswith('node_modules/') and k != '.git/index'}
    before = kept()
    aside = d.with_name('tidepool.uanops-archiving')

    a = r.open()
    a.find('tidepool')
    a.tap('start')
    r.until('it runs', lambda: web(port))
    a.see(f'Running on port {port}')
    a.tap('archive')
    a.see('It cannot be archived now')
    r.check('not while it runs', a.shows('Stop it first') and not a.has('archive-go'))
    a.picture('runs')
    a.tap('stop')
    r.until('it is stopped', lambda: web(port) is None)
    a.see('Stopped, uses port')
    # It looks again by itself after the stop.
    a.see('with everything in it')
    r.check('it names the folder and the variables', a.shows(str(d)) and a.shows('.env'))
    a.tap('backup-to')
    a.type(str(safe))
    a.press('Enter')
    r.until('it warns about the place', lambda: a.can('archive-offline') and not a.shows('Looking again') and (a.shows('inside WSL') or a.shows('on the same disk as the project')))
    a.picture('looked')
    where = a.still('archive-go')
    r.check('not before it is said whether the site is online', a.shows('Is it online anywhere?') and not a.can('archive-go'))
    a.tap('archive-offline')
    r.check('the answer moves no button', a.still('archive-go') == where)
    a.tap('archive-go')
    a.see('Really remove the folder?')
    r.check('it asks once more, in the same place', a.still('archive-go') == where and kept() == before and not safe.exists())
    a.picture('sure')
    a.tap('archive-go')
    a.see('is archived in', 60)
    a.picture('archived')
    file, = safe.iterdir()
    r.check('the folder is gone, under both names', not d.exists() and not aside.exists())
    r.check('the project is not in the list', r.registry() == [])
    r.check('the archive has every file', {k: v for k, v in in_backup(file).items() if k != '.git/index'} == before, sorted(set(before) ^ set(in_backup(file))))
    r.check('what a link led to is still there', (keep / 'mine.txt').read_text() == 'mine\n')
    entry, = json.loads(r.uanops('projects', 'archived', '--json'))
    r.check('the command lists it too', entry['state'] == 'here' and entry['file'] == str(file), entry)

    hidden = file.with_name('moved.tar.gz')
    file.rename(hidden)
    a.close()
    a = r.open()
    a.tap('show-archived')
    a.see('The file is not there any more')
    a.picture('gone')
    hidden.rename(file)
    a.tap(f'archive-restore-{entry["at_ms"]}')
    a.see('by UanOps')
    a.picture('restore')
    a.tap('restore-go')
    r.until('it is back', lambda: a.has('back-install'), 40)
    r.check('every file is as it was', kept() == before, sorted(set(before) ^ set(kept())))
    r.check('with its port', [p['port'] for p in r.registry()] == [port])
    r.check('and it is not archived any more', json.loads(r.uanops('projects', 'archived', '--json')) == [] and file.exists())
    a.close()

    # As a crash leaves it, before the project was out of the list.
    going = {**entry, 'going': 'aside'}
    del going['state']
    saved = r.data / 'archives.json'
    def cut_off(step):
        now = json.loads(saved.read_text())
        now['archives'] = [{**going, 'going': step}]
        saved.write_text(json.dumps(now))
        def put_aside():
            try:
                d.rename(aside)
                return True
            except PermissionError:
                # Windows renames no folder while something looks at a file in it, as a virus scan does for a moment.
                if not HERE:
                    raise
        r.until('the project is as the crash left it', put_aside)
    cut_off('aside')
    # Something else holds the project for a moment, just when UanOps looks for the first time. A program on Windows does
    # not see a lock from here.
    with open(r.data / 'patches' / f'{entry["id"]}.lock', 'w') as lock:
        if not r.distro:
            hold(lock)
        a = r.open()
        if not r.distro:
            time.sleep(3)
            r.check('one that is worked on is not called cut off', not a.has('notice'))
    a.see('was cut off')
    r.check('nothing is done by itself', aside.exists() and not d.exists())
    a.tap('nav-1')
    a.tap('filter-archived')
    a.see('Nothing was deleted')
    a.picture('cut-off')
    a.tap(f'archive-back-{entry["at_ms"]}')
    r.until('the folder has its name back', lambda: d.exists() and not aside.exists())
    r.check('with every file', kept() == before)
    a.close()

    # And after it.
    cut_off('clearing')
    registry = r.data / 'registry.json'
    empty = json.loads(registry.read_text())
    empty['projects'] = []
    registry.write_text(json.dumps(empty))
    a = r.open()
    a.tap('show-archived')
    finish = f'archive-finish-{entry["at_ms"]}'
    a.tap(finish)
    a.see('Really delete what is left?')
    r.check('not before a second press', aside.exists())
    a.tap(finish)
    r.until('the rest is deleted', lambda: not aside.exists(), 40)
    r.until('and it is simply archived', lambda: a.has(f'archive-restore-{entry["at_ms"]}'))
    r.check('the archive is untouched', file.exists() and (keep / 'mine.txt').exists())
    a.picture('finished')


def search(r):
    """Who has a package or a vulnerability: by number, from the search box, as a command, and the update for what is ticked."""
    r.npm()
    tide, _ = r.shop('tidepool')
    reef, _ = r.shop('reef')
    mussel, _ = r.shop('mussel')
    r.sh('npm', 'install', '--no-audit', '--no-fund', 'gull@1.0.1', cwd=mussel)
    r.git(mussel, 'commit', '-qam', 'Newer gull')
    for name in ('cockle', 'whelk'):
        d, port = r.project(name)
        # Without a lockfile nobody can tell what is in it, however often it is scanned.
        if name == 'cockle':
            r.sh('npm', 'install', '--no-audit', '--no-fund', cwd=d)
        r.add(d, port)
    r.uanops('patches', 'scan', 'tidepool', 'reef', 'mussel', 'cockle', 'whelk')
    number = 'GHSA-gull-gull-gull'

    said = json.loads(r.uanops('packages', 'find', number, '--json'))
    who = {h['project']: h['standing'] for h in said['vulnerability']['projects']}
    r.check('the command tells affected, not affected and unknown apart', who == {'tidepool': 'affected', 'reef': 'affected', 'mussel': 'not_affected', 'whelk': 'unknown'}, who)
    r.check('and never calls a number clean that it does not know', 'does not show that no project is affected' in r.uanops('packages', 'find', 'CVE-1999-1'))

    a = r.open()
    a.press('k', cmd=True)
    a.type(number.lower())
    r.until('the search box offers to look for it', lambda: a.shows('Which projects have GHSA-GULL-GULL-GULL'))
    a.press('Enter')
    a.see('2 affected, 1 unknown, 1 with a version that is not affected, 1 without the package')
    a.see('Its scan is not complete')
    a.picture('vulnerability')
    r.check('both that are affected are ticked', a.ticked('choose-tidepool')[1] and a.ticked('choose-reef')[1])
    r.check('the others have no box', not a.has('choose-mussel') and not a.has('choose-whelk'))
    a.tap('choose-reef')
    r.until('one can be unticked', lambda: a.shows('Update in 1 project'))
    a.tap('several')
    r.until('it asks once more', lambda: a.shows('Really'))
    r.check('and has changed nothing yet', installed(tide, 'gull') == '1.0.0')
    a.tap('several')
    r.until('the ticked one is updated', lambda: installed(tide, 'gull') == '1.0.1', 90)
    r.until('and no longer affected', lambda: a.shows('1 affected'), 90)
    r.check('the other is as it was', installed(reef, 'gull') == '1.0.0' and r.git(reef, 'status', '--porcelain') == '')
    a.picture('updated')

    a.press('k', cmd=True)
    a.type('kelp')
    r.until('the search box finds packages', lambda: a.shows('Package kelp, in 3 projects'))
    a.press('Enter')
    a.see('Newest version 1.1.0')
    a.see('Not known for certain')
    r.check('a routine update waits for a tick', not a.ticked('choose-reef')[1] and not a.has('several'))
    a.tap('choose-reef')
    r.until('and is offered then', lambda: a.shows('Update in 1 project'))
    a.picture('package')


ALL = {'first-start': first_start, 'imports': imports, 'vercel': vercel, 'in-place': in_place, 'bare': bare, 'run': run, 'crash': crash, 'fresh-clone': fresh_clone, 'reopen': reopen, 'update': update, 'broken-update': broken_update, 'scripts': scripts, 'own-edits': own_edits, 'interrupted': interrupted, 'git': git, 'blocked': blocked, 'housekeeping': housekeeping, 'backup': backup, 'copies': copies, 'archive': archive, 'live-site': live_site, 'secrets': secrets, 'held': held, 'held-override': held_override, 'held-inside': held_inside, 'comes-along': comes_along, 'alarms': alarms, 'needed': needed, 'new-tool': new_tool, 'early': early, 'tools': tools, 'search': search, 'needs': needs, 'dashboard': dashboard, 'screens': screens, 'screens-light': screens_light}
# Only with --windows.
WINDOWS = {'wsl': wsl}
# Left out when the tests run on Windows itself, with the reason.
_PATH = 'on Windows UanOps adds the PATH in the registry to its own, so a test cannot hide or add a program without changing the settings of the computer'
NOT_ON_WINDOWS = {'bare': _PATH, 'needs': _PATH}
