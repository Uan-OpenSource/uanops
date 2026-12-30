# Command line

Everything important also works as a command. `uanops help` shows the full list.

On Windows, a terminal does not wait for UanOps, so its prompt can come back before the answer. In PowerShell, add `| more` to have it wait:

```
.\uanops.exe projects list | more
```

```
uanops projects list --status
uanops projects find <folder> --add
uanops projects add <folder>
uanops projects start <project>
uanops projects stop <project>
uanops projects logs <project>
uanops projects browser <project>
```

`projects import <file>` takes over the projects of the old HexOps, and `projects import --from wsl:<distro>` those registered with the UanOps inside a distro. Each folder is checked first. A project is left out if its Git settings start programs of their own, or if they cannot be checked, and UanOps says which and why. If you trust those folders, run the same command again with `--trust`.

## Backing up a project

```
uanops projects backup <project>
uanops projects backup <project> --to <folder> --yes
uanops projects backup <project> --yes --zip --free
uanops settings set backups <folder>
uanops projects restore <file>
uanops projects restore <file> <new folder>
```

A backup is for what Git does not have: commits you have not pushed, stashes, files that are not committed, and `.env` files. If all of that is pushed, your code is safe already. The first command shows what is only on this computer and what a backup would hold, and changes nothing.

The backup is one `.tar.gz`, or a `.zip` with `--zip`. `settings set backup-format zip` makes that the usual one. Without `--to` it goes into the folder in your settings. It holds the project with all of Git, its settings and its update history. Installed packages and build output are left out, because they can be made again. `.env` files are in it and often hold passwords, so keep the file private, or add `--without-env`. UanOps reads the finished file back and compares every file. Databases in Docker are not in it.

With `--free`, what was left out is deleted once the backup is checked, to free up space. Stop the project first, and install its packages before you start it again.

If the project is a folder in a larger repository, add `--whole` to save all of that repository.

`projects restore` with only a file checks it. With a new folder it restores the project there and adds it to the list, with its old port if that is free. Git settings and hooks that start programs are named first, and nothing is restored until you add `--trust`. Install its packages again before you start it.

For a project in WSL, add `--host wsl:<distro>` when you restore it. The folder for the backup can also be one in Windows, such as `C:\Backups`. In the window all of this is under **Back up** and **Restore a backup**; see [Backups and archives](backup.md).

## Archiving a project

```
uanops projects archive <project>
uanops projects archive <project> --to <folder> --yes
uanops projects archive <project> --to <folder> --yes --keep-online <address>
uanops projects archived
uanops projects archived check
uanops projects archived offline <project>
uanops projects archived online <project> <address>
uanops projects archived put-back <project>
uanops projects archived finish <project>
```

For a finished project: one checked file is left, its folder is deleted, and it leaves the list. The first command shows what that means and why it may not be possible now, and changes nothing. With `--yes` it is done, without asking again. `--links` goes on without what links outside the project lead to. `.env` files are always in the archive.

If its site is online, or UanOps cannot tell, it stops until you say what is true: `--offline`, or `--keep-online` with the address to have it watched. `archived check` looks up those that are watched. `archived offline` and `archived online` say it later.

`projects archived` lists them and says when a file is gone. If archiving was cut off, it names the command to go on with: `put-back` gives the folder its name back, `finish` deletes what is left of it. To bring a project back, use `projects restore` with the file. See [Backups and archives](backup.md).

## Updates and security

```
uanops patches scan
uanops tools run cve-lite <project>
uanops patches apply <project>
uanops patches commit <project>
uanops patches undo <project>
uanops patches changes <project>
uanops patches needed <project>
uanops patches overrides <project>
uanops patches lint <project>
uanops patches scripts <project>
uanops tools run gitleaks <project>
uanops tools log cve-lite <project>
uanops tools updates
uanops tools update cve-lite
uanops tools update cve-lite --now
uanops tools database update
uanops tools report <project> html > report.html
uanops packages find <package or CVE number>
```

`patches commit-all` commits every finished update, and `patches overrides` fixes the overrides that can be fixed without you choosing something. `patches lint` sets up Biome where the lint script cannot run. They only show what they would do until you add `--yes`. `patches needed` says which overrides still keep a known vulnerability out, and changes nothing. `patches scripts` lists the install scripts that wait for an answer or have one. Add `--allow`, `--refuse` or `--forget` and the package, and `--all-projects` if it holds everywhere. `tools run gitleaks` looks for secrets in the commits that are not pushed yet, and with `--all` in every commit. `tools database` says how old CVE Lite's own database is; add `--host wsl:<distro>` for projects in WSL. `tools update` with `--now` also takes a version that is not two days old yet. `tools report` also writes `sarif`, `cyclonedx` and `spdx`.

`patches changes` lists what was changed in a project, newest first. `packages find` says which projects use a package or are affected by a vulnerability, as of their last scans.

`settings set install-scripts` with `ask`, `manager` or `never` decides whether packages may run a command when they are installed. `projects set <project> install-scripts` does the same for one project, and `main` has it follow the setting for all. See [Updates](updates.md).

`projects set <project> hold <package>` leaves a package out of updates, and `release` instead of `hold` takes it back in.

## Vercel

```
uanops vercel link <project>
uanops vercel link <project> <project on Vercel>
```

The first lists your projects on Vercel, the second links the folder to one of them. See [Deploying](deploying.md).

## What is missing

```
uanops check
```

It lists what UanOps and your projects need on each machine, such as Node.js, Git and pnpm, and ends with 1 when something is missing or too old. `uanops check --has git` asks about one program on this computer.

## For scripts

Many commands take `--json`. A command ends with 0 when it worked, 1 when it failed and 2 when it was typed wrong.

`uanops tidy` lists what can be removed to free space. See [Housekeeping](housekeeping.md).

An assistant is better off with `uanops mcp`. See [Assistants](assistants.md).

`<project>` is the project's id. `uanops projects list` shows them.
