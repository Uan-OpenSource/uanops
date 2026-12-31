# How UanOps is tested

Six layers, from fast to slow. Each finds what the one before cannot. The ideas fit any app built on Rune.

| Layer | Finds | Command |
|---|---|---|
| Lint | Mistakes the compiler lets through | `cargo clippy --locked --workspace --all-targets` |
| Unit tests | Wrong rules: parsing, versions, undo, secrets | `cargo test --locked --workspace` |
| Pictures of sample screens | Layout faults | `cargo run -q -- --scene <name> --size 900x700 --snap out/<name>.png` |
| Journeys on Linux | What breaks when a person uses the real window | `python3 tests/e2e/run.py` |
| Journeys on Windows, projects in WSL | What the Windows program does with projects in WSL | `python3 tests/e2e/run.py --windows` |
| Journeys on Windows, projects in Windows folders | What the Windows program does with projects in its own folders | `python3 tests/e2e/vm.py` |

The core also has its unit tests run on Windows: `cargo xwin test -p uanops-core --target x86_64-pc-windows-msvc --no-run`, then the program it made is copied to a Windows folder and started.

## When

- **Every change:** lint and unit tests.
- **A screen changed:** also its picture, wide and narrow, and someone looks at it. Then the journeys.
- **Servers, updates, Git, deleting files:** the journeys of that area, then all of them.
- **WSL or Windows:** the journeys with `--windows`.
- **Windows folders, processes or paths:** the journeys with `vm.py`.
- **Before a release:** every journey three times in a row on Linux, with `--windows` and with `vm.py`, from the same commit, then a round by hand with the finished package.

## The packages for Linux

`tools/try-linux-packages.sh` installs the finished `.deb` and `.rpm` on a clean Debian and a clean Fedora in containers, opens the window on a virtual screen and removes them again. It also checks that UanOps names the libraries that are missing there. It does not replace a round by hand on a real desktop.

## Journeys

A journey does what a person does: open the app, press, type, wait, read. Then it checks the result **outside** the window: the file, the commit, the port, the process. What the window says is no proof.

The list, and how to run and write them, is in [tests/e2e/README.md](../tests/e2e/README.md).

### How a script drives the window

A debug build of a Rune app opens a test connection with `--inspect-socket <path>`: a Unix socket on Linux, a named pipe (`\\.\pipe\<name>`) on Windows. It takes one JSON-RPC 2.0 message per line. The program needs nothing of its own for this. These are the calls we use:

| Call | For |
|---|---|
| `tree` | Everything on the screen: `text`, `key`, `rect`, what a screen reader is told, and Rune's layout `warnings` |
| `input` with `type: "tap", key` | Press a button by its key |
| `input` with `type: "type", text` | Type into what has the focus |
| `input` with `events: [{"t": 0, "type": "key", "name": "k", "cmd": true}]` | Keys, here Ctrl K |
| `window.resize` | Try narrow and wide windows |
| `snap` with `path` | A picture. Only below the folder the app was started in, or the one for temporary files |
| `quit` with `confirm: true` | Close it as a person would |

On Linux the window opens on a virtual screen (`Xvfb`), so nothing shows up and no graphics card is needed. On Windows it opens on the desktop. A window there that is not in front does not answer input that changes nothing to see; `ui.py` takes that as arrived.

`tests/e2e/ui.py` holds all of this in about 400 lines without any packages. `App` is the part that knows nothing about UanOps.

### Rules that made them reliable

1. **Never the person's own data.** Each journey gets its own home folder, data folder, Git identity, screen and ports. Compare the real data folder before and after the first run on a new system.
2. **Never the internet.** Addresses can be changed by a variable and point at a small server of the test, or at a port where nobody answers.
3. **Wait for a result, never for a time.** Ask again every 0.1 s until it is there, with a limit.
4. **Press by key, not by place.** Before a press, wait until the button no longer moves: pages slide in.
5. **See the test fail first.** A test for a bug is run on the old build before the fix. One that passes there proves nothing.
6. **Failing now and then is failing.** Find the cause before running it again. Most of ours were real bugs; some were tests that shared a port or waited too briefly.
7. **Everything is cleaned up,** and the journey fails if a process or port is left. Only end programs the test started. On Windows each copy of the program has a name of its own, so the one the person uses is never hit.
8. **Every journey also fails** on a panic, on something laid out past its edge, and on a list squeezed to no height. This costs nothing and has found many faults.
9. **Test settings stay out of the release.** Check with `strings` that the finished program does not know them.
10. **Side by side, but not too many:** 5 at a time on Linux, 2 on Windows.

### What they found that the other layers did not

- npm went on after UanOps was closed, and installed the update again over files that had been put back.
- A commit without a branch, which the next switch would have lost.
- "Port in use" shown for the app's own server, which was still letting go of it.
- A button that jumped to another line whenever its text changed.
- Seven pages that ran off the edge in a narrow window.
- A password with escaped quotes that was not hidden in copied text.
- A damaged helper in WSL that was never replaced, and a WSL that hangs without the app saying so.

## Starting this in another Rune app

1. Build in debug and start it on `Xvfb` with `--inspect-socket`, its own `HOME` and its own data folder.
2. Copy `App`, `Run.until`, `Run.check` and `Run.show` from `tests/e2e/ui.py`, and drop what is about projects, npm and WSL.
3. Give every button a stable `.key(...)`, and tell screen readers whether a box is ticked: the tests read the same.
4. Begin with one journey: first start, one real task, close, open again, is it still there?
5. Then one that opens every page at two widths and only looks at the warnings. It is quick to write and finds the most.
6. Next, whatever can lose a person's work: undo, restore, deleting, being closed or killed halfway.

## What this does not cover

- Whether it looks good and is easy to understand. Someone has to use it.
- A clean computer, the Windows warning for unsigned programs, high scaling, several screens, and native Linux desktops. These are in the round by hand.
- WSL starting from cold.
- A few journeys on Windows folders. [tests/e2e/README.md](../tests/e2e/README.md) says which and why.
