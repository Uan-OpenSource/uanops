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

## Updates and security

```
uanops patches scan
uanops tools run cve-lite <project>
uanops patches apply <project>
uanops patches commit <project>
uanops patches undo <project>
uanops patches changes <project>
uanops patches overrides <project>
uanops patches lint <project>
uanops patches scripts <project>
uanops tools run gitleaks <project>
uanops tools log cve-lite <project>
uanops tools updates
uanops tools update cve-lite
uanops tools database update
uanops tools report <project> html > report.html
uanops packages find <package or CVE number>
```

`patches commit-all` commits every finished update, and `patches overrides` fixes the overrides that can be fixed without you choosing something. `patches lint` sets up Biome where the lint script cannot run. They only show what they would do until you add `--yes`. `patches scripts` lists the install scripts that wait for an answer or have one. Add `--allow`, `--refuse` or `--forget` and the package, and `--all-projects` if it holds everywhere. `tools run gitleaks` looks for secrets in the commits that are not pushed yet, and with `--all` in every commit. `tools database` says how old CVE Lite's own database is; add `--host wsl:<distro>` for projects in WSL. `tools report` also writes `sarif`, `cyclonedx` and `spdx`.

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
