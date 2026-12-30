# When something goes wrong

## UanOps does not open on Linux

Run `uanops` in a terminal. If a library is missing, it names it and the command that installs it. On Ubuntu that is usually `sudo apt install libxkbcommon-x11-0`. The `.deb` and the `.rpm` bring what is needed; the `.tar.gz` does not.

If an older version opens, look for a second copy: `type -a uanops` lists them. One in `~/.local/bin` may come before the installed one.

It needs a desktop, so it does not open over SSH. The [commands](commands.md) work there.

## A project does not start

Open its **Logs** tab and read the last lines.

- **Port in use**: another program has the port. Stop that one, or change the port in the project's **Settings**.
- **Command not found**: its packages may not be installed. Press **Reinstall** on **Patches**, or run the install command in a terminal.
- **Node.js or pnpm is missing**: UanOps says so and where to get it. It has to be installed where the project lives, so inside WSL for a project there.

## Clear old build files

On the project's **Overview**, **Clear** removes the Next.js build cache and **Delete** removes a dev lock file that was left behind. The next start is slower once.

## A scan is incomplete

**Packages** and **Security** of the project show which part failed and why, and the button beside it copies that. Usually the network was the reason. Scan again. Until it works, that project is not shown as clean.

## An update was interrupted

If UanOps was closed during an update, it notices the next time. **Put it back** restores the versions that were there.

## A registry refuses the login

Private packages need a login. An `.npmrc` often reads it from a variable, such as `GITHUB_TOKEN`. Before an update, UanOps asks that registry whether it wants a login. If it does and the variable is not set, the update does not begin, and UanOps says which one it is. Set it in the file your shell reads when it starts, such as `~/.bashrc`, and open UanOps again. Or set it on the project's **Settings**, under **Environment variables**.

If an install is refused later on, everything is put back. If the packages could not be put back, **Packages** says why. Solve that, and press **Put it back**.

## A project cannot be reached

Its folder was moved, or its WSL distro does not run. If the folder moved, remove the project and add it again from its new place. Otherwise start the distro and press **Refresh**.

## WSL does not answer

A line at the top says so when WSL needs more than 10 seconds. After Windows has started, wait a little: WSL starts too.

If the line stays, Windows' WSL service hangs. Docker Desktop can cause that while it starts or stops.

1. Quit Docker Desktop, if you use it.
2. Run `wsl -l -q` in PowerShell. If it lists your distros, WSL works again, and UanOps goes on by itself.
3. If it does not, restart Windows. That ends everything that runs in WSL, so save your work there first.

## Report a problem

Say what you did, what happened, and what [Logs](logs.md) shows. Remove passwords and tokens before you share anything. The version is at the end of **Settings**.
