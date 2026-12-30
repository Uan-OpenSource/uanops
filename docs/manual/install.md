# Install, update and remove

UanOps is one program. It needs no account, and administrator rights only for the packages for Linux.

## What you need

- **Windows 11**, or **Linux** as new as Ubuntu 24.04, Debian 13 or a current Fedora, on a normal 64-bit PC (x64). Or a **Mac** with macOS 12 or newer: that version is new and has had little testing.
- **Node.js** and the package manager your projects use: npm, pnpm, Yarn or Bun.
- **Git**, to commit, push and undo.
- On Linux and in WSL also **curl**, to look up packages. Windows and macOS have it already.

Install these where your projects are. For projects in WSL that is inside WSL, not in Windows. If something is missing, UanOps says so when you open it, and later under **Settings**. In a terminal, `uanops check` lists it.

These are only needed for some things:

- Chrome, Chromium, Edge or Brave: to check a site's pages before and after an update.
- The GitHub command `gh`: to open pull requests.
- The Vercel command `vercel`: to see and make deployments.

## Windows

1. Download the installer, whose name ends in `windows-x64-setup.exe`, and compare its checksum as described below.
2. Open it. Windows may say it protected your PC, because the program is not signed yet. If the checksum was right, choose **More info**, then **Run anyway**.
3. Follow the steps. UanOps is installed for you only, and is then in the Start menu. If Windows has no Node.js or Git, the installer says so and opens their websites for you. Projects in WSL use what is installed inside WSL, so for those you can go on.

Without the installer: download the file that ends in `windows-x64.zip`, unpack it into a folder of your own, such as `C:\Tools\UanOps`, and open `uanops.exe`. To keep it at hand, right-click its icon in the taskbar and pin it.

To install without questions, for instance from a script, add `/S`. `/D=` and a folder at the very end chooses another place. It ends with 3 when UanOps is open and could not be replaced.

Projects in WSL need no extra installation. When you add the first one, UanOps puts a small helper program into your home folder in WSL.

## Linux

Choose the file for your system and compare its checksum as described below. It needs a desktop with X11 or Wayland.

**Ubuntu, Debian, Mint:** the file that ends in `.deb`. In the folder with the download, with the name of your file:

```
sudo apt install ./uanops-<version>-linux-x64.deb
```

**Fedora:** the file that ends in `.rpm`:

```
sudo dnf install ./uanops-<version>-linux-x64.rpm
```

Both also install Git, curl and the libraries the window needs, and put UanOps in the menu. Node.js you install yourself, the way your projects expect. If you had put UanOps in `~/.local/bin` before, delete it there, or the old one keeps opening.

**Other systems:** the file that ends in `linux-x64.tar.gz`.

1. Unpack it and put `uanops` in a folder on your `PATH`, such as `~/.local/bin`.
2. Run `uanops`. If it says that a library is missing, it also says how to install it. On a new Ubuntu that is `sudo apt install libxkbcommon-x11-0`, and `uanops check` names it too.

It has been tried on Ubuntu 24.04, Debian 13 and Fedora 45.

## Mac

One file is for both Intel and Apple silicon. It was tried on macOS 15 with an Intel processor, and not yet on Apple silicon.

1. Download the file that ends in `mac-universal.dmg`, and compare its checksum as described below.
2. Open it and drag UanOps to **Applications**.
3. Open UanOps from there. macOS stops it the first time, because the program is not signed yet. If the checksum was right, open **System Settings**, then **Privacy & Security**, and choose **Open Anyway** next to UanOps.

To update, close UanOps and drag the new one to **Applications** in its place.

## Not signed yet

A signature tells Windows or macOS who made a program. The downloads of UanOps do not have one yet, because it costs money every year. We plan to pay for it from donations. Until then the system may warn you, and the checksum is how you check a download.

Do not turn off the protection of your system for UanOps. If a checksum does not match, do not open the file.

## Compare the checksum

It tells you that the file is complete and is the one that was published. The right value is beside the download on the release page, after `sha256:`. The table in the release notes and the file `SHA256SUMS` have the same values.

In PowerShell, with the name of your file:

```
Get-FileHash .\uanops-<version>-windows-x64-setup.exe
```

On Linux, download `SHA256SUMS` into the same folder. This checks the files you have, and says `OK` after each one that is right:

```
sha256sum --check --ignore-missing SHA256SUMS
```

On a Mac, with the name of your file:

```
shasum -a 256 uanops-<version>-mac-universal.dmg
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
2. Run the new installer. It puts the new version in the same place. With the zip or the archive, put the new program in place of the old one. A new `.deb` or `.rpm` is installed like the first one.

Your projects and settings stay. The helper in WSL is replaced by itself. **Check for a new version** in the sidebar tells you when there is one.

## Remove

1. Stop your servers in UanOps.
2. In **Settings**, turn off **Also while UanOps is closed**, if it is on. The uninstaller does this for you.
3. If you connected Claude Code, run `claude mcp remove --scope user uanops`.
4. Close UanOps. If you used the installer, remove **UanOps CE** in Windows under **Settings > Apps > Installed apps**. If you used a package, run `sudo apt remove uanops` or `sudo dnf remove uanops`. On a Mac, move UanOps from **Applications** to the Trash. Otherwise delete the program. If another program holds on to `uanops.exe`, the uninstaller for Windows says so and leaves UanOps in the list of apps, so you can remove it later.
5. The uninstaller for Windows asks whether to remove your list, settings and logs too, and moves them to the Recycle Bin. Every copy of UanOps on the computer uses the same ones, so choose **No** if you go on using another copy. By hand, that is this data folder:

- Windows: `%APPDATA%\UanOps`
- Linux, and inside WSL: `~/.local/share/uanops`
- Mac: `~/Library/Application Support/UanOps`

The copies of your list and settings are in a folder beside it, whose name ends in `-backups`. Delete that too if you want nothing to stay.

Your projects stay as they are.

## Support UanOps

UanOps is free. If you want to support the work on it, you can do that here:

- **Buy Me a Coffee:** `https://buymeacoffee.com/aaronuan`
- **Aaron's Lyfe on Patreon:** `https://www.patreon.com/c/u97357122`

The first goal is to sign the downloads for Windows and Mac.

Contributions go to Aaron Lamb personally. They are optional and do not change what you can do with UanOps.

## The source code

UanOps is free software under the AGPL, version 3. Each version comes with its source code, in `uanops-<version>-source.tar.gz`, next to the packages. `docs/building.md` in it says how to build UanOps yourself.
