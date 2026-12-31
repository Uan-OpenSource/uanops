# End-to-end tests

How this fits with the other tests: [docs/testing.md](../../docs/testing.md).

They click through the real UanOps window with invented projects, and check the result outside it too: files, Git, ports and processes.

```bash
python3 tests/e2e/run.py               # builds UanOps, then every journey, side by side
python3 tests/e2e/run.py git crash     # only these
python3 tests/e2e/run.py --times 3     # each three times, as before a release
python3 tests/e2e/run.py --windows     # the Windows program with projects in WSL; windows open on your desktop
python3 tests/e2e/vm.py                # the Windows program with projects in Windows folders, on another computer
```

Needs Linux with `Xvfb`, `node`, `npm`, `git` and Python 3.10 or newer. Pictures and logs are in `out/e2e/<journey>/`.

| Journey | What |
|---|---|
| `first-start` | Empty app, a folder of projects, the questions about packages and Git settings of others |
| `imports` | The list of the old HexOps, and with `--windows` that of a distro: what starts programs or cannot be checked waits for an answer |
| `vercel` | A folder that is not linked: saying so, choosing the project, what is written, hiding it. A stand-in answers for `vercel` |
| `bare` | A computer without Node.js and Git: both are installed while the first screen is open. The folder window |
| `needs` | A project needs a package manager that is not there, and is started once it is |
| `run` | Start, visit, output, restart, stop, a server that ignores the stop, a port in use |
| `crash` | A server dies by itself: the reason, dashboard, notifications, starting it again, dismissing it |
| `fresh-clone` | A project without its packages: starting it offers to install them first |
| `reopen` | Servers go on when the window is closed or killed, and are recognised |
| `update` | Scan, choose, checks before and after, trying it, a commit with only the files of the update |
| `broken-update` | What an update broke, undo byte for byte, an install that fails |
| `scripts` | A package that wants to run something when it is installed: nothing runs before an answer, allowing, undo, refusing |
| `own-edits` | Edits before, during and after an update, cancelling it |
| `interrupted` | UanOps is killed during an install: what goes on running, putting it back, edits made since |
| `git` | Choosing files, own message, a hook that refuses, no branch, push, a refused push, a secret that holds a push back |
| `blocked` | "Never push with a finding": a secret holds back a push by command and from the window |
| `housekeeping` | Only what was ticked and confirmed goes, never through a link, from what runs, or something of the person's |
| `backup` | A backup holds every file and is read by other programs, it comes back as it was, and one with programs, damage or a folder in use is held |
| `copies` | The list and settings are copied by themselves, and come back after the data folder was removed, without anything secret |
| `archive` | A finished project becomes one file and its folder goes, it comes back as it was, and one that runs or was cut off is held |
| `in-place` | A page is in its place at once, so that a press never hits what is only passing by |
| `live-site` | A finished project whose site is online: not archived without a choice, looked up daily when it stays online, and no answer is never a clean one |
| `dashboard` | Every number, line and button leads to the projects it names, and to no other |
| `secrets` | What `.env` files hold stays out of copied text, the activity log and what an assistant is told |
| `held` | New versions that Safe Chain holds back: marked before anyone tries them, offered once they are old enough |
| `held-inside` | An update takes an older version of what it brings along when the newest is too new |
| `comes-along` | What an update brings along is shown first, a known vulnerability too, and only the update that has to wait is left out |
| `held-override` | Fixing overrides leaves alone what fits, and never takes a version that Safe Chain still holds back |
| `needed` | Which overrides are still needed: tried on copies, and one that is not is removed with the checks |
| `new-tool` | A version of CVE Lite that is not two days old: shown with its day, installed early only after asking, and never when it is known malware |
| `alarms` | A false finding about an override: marked with a reason, reported without naming the project, and back when the override changes |
| `early` | A vulnerability that is published but not in the OSV database yet is shown, marked and counted like any other. What is said about overrides can be copied |
| `tools` | CVE Lite's database: download, use, a failed update, removing. A report, options that are typed, and port ranges for new projects |
| `search` | Who has a vulnerability or a package: affected, not affected or unknown, and the update for the projects ticked |
| `wsl` | Only with `--windows`: an older helper in WSL, a damaged one, and a WSL that does not answer |
| `screens`, `screens-light` | Every page and tab at three window widths, in both themes: nothing cut off or squeezed away |

## How it works

- `ui.py` starts the debug build with Rune's test socket (`--inspect-socket`) on a virtual screen. Release builds do not have that socket.
- Every journey has a folder of its own with its own home folder, data, projects, screen and ports. It never sees your projects, settings or Git identity, and npm and the release check are pointed at an address where nothing answers.
- Journeys with updates use `registry.py`, a small npm registry on this computer with invented packages. It can hold back a file, so that something can happen in the middle of an install. `UANOPS_REGISTRY_URL` points UanOps' own lookups at it.
- Every journey also fails when something panics, a process or port is left, or Rune reports something laid out past its edge or a list without any height.

## On Windows, with projects in WSL

`--windows` is run inside WSL, needs no `Xvfb`, and builds with `tools/build-windows.sh --debug`.

- The program and its data are in a new folder among Windows' temporary files. Each journey has a copy with a name of its own, so ending it can never end the UanOps you use.
- `pipe.ps1` hands the commands on to the window: from WSL a Windows pipe cannot be opened.
- The helper in WSL gets the home folder of the journey (`UANOPS_WSL_HOME`, which only debug builds look at). It never meets your helper, servers or project list.
- WSL starting from cold is not covered: that would end everything you run in it.

## On Windows, with projects in Windows folders

The journeys run on a Windows computer itself, for instance a virtual machine without WSL.

```bash
UANOPS_WINDOWS_VM='-i ~/.ssh/key me@address' python3 tests/e2e/vm.py [--no-build] [what run.py takes]
```

- `vm.py` builds the program here, sends it with the tests over SSH and starts `run.py` there as a scheduled task. Pictures and logs come back to `out/e2e-windows/`, which every run empties first.
- Two journeys run at the same time there. On a virtual machine with 4 processors, three at a time made steps take 2 to 3 times as long as alone, and some ran into their limits.
- That computer needs OpenSSH, Python, Node.js and Git. Someone has to be signed in: a window opened over SSH alone is never drawn.
- Everything stays in the folder `uanops-e2e` of that person and in `uanops-e2e-*` folders among the temporary files. Nothing is installed. Only one run at a time.
- `win.py` holds what only Windows needs: processes, the test pipe, links to folders, and `.exe` and `.cmd` files in front of stand-ins written for `sh`.
- Windows finds its own `explorer.exe` and `rundll32.exe` before anything on the PATH. A journey that needs a stand-in for them gets a folder of its own with UanOps and the stand-ins in it.
- The answer to typing or pressing comes with the next picture. A window that is not in front draws none when nothing changes to see, so such a time-out counts as arrived. Only for input, and only when the window says that it has nothing left to do.
- `tests/installer.py` can be tried there too: set `UANOPS_WINDOWS_VM` for it.

Left out there, by the runner, which prints the reason:

| Journey | Why |
|---|---|
| `bare`, `needs` | UanOps adds the PATH in the registry to its own, so a test cannot hide or add a program without changing the settings of that computer |
| `wsl` | It is about the helper in WSL, and only `--windows` has it |

## Writing one

- Add a function to `journeys.py` and to `ALL`, or to `WINDOWS` if only that has it. `r.distro` is set on Windows. `r` is the run (`r.project`, `r.check`, `r.until`), `a` the window (`a.tap`, `a.type`, `a.see`, `a.picture`).
- Wait for a result with `until` or `see`, never for a time.
- What the window says is no proof: look at the file, the commit or the port as well.
- A test that fails now and then is a failure until its cause is known. The first one was a bug in UanOps.
