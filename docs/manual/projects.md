# Projects

The list shows each project's status, branch, port, security, updates and changes. Press a column's name to sort by it. Press a row to see the project beside the list, or its name to open its page.

## Start and stop

The buttons at the top are always at the same place. Those that cannot be used now are grey.

- **Start** runs the project's start command, usually its `dev` script.
- **Build and start** builds it and runs it as it would run in production.
- **Restart** runs it again in the same way.
- **Stop** ends the server and every process it started.

Servers keep running when you close UanOps. One that ends by itself is shown as crashed, and the reason is on its **Logs** tab. Start it again, or press **Dismiss** on **Overview** to stop being told.

## A project's page

- **Overview**: what needs attention, its scripts, recent commits and details such as Node version and memory.
- **Logs**: everything about this project in one place. **Server output** is what the server prints, with errors and warnings from your pages above it. **Activity** is what UanOps did: starts, updates, commits and crashes. **Changes** is the history of its packages: what each update changed, which checks ran, and what was undone or committed. **Last update** is what the package manager and the checks printed. Type in the box to find something in any of them.
- **Git**: changes, commits, branches and stashes. See [Git](git.md).
- **Packages**: updates and what was done before. See [Updates](updates.md).
- **Security**: vulnerabilities and overrides. See [Security](security.md).
- **Lint**: mistakes that Biome finds in the code. Only for projects that use it, or whose lint script cannot run. See [Lint](lint.md).
- **Deploys**: only for projects linked to Vercel. See [Deploying](deploying.md).
- **Settings**: everything that applies to this project alone.

**Browser**, **Editor**, **Terminal** and **Files** above the tabs open the project in your own programs. You choose which ones in [Settings](settings.md).

## Errors in the browser

While a project with Next.js 16 runs in development, UanOps shows the errors and warnings your browser reports for the pages you open. Errors are also counted on the **Logs** tab and listed on the dashboard. **Copy** puts a message on the clipboard, with the project and its folder, to give to a coding agent.

- The list starts again when the server starts, so what you fixed is gone after a restart.
- What the browser itself blocks is not in it, for example a script that your security header does not allow. Look in the browser's console for that.
- Sites that are live or run with **Build and start** do not report anything.

## A project's settings

- Its name, port, category, description and commands.
- Whether it starts with UanOps, and whether it is started again after a crash. UanOps tries five times.
- Environment variables for its server. They count from the next start.
- **Checks**: what is run before and after an update. You can switch one off, change its command, or add your own.
- **Install scripts**: whether packages may run a command when they are installed: as in the main Settings, or a choice of its own. Your answers about single packages are here too. See [Updates](updates.md).
- **Prepared updates**: updates that UanOps installs by itself and leaves for you to try.
- **Safe Chain**: checks what is installed for malware.
- A health check address, so UanOps notices a server that runs but does not answer.
- **Remove** takes the project off the list. Its folder is not touched. To save it first, or to put it away for good, see [Backups and archives](backup.md).
