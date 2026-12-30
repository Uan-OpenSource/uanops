# UanOps CE

[![Newest version](https://img.shields.io/github/v/release/Uan-OpenSource/uanops?label=release)](https://github.com/Uan-OpenSource/uanops/releases)
[![Licence: AGPL v3](https://img.shields.io/badge/licence-AGPL_v3-blue)](LICENSE)
![Windows, Linux, Mac experimental](https://img.shields.io/badge/platforms-Windows_%7C_Linux_%7C_Mac_(experimental)-blue)
![Status: beta](https://img.shields.io/badge/status-beta-orange)

Keep all your local Node.js projects running and patched, from one desktop app.

![The dashboard, with invented projects](docs/images/dashboard.png)

**[▶ Watch UanOps in two minutes](https://www.youtube.com/watch?v=nVfQpv4tXp4)** on YouTube

UanOps CE is the free Community Edition of UanOps. It starts and stops your dev servers, finds outdated and vulnerable packages, and installs updates in the project's own folder. It runs the project's checks before and after, tells you what an update broke, and can put everything back. You decide what gets committed.

**This is a beta.** Download it from the [releases page](https://github.com/Uan-OpenSource/uanops/releases), and try it first on a project that is in Git.

## What it does

- **Run:** start, stop and restart projects, with their output, crashes and errors from the browser in one place.
- **Update:** one project or many. Types, tests, build and the site's own pages are checked before and after. Undo restores the files as they were. UanOps asks before an install script that is new to a project runs on your computer. If you prefer, it does what your package manager would, or never runs one.
- **Security:** known vulnerabilities in all your projects, what fixes them, and what holds a fix back. [CVE Lite](https://github.com/OWASP/cve-lite-cli) and [Safe Chain](https://github.com/AikidoSec/safe-chain) can be added, and [Gitleaks](https://github.com/gitleaks/gitleaks) can look for passwords and keys before a push. With Safe Chain on, you see which updates are still too new to install, and for how long.
- **Overrides:** find out which ones still keep a known vulnerability out, and remove those that do not, with npm and pnpm.
- **Search:** find a package or a CVE number across all your projects, and see which are affected and what fixes it.
- **History:** what was updated in each project, from which version to which, how the checks went, and what was undone.
- **Git and Vercel:** choose files, commit, push, and open pull requests. If you turn it on, link a project to Vercel and deploy it from here.
- **Housekeeping:** see what takes up space and remove what can be made again.
- **Backup and archive:** save a whole project in one file, also what is not committed or pushed, and restore it. Archive a finished one: its folder is deleted once every file was compared with the archive. If its site stays online, UanOps keeps looking for known vulnerabilities in its packages.
- **Command line and assistants:** most of it also works as a command, and an assistant such as Claude Code can look at your projects.

## What it looks like

Every project and package in these pictures is invented.

**Choose updates.** A fix that another package holds back says why:

![Updates of one project](docs/images/updates.png)

**See what an update did** before you commit it, or undo it:

![A finished update with its checks, and the buttons to undo or commit it](docs/images/finished.png)

**Catch a secret** before it is pushed, with Gitleaks turned on:

![A push that was held back because of two possible secrets](docs/images/secrets.png)

**Free some space** by removing what can be made again:

![Housekeeping, with build output, installed packages and caches](docs/images/housekeeping.png)

## Where it works

| | |
|---|---|
| Windows 11 | Projects in WSL are tested most. Projects in Windows folders work too |
| Linux | Ubuntu 24.04, Debian 13, Fedora 45, or newer |
| Mac | Experimental: tried on macOS 15 with an Intel processor, not yet on Apple silicon |
| Package managers | npm is tested most. pnpm, Yarn and Bun work too |

Rust and Python projects are planned.

## Start

1. [Install UanOps](docs/manual/install.md). It is one program and needs no account.
2. [Add your first project](docs/manual/start.md).

The [manual](docs/manual/README.md) is also inside the app: press **F1**.

## Good to know

- **It runs code of your projects,** as you do when you type `npm run dev`. Only add projects you trust. UanOps asks first when a folder brings along its own packages or Git programs.
- **It works on your computer.** There is no account and no usage data. To look for updates and vulnerabilities, it sends the names and versions of your packages to the npm registry. [Everything it connects to](docs/manual/install.md#what-it-connects-to).
- **It does not commit, push or deploy by itself.**
- **The downloads are not signed yet,** so Windows and macOS warn you when you first open UanOps. Signing costs money every year, and we plan to pay for it from [donations](#support-uanops). Until then, [compare the checksum](docs/manual/install.md#compare-the-checksum) before you open a download.

## Problems and ideas

See the [roadmap](https://github.com/Uan-OpenSource/uanops/issues/1) for what is coming, and say there what you need most.

Open an issue. Say which version you have (`uanops version`, or **Settings**) and remove passwords and tokens from what you paste. Report security problems privately, as [SECURITY.md](SECURITY.md) describes.

We cannot take code from others yet, because the terms for that are not settled. Reports and ideas are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).

Uan Software is also on [YouTube](https://www.youtube.com/@UanSoftware).

To build it yourself, see [docs/building.md](docs/building.md).

## Why you see few commits and no pull requests

UanOps is made in a private repository. Each release comes here as one commit, so the work in between does not show. The [changelog](CHANGELOG.md) says what changed, and the source code of every release is complete.

**Version numbers skip.** Every build gets a number of its own, also those that only we test. When a test finds a problem, the fix gets the next number. So 0.1.39 can follow 0.1.35 and you have not missed anything: each release has everything from the numbers before it.

## Support UanOps

You can support the work on UanOps through [Buy Me a Coffee](https://buymeacoffee.com/aaronuan) or [Aaron's Lyfe on Patreon](https://www.patreon.com/c/u97357122). The first goal is to sign the downloads for Windows and Mac.

Contributions go to Aaron Lamb personally. They are optional and do not change what you can do with UanOps.

## Licence

Copyright (C) 2026 Uan Software

UanOps is free software: you can redistribute it and/or modify it under the terms of the GNU Affero General Public License, version 3, as published by the Free Software Foundation. It is distributed in the hope that it will be useful, but without any warranty; without even the implied warranty of merchantability or fitness for a particular purpose. The full text is in [LICENSE](LICENSE).
