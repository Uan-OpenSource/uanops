#!/usr/bin/env python3
"""Runs the journeys on another computer with Windows, over SSH, with projects in Windows folders. See README.md in this folder.

Usage: UANOPS_WINDOWS_VM='-i ~/.ssh/key me@address' python3 tests/e2e/vm.py [--no-build] [what run.py takes]

Someone has to be signed in there: the windows open on that desktop, because one that is started over SSH alone is never drawn.
It needs Python, Node.js and Git there. Everything stays in the folder `uanops-e2e` of that person, and nothing is installed."""
import io, os, shlex, shutil, subprocess, sys, tarfile, time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXE = ROOT / 'target/x86_64-pc-windows-msvc/debug/uanops.exe'
TASK = 'UanOps e2e'


def command():
    """How the computer that UANOPS_WINDOWS_VM names is reached, or nothing without it."""
    where = os.environ.get('UANOPS_WINDOWS_VM')
    return where and ['ssh', '-o', 'BatchMode=yes', '-o', 'ServerAliveInterval=20', *(os.path.expanduser(x) for x in shlex.split(where))]


def main():
    ssh = command()
    if not ssh:
        sys.exit(__doc__)
    args = [a for a in sys.argv[1:] if a != '--no-build']

    def there(script, data=None, **more):
        # As one line of its own, so that what is sent along stays free for data.
        import base64
        code = base64.b64encode(("$ProgressPreference='SilentlyContinue'; $ErrorActionPreference='Stop'; " + script).encode('utf-16-le')).decode()
        return subprocess.run([*ssh, f'powershell -NoProfile -EncodedCommand {code}'], input=data, check=True, **more)

    if '--no-build' not in sys.argv:
        subprocess.run(['tools/build-windows.sh', '--debug'], cwd=ROOT, check=True)
    pack = io.BytesIO()
    with tarfile.open(fileobj=pack, mode='w:gz', compresslevel=1) as t:
        for f in subprocess.run(['git', 'ls-files', '-co', '--exclude-standard', 'tests/e2e', 'crates/uanops-core/src/tools/cve-lite.lock.json'], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split():
            t.add(ROOT / f, f)
        t.add(EXE, 'target/debug/uanops.exe')
    there("$d = Join-Path $HOME 'uanops-e2e'; if (Test-Path $d) { cmd /c rmdir /s /q $d }; New-Item -ItemType Directory $d | Out-Null")
    subprocess.run([*ssh, 'tar -xzf - -C uanops-e2e'], input=pack.getvalue(), check=True)
    line = subprocess.list2cmdline(args).replace("'", "''")
    there(f"""$d = Join-Path $HOME 'uanops-e2e'; $py = (Get-Command python -All | Where-Object Source -notlike '*WindowsApps*' | Select-Object -First 1).Source
Set-Content -Encoding ascii "$d\\go.cmd" "@cd /d %~dp0`r`n@`"$py`" -X utf8 -u tests\\e2e\\run.py --no-build {line} > log.txt 2>&1`r`n@(echo %errorlevel%)> done.txt"
$a = New-ScheduledTaskAction -Execute cmd.exe -Argument "/c `"$d\\go.cmd`""
$p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -Force -TaskName '{TASK}' -Action $a -Principal $p -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries) | Out-Null
Start-ScheduledTask -TaskName '{TASK}'""")
    code = None
    try:
        seen = 0
        while code is None:
            time.sleep(3)
            r = subprocess.run([*ssh, 'cd uanops-e2e & (if exist done.txt type done.txt) & echo ---- & type log.txt'], capture_output=True)
            head, _, log = r.stdout.decode('utf-8', 'replace').replace('\r', '').partition('----')
            log = log.split('\n', 1)[-1]
            sys.stdout.write(log[seen:])
            sys.stdout.flush()
            seen = max(seen, len(log))
            code = int(head) if head.strip() else None
        out = ROOT / 'out/e2e-windows'
        shutil.rmtree(out, ignore_errors=True)
        out.mkdir(parents=True)
        r = subprocess.run([*ssh, 'tar -cf - -C uanops-e2e/out/e2e .'], capture_output=True, check=True)
        with tarfile.open(fileobj=io.BytesIO(r.stdout)) as t:
            t.extractall(out, filter='data')
        print(f'Pictures and logs are in {out.relative_to(ROOT)}.')
    finally:
        there(f"Stop-ScheduledTask -TaskName '{TASK}'; Unregister-ScheduledTask -TaskName '{TASK}' -Confirm:$false")
    sys.exit(code)


if __name__ == '__main__':
    main()
