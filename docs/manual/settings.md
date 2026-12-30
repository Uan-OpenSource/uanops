# Settings and schedule

**Settings** in the sidebar applies to UanOps as a whole and is saved as you choose. What applies to one project is on that project's own **Settings** tab.

## What UanOps needs

Node.js, npm, Git, on Linux and in WSL also curl, and the package managers your projects use, for each machine that has projects. You see which version is there, or **Not installed** with a button that opens its website. UanOps does not install these for you.

When you have installed something, press **Check again**. UanOps can stay open. If Node.js is older than a project asks for in its `package.json`, it says which project. The dashboard has a line about it too.

## Checking

- How often ports and Git are looked at. The default is every 30 seconds.
- How long a scan is good for. The default is one hour. A project is scanned again sooner when its packages change.

## Schedule

All of this is off until you turn it on.

- **Scan every**: UanOps scans by itself, so newly published vulnerabilities turn up without asking.
- **Prepare updates**: once a day, updates are installed and checked, and then wait for you to try. If a check breaks, everything is put back.
- **Also while UanOps is closed**: Windows Task Scheduler, systemd or, on a Mac, launchd starts UanOps for a moment every hour to do what is due.

UanOps never commits, pushes or deploys by itself.

## Install scripts

Whether packages may run a command on your computer when UanOps installs them: **Ask me**, **Same as my package manager** or **Never run**. A project can have a choice of its own. See [Updates](updates.md).

## Opening projects

Your editor and terminal, and extra buttons for Claude Desktop, Orca and Hermes if you use them.

## New projects

**Port ranges**: which ports new projects get, such as `4100-4199`. You can add more than one range. UanOps goes up in tens first and then fills the gaps. When all are full, or without a range, it takes the next free port above your other projects.

A project whose script names a port keeps that one, and projects you already have do not change. You can always type another port when you add a project, or later in its own Settings.

## Backups

The folder that backups go into, and whether they are a `.tar.gz` or a `.zip`. See [Backups and archives](backup.md).

## Copies of your list and settings

UanOps copies its list of projects, its settings and its list of archives by itself: one a day when something changed. It keeps the last ten, and always the one with the most projects. An empty list is never copied.

- **Back up now** makes one at once.
- **Restore** beside a copy first shows what would change. **Restore this copy** then does it. No project leaves the list, and what is there now is kept as a copy first.
- If your list is empty, for instance after the data folder was removed, UanOps offers to restore on its first page.

A copy never holds the values of environment variables or the address of the webhook. When you restore, UanOps says which to enter again. Scans, logs and the history of updates are not in it either.

The copies are beside the data folder, so removing that leaves them:

- Windows: `%APPDATA%\UanOps-backups`
- Linux, and inside WSL: `~/.local/share/uanops-backups`
- Mac: `~/Library/Application Support/UanOps-backups`

If you chose a folder for backups, the copies go into `UanOps` in there too. To use one from there, for instance after a disk failed, put the file into the folder above. It then shows up in the list.

## Assistants

The command that lets Claude Code look at your projects through UanOps. See [Assistants](assistants.md).

## Security tools

Turn CVE Lite on or off, install it, and turn Safe Chain on or off for all projects at once, or on for new ones. See [Security](security.md).

Turn Gitleaks on to look for passwords and keys in your commits before every push. That downloads it from GitHub into UanOps's own folder. It is off until you do. See [Git](git.md).

UanOps looks for newer versions of these tools when it starts, once a day while it is open, and when you press **Check for updates**. If there is one, **Update to** and its number appears beside the tool. Nothing is updated until you press it.

- A new version is offered once it is two days old, because most bad versions are found within days. Until then you see that it is out and from when it is offered, here and on the dashboard. **Install** with its number and **now** does not wait. It asks once more first.
- Every file is checked against its checksum, and npm has to confirm who published it. Gitleaks comes from GitHub and is checked against the checksum there.
- If Safe Chain is installed, everything an update of CVE Lite or Safe Chain brings in is first compared with Aikido's list of known malware. If that list cannot be read, nothing is installed.
- The new version has to show that it works. If it does not, the old one comes back.

A copy of CVE Lite that you installed yourself is yours to update.

## Tool options

How the security tools do their work. Leave this as it is unless you need something else.

- **Vulnerability database**: a copy of all known vulnerabilities in npm packages, for scans that do not ask osv.dev. **Update database** gets the newest. See [Security](security.md).
- **Your own advisory server**: asked instead of osv.dev. It has to start with `https://`.
- **New versions wait**: how old a version has to be before Safe Chain lets it in, from 1 to 7 days.
- **Packages that need not wait**: such as your own. The field shows how to name all packages of a company at once. They are still checked for malware.
- **Your own npm registries**: Safe Chain watches downloads from these too.
- **Look inside encoded text** and **Report allowed lines too**: for Gitleaks, once it is on.
- **Never push with a finding**: takes away **Push anyway**, so nothing gets past Gitleaks. See [Git](git.md).

## Alerts

An address to send alerts to, for crashes, new critical vulnerabilities and a weekly summary. **Send a test** shows whether it works. The full address is never shown again after you save it.

## Licence

UanOps is free software under the GNU Affero General Public License, version 3. **Settings**, under **UanOps**, has a link to the full text.
