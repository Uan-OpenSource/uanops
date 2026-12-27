# Install, update and remove

UanOps is one program without an installer. It needs no administrator rights and no account.

## What you need

- **Windows 11**, or **Linux** as new as Ubuntu 24.04, on a normal 64-bit PC (x64). There is no Mac version yet.
- **Node.js** and the package manager your projects use: npm, pnpm, Yarn or Bun.
- **Git**, to commit, push and undo.
- On Linux and in WSL also **curl**, to look up packages. Windows has it already.

Install these where your projects are. For projects in WSL that is inside WSL, not in Windows.

These are only needed for some things:

- Chrome, Chromium, Edge or Brave: to check a site's pages before and after an update.
- The GitHub command `gh`: to open pull requests.
- The Vercel command `vercel`: to see and make deployments.

## Windows

1. Download the file for Windows and compare its checksum, as described below.
2. Unpack it into a folder of your own, such as `C:\Tools\UanOps`.
3. Open `uanops.exe`. Windows may say it protected your PC, because the program is not signed yet. If the checksum was right, choose **More info**, then **Run anyway**.
4. To keep it at hand, right-click its icon in the taskbar and pin it.

Projects in WSL need no extra installation. When you add the first one, UanOps puts a small helper program into your home folder in WSL.

## Linux

1. Download the file for Linux and compare its checksum.
2. Unpack it and put `uanops` in a folder on your `PATH`, such as `~/.local/bin`.
3. Run `uanops`.

It needs a desktop with X11 or Wayland. So far it has only been tried on Ubuntu 24.04.

## Compare the checksum

It tells you that the file is complete and is the one that was published. The right values are in `SHA256SUMS`, next to the download.

In PowerShell, with the name of your file:

```
Get-FileHash .\uanops-0.1.17-windows-x64.zip
```

On Linux, in the folder with both files:

```
sha256sum --check --ignore-missing SHA256SUMS
```

If they differ, delete the file and do not open it.

## First start

Add one project that is in Git and has nothing uncommitted, and try UanOps there first. [Getting started](start.md) shows how.

## What it connects to

UanOps sends no usage data. It uses the internet for this:

- **registry.npmjs.org**: which versions and known vulnerabilities there are. It is sent the names and versions of your packages. UanOps also asks it for newer versions of the security tools it installed.
- **Your package manager's registry**, when you scan or install.
- **api.osv.dev**, only if CVE Lite is on: names and versions of packages. Not when it goes by a database or a server of your own.
- **storage.googleapis.com**, only when you press **Download database** or **Update database**. Nothing about your projects is sent.
- **api.github.com**: whether there is a new UanOps, each time it opens.
- **github.com**, only if you turn Gitleaks on: to download it and ask for newer versions. Nothing about your projects is sent.
- **Your Git server**, when you fetch, pull or push, and Vercel if you use it.
- **The address for alerts**, only if you set one.

Private packages have names too. If those must not leave your company, do not scan such projects for now.

## Update

1. Finish or undo updates that are being installed, then close UanOps. Your servers keep running.
2. Put the new program in place of the old one, and open it.

Your projects and settings stay. The helper in WSL is replaced by itself. **Check for a new version** in the sidebar tells you when there is one, but not about beta versions.

## Remove

1. Stop your servers in UanOps.
2. In **Settings**, turn off **Also while UanOps is closed**, if it is on.
3. If you connected Claude Code, run `claude mcp remove --scope user uanops`.
4. Close UanOps and delete the program.
5. To remove its list, settings and logs too, delete its data folder:

- Windows: `%APPDATA%\UanOps`
- Linux, and inside WSL: `~/.local/share/uanops`

Your projects stay as they are.

## The source code

UanOps is free software under the AGPL, version 3. Each version comes with its source code, in `uanops-<version>-source.tar.gz`, next to the packages. `docs/building.md` in it says how to build UanOps yourself.
