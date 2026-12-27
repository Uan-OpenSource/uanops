#!/usr/bin/env python3
"""Clicks through the real UanOps window. See README.md in this folder."""
import argparse, concurrent.futures, contextlib, multiprocessing, os, shutil, subprocess, sys, tempfile, time, traceback
from pathlib import Path

import journeys
from ui import ROOT, SYSTEM, Run


def one(name, folder, out, binary, *windows):
    r, begun, error = Run(name, folder, out, binary, *windows), time.monotonic(), None
    try:
        (journeys.ALL | journeys.WINDOWS)[name](r)
    except Exception as e:
        # A check that failed has said so already.
        error = str(e)
        if not r.checks or r.checks[-1][1]:
            r.check('goes on to the end', False, error)
            (r.out / 'error.txt').write_text(traceback.format_exc())
    finally:
        r.end()
    return name, r.checks, time.monotonic() - begun


@contextlib.contextmanager
def windows_folder():
    """A new folder among the temporary files of Windows, where its programs start faster than from the distro."""
    temp = subprocess.run([f'{SYSTEM}/cmd.exe', '/c', 'echo %TEMP%'], cwd=SYSTEM, capture_output=True, text=True, check=True).stdout.strip()
    with tempfile.TemporaryDirectory(prefix='uanops-e2e-', ignore_cleanup_errors=True, dir=subprocess.run(['wslpath', temp], capture_output=True, text=True, check=True).stdout.strip()) as d:
        try:
            yield Path(d)
        finally:
            # Windows holds on to a program for a moment after it ended.
            for _ in range(20):
                shutil.rmtree(d, ignore_errors=True)
                if not Path(d).exists():
                    break
                time.sleep(.5)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('names', nargs='*', help=f'which ones; all without a name: {", ".join(journeys.ALL)}; with --windows also {", ".join(journeys.WINDOWS)}')
    p.add_argument('--times', type=int, default=1, help='how often each has to pass')
    p.add_argument('--jobs', type=int, help='how many at the same time: 5, or 2 with --windows')
    p.add_argument('--windows', action='store_true', help='the Windows program with projects in this WSL distro; its windows open on your desktop')
    p.add_argument('--no-build', action='store_true', help='take the program as it is')
    a = p.parse_args()
    every = journeys.ALL | (journeys.WINDOWS if a.windows else {})
    if unknown := set(a.names) - set(every):
        p.error(f'no journey is called {", ".join(sorted(unknown))}')
    # A path such as `\\wsl.localhost\Debian\`. The variable WSL_DISTRO_NAME is missing in some shells.
    distro = shutil.which('wslpath') and subprocess.run(['wslpath', '-w', '/'], capture_output=True, text=True).stdout.strip().strip('\\').split('\\')[-1]
    if a.windows and not distro:
        sys.exit('--windows only works inside WSL')
    if missing := [t for t in (*(() if a.windows else ('Xvfb',)), 'node', 'npm', 'git') if not shutil.which(t)]:
        sys.exit(f'Not installed: {", ".join(missing)}')
    if not a.no_build:
        subprocess.run(['tools/build-windows.sh', '--debug'] if a.windows else ['cargo', 'build', '--locked', '-q', '-p', 'uanops-app'], cwd=ROOT, check=True)
    out = ROOT / 'out/e2e'
    shutil.rmtree(out, ignore_errors=True)
    bad = []
    with tempfile.TemporaryDirectory(prefix='uanops-e2e-') as base, windows_folder() if a.windows else contextlib.nullcontext() as there:
        # A copy, so that a build meanwhile does not change what is tested.
        binary = Path(base) / 'uanops'
        if not a.windows:
            try:
                binary.hardlink_to(ROOT / 'target/debug/uanops')
            except OSError:
                shutil.copy2(ROOT / 'target/debug/uanops', binary)
        todo = [[n, Path(base) / f'{i}-{n}', out / (n if a.times == 1 else f'{n}-{i + 1}'), str(binary)] for i in range(a.times) for n in a.names or every]
        if a.windows:
            first = there / 'uanops.exe'
            shutil.copy(ROOT / 'target/x86_64-pc-windows-msvc/debug/uanops.exe', first)
            for i, t in enumerate(todo):
                # A name of its own, so that ending one never ends another, least of all that of the person who runs this.
                d = there / str(i)
                d.mkdir()
                t[3] = str(d / f'{there.name}-{i}.exe')
                os.link(first, t[3])
                shutil.copy(ROOT / 'tests/e2e/pipe.ps1', d)
                t += [distro, d]
        with concurrent.futures.ProcessPoolExecutor(a.jobs or (2 if a.windows else 5), mp_context=multiprocessing.get_context('spawn')) as pool:
            for f in concurrent.futures.as_completed([pool.submit(one, *t) for t in todo]):
                name, checks, took = f.result()
                failed = [c for c in checks if not c[1]]
                bad += [(name, *c) for c in failed]
                print(f'{"FAILED" if failed else "passed"} {name}: {len(checks) - len(failed)} of {len(checks)} checks, {took:.0f} s', flush=True)
    if bad:
        print(f'\n{len(bad)} failed. Pictures and logs are in {out.relative_to(ROOT)}.')
        for name, what, _, more in bad:
            print(f'- {name}: {what}{f": {more[:300]}" if more else ""}')
    sys.exit(bool(bad))


if __name__ == '__main__':
    main()
