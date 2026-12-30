#!/usr/bin/env python3
"""Installs and uninstalls the Windows installer without questions, also while something holds on to the program. Run inside WSL.

It has a name of its own and a small program in place of UanOps, so a real installation is never touched.
Usage: tests/installer.py [another uanops.exe]     (for instance the real one)"""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SYSTEM = Path('/mnt/c/Windows/System32')
POWERSHELL = SYSTEM / 'WindowsPowerShell/v1.0/powershell.exe'
JOURNEY = r'''
param($Setup, $Data, $Yes)
$ErrorActionPreference = 'Stop'
$env:UANOPS_DATA_DIR = $Data
$name = 'UanOpsInstallerTest'
$dir = "$env:LOCALAPPDATA\Programs\$name"; $exe = "$dir\uanops.exe"
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$name"
$menu = "$([Environment]::GetFolderPath('Programs'))\$name.lnk"
$script:bad = 0
function Check($what, $ok) { if ($ok) { "  ok   $what" } else { $script:bad++; "  FAIL $what" } }
function There { @((Test-Path $exe), (Test-Path "$dir\uninstall.exe"), (Test-Path $key), (Test-Path $menu)) -join ' ' }
$all = 'True True True True'; $none = 'False False False False'
function Install($with = $Setup) { $p = Start-Process $with '/S' -Wait -PassThru; Check "it is installed" ($p.ExitCode -eq 0 -and (There) -eq $all) }
# The uninstaller goes on as a copy of itself, and Start-Process -Wait waits for that one too.
function Uninstall { Start-Process "$dir\uninstall.exe" '/S' -Wait }
# Like a virus scan: others may read and write it, not delete it.
function Hold($seconds) {
    $job = Start-Job { param($f, $s) $h = [IO.File]::Open($f, 'Open', 'Read', 'ReadWrite'); 'held'; Start-Sleep $s; $h.Close() } -ArgumentList $exe, $seconds
    while (-not (Receive-Job $job -Keep)) { Start-Sleep -Milliseconds 50 }
    $job
}
if ((Test-Path $key) -or (Test-Path $dir)) { "  FAIL something is left of an earlier test: $dir"; exit 1 }
foreach ($n in 1..4) { Install; Uninstall; Check "uninstalling leaves nothing, time $n" ((There) -eq $none -and -not (Test-Path $dir)) }
Install
$job = Hold 3; Uninstall
Check "held for three seconds, it is removed all the same" ((There) -eq $none -and -not (Test-Path $dir))
$job | Wait-Job | Remove-Job
Install
$job = Hold 60
# In place, so that how it ends can be seen.
$p = Start-Process "$dir\uninstall.exe" "/S _?=$dir" -Wait -PassThru
Check "held for longer, it says so (ended with $($p.ExitCode))" ($p.ExitCode -eq 4)
Check "and all of it stays, to be uninstalled later" ((There) -eq $all)
$job | Stop-Job; $job | Remove-Job -Force
Uninstall
Check "which then works" ((There) -eq $none -and -not (Test-Path $dir))

# The list and settings, with a name of their own too.
$kept = "$env:APPDATA\$name"
if (Test-Path $kept) { "  FAIL something is left of an earlier test: $kept"; exit 1 }
$bin = (New-Object -ComObject Shell.Application).NameSpace(10)
function Binned { @($bin.Items() | Where-Object { $_.Name -eq $name -and $_.ExtendedProperty('System.Recycle.DeletedFrom') -eq $env:APPDATA }) }
New-Item -ItemType Directory "$kept\logs" | Out-Null
Set-Content "$kept\registry.json" 'mine'; Set-Content "$kept\logs\one.log" 'a log'
Install; Uninstall
Check "without a question the list stays" ((Get-Content "$kept\registry.json") -eq 'mine' -and @(Binned).Count -eq 0)
Install $Yes
$h = [IO.File]::Open("$kept\logs\one.log", 'Open', 'Read', 'ReadWrite'); Uninstall; $h.Close()
Check "in use by another copy, all of it stays" ((Get-Content "$kept\registry.json") -eq 'mine' -and (Test-Path "$kept\logs\one.log") -and @(Binned).Count -eq 0)
Install $Yes; Uninstall
$b = @(Binned)
Check "with Yes it is in the Recycle Bin" (-not (Test-Path $kept) -and $b.Count -eq 1)
if ($b.Count -eq 1) {
    Check "with everything in it" ((Get-Content "$($b[0].Path)\registry.json") -eq 'mine' -and (Get-Content "$($b[0].Path)\logs\one.log") -eq 'a log')
    # Only this one, and the note that Windows keeps about it.
    $note = Join-Path (Split-Path $b[0].Path) ((Split-Path $b[0].Path -Leaf) -replace '^\$R', '$I')
    Remove-Item -Recurse -LiteralPath $b[0].Path; Remove-Item -LiteralPath $note -ErrorAction SilentlyContinue
}
if (Test-Path $kept) { Remove-Item -Recurse -LiteralPath $kept }
Check "and nothing of the test is left" (@(Binned).Count -eq 0 -and (There) -eq $none)
exit $script:bad
'''


def windows(path):
    return subprocess.run(['wslpath', '-w', path], capture_output=True, text=True, check=True).stdout.strip()


def main():
    program = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else SYSTEM / 'where.exe'
    temp = subprocess.run([SYSTEM / 'cmd.exe', '/c', 'echo %TEMP%'], cwd=SYSTEM, capture_output=True, text=True, check=True).stdout.strip()
    temp = subprocess.run(['wslpath', temp], capture_output=True, text=True, check=True).stdout.strip()
    with tempfile.TemporaryDirectory(prefix='uanops-installer-', dir=temp, ignore_cleanup_errors=True) as d:
        d = Path(d)
        (d / 'files').mkdir()
        (d / 'data').mkdir()
        shutil.copyfile(program, d / 'files/uanops.exe')
        for name in ('README', 'INSTALL', 'LICENSE', 'THIRD-PARTY-NOTICES'):
            (d / f'files/{name}.txt').write_text('For a test.\n')
        for setup, more in ('uanops-setup.exe', []), ('uanops-yes.exe', ['IDYES']):
            subprocess.run([ROOT / 'tools/build-installer.sh', '0.0.1', d / 'files', d / setup, 'UanOpsInstallerTest', *more], check=True)
        (d / 'journey.ps1').write_text(JOURNEY)
        env = os.environ | {'WSLENV': ''}
        return subprocess.run([POWERSHELL, '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', windows(d / 'journey.ps1'), windows(d / 'uanops-setup.exe'), windows(d / 'data'), windows(d / 'uanops-yes.exe')], cwd=SYSTEM, env=env).returncode


if __name__ == '__main__':
    sys.exit(main())
