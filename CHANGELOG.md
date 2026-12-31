# Changelog

The last number goes up by one with every build that someone gets: 0.1.17, 0.1.18 and so on. `Cargo.toml` holds the version, and `tools/next-version.sh` counts on. What is not in a build yet stands under `## Next`.

## 0.1.44 - 2026-12-31

### Fixed
- On Windows, uninstalling or updating could stop because "UanOps is open" although it was closed, when a virus scan was reading it at that moment. Without questions, as from the command line, everything stayed installed. The installer and uninstaller now try for 5 seconds.

## 0.1.43 - 2026-12-31

### Fixed
- On Windows, backing up or archiving a project in a Windows folder as `.zip` always failed with "This is not a backup of UanOps, or it is damaged". Nothing was lost by it: no file was made and nothing deleted. `.tar.gz` and projects in WSL were not affected.
- On Windows, closing UanOps could leave a paused `git` or `npm` behind for good, if one was just being started. It did nothing but take a little memory. UanOps now finishes such a start before it closes. Those from before are gone after you sign out or restart.
- After **Stop** on Windows, UanOps could say for up to half a minute that the port "is in use, but UanOps did not start it", although nothing used it any more. It now waits until the port is closed.
- On a slow or busy computer, starting a project without its packages could be reported as a server that ended by itself. UanOps now has 30 seconds instead of 10 to notice it, and offers to install them.
- While an update was put back, its project could look finished some seconds too early. It now says **Working on it** until the packages are back. Nothing could be started in between.
- A long path that cannot be broken at a space, as on Windows, no longer runs past the edge of the panel beside the list of projects.

## 0.1.42 - 2026-12-30

### Added
- What CVE Lite finds about overrides can be copied: one rule with **Copy**, or everything with **Copy all**, with the override as it is now, the reason, the fix, and which overrides are still needed if you had that checked.

### Changed
- UanOps installs CVE Lite 1.51.1. Since 1.51 it also looks for CVEs that are not in the OSV database yet. If you have an older one, press **Update** in **Settings**.
- On a project's **Security** tab, the overrides are in the large window below the vulnerabilities, no longer in a narrow column beside it.

### Fixed
- Vulnerabilities that are published as a CVE but not in the OSV database yet are shown and counted, marked **New**. CVE Lite already reported them, and UanOps said that there were none.
- A scan says that something is missing when CVE Lite reports a kind of finding that UanOps does not know, when a finding cannot be read, and when CVE Lite could not look for the newest CVEs. Before, it could say that there were no vulnerable packages.
- A vulnerability that is in several versions of a package is shown for each of them, also when only CVE Lite knows it.
- The dashboard shows again with which code a server ended. In 0.1.41 that was cut off.

## 0.1.41 - 2026-12-30

### Added
- UanOps keeps copies of its list of projects and its settings: one a day when something changed, the last ten, in a folder beside its data folder. If you chose a folder for backups, they go there too. **Settings** lists them, makes one with **Back up now**, and shows what restoring one would change. On an empty list UanOps offers to restore. Values of environment variables and the webhook's address are never in a copy.
- `uanops settings copies`, `settings copy` and `settings restore`.
- A project whose packages are not installed, as after a fresh clone, says so and offers **Install packages**. If it cannot start without them, UanOps offers **Install and start**.
- **Dismiss** for a server that ended by itself. The message now says that it was the server, and when it was started.

### Changed
- Scans no longer ask GitHub about every package. CVE Lite did that to see whether a repository is archived, and GitHub answers only 60 questions an hour without a login. After one or two projects, scans counted as incomplete, and **Check for updates** could fail with error 403. UanOps never showed what GitHub said. Packages their makers have given up are still found, from npm.
- When you uninstall on Windows and also remove your list and settings, they go to the Recycle Bin instead of being deleted for good. The question says that every copy of UanOps on the computer uses them.

## 0.1.40 - 2026-12-30

### Added
- **What comes along**, below the updates of a project: tries the ticked ones on a copy and shows which other packages would be added, removed or changed, and which of those have a known vulnerability. For npm and pnpm.
- What an update changed besides the ticked packages is in its result, and so is a known vulnerability that it brought in.

### Changed
- The Windows installer says **Not found in Windows** when Node.js or Git is missing there, and first of all that projects in WSL do not need them in Windows.

### Fixed
- When an update brings along something that Safe Chain still holds back, and nothing older fits, only that update is left out, with the hours to wait. The others are installed. For npm and pnpm.
- With Safe Chain on, an update no longer fails because a package it brings along has a version that is too new. The package manager is told to take an older one that fits. A longer waiting time that you set for npm, pnpm, Yarn or Bun yourself stays as it is. With Yarn 1, and Yarn before 4.10, this can still happen.
- In a small window, what an update left out and why is no longer cut off.

## 0.1.39 - 2026-12-29

### Added
- **Archive** asks whether the project's site is online before anything is deleted, and looks for itself when the folder is linked to Vercel. One that stays online is watched: its packages are looked up in npm's list of known vulnerabilities as often as scans are made, or daily when they are turned off. **Archived** on Projects shows what is known, and the dashboard and notifications tell of new ones. For projects archived with 0.1.37 or 0.1.38 it asks now. As commands: `--offline` and `--keep-online` with `uanops projects archive`, and `uanops projects archived check`, `offline` and `online`.

### Fixed
- **Fix** for overrides no longer fails because a new version is still held back by Safe Chain. A package that already fits is left alone, and otherwise UanOps takes the newest version that is old enough. An override for which there is none waits, and the others are fixed.
- When Safe Chain stops one of these after all, UanOps says so instead of showing the package manager's error.

## 0.1.38 - 2026-12-29

### Added
- **Check which are still needed** on a project's Security tab: UanOps leaves out each override on a copy and says which still keep a known vulnerability out. **Remove** takes out those you tick, with your checks before and after, and puts everything back if a vulnerability returns. For npm and pnpm. Also as `uanops patches needed`.
- **False alarm** on a finding about an override: it no longer counts and is not fixed, until the override, the versions or the finding change. UanOps shows what speaks for and against it, says when it is certainly false, and makes a report for the makers of CVE Lite that you read and send yourself.

- A newer version of a security tool that is not two days old yet is shown, on the dashboard and in **Settings**, with the day it is offered. **Install … now** does not wait, and asks first. Also as `uanops tools update <id> --now`.
- UanOps looks for newer security tools every day while it is open, not only when it starts.
- With Safe Chain installed, an update of CVE Lite or of Safe Chain itself is compared with Aikido's list of known malware before anything is downloaded.

### Fixed
- Pages no longer slide in from the page before. On the way from a project to **Projects**, its name passed over **Add project** for a moment, and a press then opened the project again.
- **Settings** no longer says that the security tools are up to date when a newer version is out but too new to be offered.
- **Fix** no longer tries to apply an override that already holds, such as `minimatch@^10` next to an older `minimatch` it is not about, or one written as `^6.3.2`.
- When a registry wants a login that is not there, UanOps says which variable `.npmrc` asks for and where to set it, and does not begin the update. The same when an install is refused. With pnpm, going back no longer needs that registry when nothing was changed yet. If going back does fail, the project says why, instead of "UanOps closed".

## 0.1.37 - 2026-12-29

### Added
- Why a scan is **Incomplete** can be copied, in **Packages** and **Security** of a project.
- **Archive** on a project's Overview puts a finished project away: one checked file with everything in it, and its folder is deleted. Every file is compared with the archive before anything goes, and it asks twice. **Archived** on Projects shows where the files are and restores them. If archiving is cut off, UanOps says so at the next start and lets you put the folder back or finish. Also as `uanops projects archive` and `archived`.
- **Back up** warns about more places where a backup is easily lost: inside WSL, and folders that sync, such as OneDrive.
- **Turn off for all** in **Settings** turns Safe Chain off in every project at once. It asks first.

### Fixed
- Why a scan is **Incomplete** is shown in full, no longer cut off at the end of the line.
- Uninstalling on Windows no longer leaves `uanops.exe` behind without a word. It tries for ten seconds, and if another program still holds on to the file, it says so and UanOps stays in the list of apps to remove later.

## 0.1.36 - 2026-12-29

### Added
- **Back up** suggests pushing first when there are commits that are not pushed, and leads to the Git tab. The backup can go on without it.

### Fixed
- **Packages** shows at once which updates Safe Chain, or Yarn itself, still holds back for being too new, and for how long. Before, you only learned it by trying the update. When it can go to an older version for now, it says which one. The same in `uanops patches list` and for assistants.
- **Back up**, **Look at it** and **Restore** stay where they are when a message appears. What UanOps has to say now comes below the buttons, and choosing another folder no longer takes the form away for a moment.
- A backup of a project without `.env` files or variables says so, instead of saying that they are in it.

### Changed
- Checksums are in one file, `SHA256SUMS`. The `.sha256` file for each package is gone, because GitHub shows the checksum beside every download.

## 0.1.35 - 2026-12-29

### Fixed
- A damaged backup is always noticed. Damage to the date of a file in a `.tar.gz` could go unseen. Folders, links and what a file may be used for are now compared too, not only the contents of files.

## 0.1.34 - 2026-12-29

### Security
- Restoring a backup that someone else made: links in it can no longer lead out of the new folder by way of other links. UanOps now also asks about repositories further down, more Git settings, commands, variables that decide which programs run, and installed packages that come along. 0.1.33 was never public.

### Changed
- Before it saves, a backup names what it cannot hold: what links outside the project lead to, commits kept in another folder, and other working folders. Variables set in UanOps can be left out also when there is no `.env` file.
- The project is compared once more after the backup was read back, so a change in the last moment is noticed.
- **Free up space too** deletes only what that backup left out, and stops when you press Stop.
- Commits made without a branch count as not pushed.

### Fixed
- A restored project no longer takes over the update history of one that was removed.
- Pressing Back up during an update no longer makes the project look idle.

## 0.1.33 - 2026-12-29

### Added
- **Back up** on a project's Overview saves all of it in one `.tar.gz` or `.zip`, also what Git does not have, such as stashes, files that are not committed and `.env` files. Every file is read back and compared. It can free up space afterwards.
- **Restore a backup** on Add project brings it back in a new folder, and asks first when it holds programs that start by themselves.
- Settings has the folder and the format for backups. The commands are `uanops projects backup` and `uanops projects restore`.

### Changed
- The page about commands names the newer ones.

## 0.1.32 - 2026-12-28

### Added
- Settings has a choice for install scripts: **Ask me**, as before, **Same as my package manager**, or **Never run**, which also leaves out the scripts of packages you allowed and the project's own. Each project can follow it or have its own. By command: `settings set install-scripts` and `projects set <id> install-scripts`.
- Every download has its SHA-256 checksum in a file of its own, next to `SHA256SUMS` with all of them.

## 0.1.31 - 2026-12-28

### Added
- Look for a vulnerability across all projects: type its CVE or GHSA number on **Dependencies** or after **Ctrl K**. It says which projects are affected, which have a version that is not, and for which that is unknown. By command: `uanops packages find <number>`. AI assistants can ask too.
- **Ctrl K** finds packages. **Dependencies** shows the newest version of a package, and updates it in the projects you tick.
- Every project has a history of its changes, with or without CVE Lite: **Logs**, then **Changes**. Each update says what went from which version to which, and which checks passed, failed or did not run. What was undone, put back, committed and reinstalled is there too. By command: `uanops patches changes`.
- With Vercel turned on, a project whose folder is not linked says so on its Overview, and **Link to Vercel** lets you choose the project from your teams. It leaves `.env.local` and Git alone, unlike `vercel link`. **Not on Vercel** hides it. By command: `uanops vercel link`.

### Fixed
- Projects taken over from a file (`projects import`) or from WSL (**Copy project list**) are checked like those you add by hand. If the Git settings of a folder start programs, or cannot be checked, that project waits for your answer and nothing looks at it before. The others are added.
- The check of a folder's Git settings also covers submodules in subfolders, such as `libs/chart`, and submodules of submodules.
- Looking at a project never starts a Git hook. `git diff` could start one.
- On a Mac, the search box, the terminal and the tooltips name the keys of a Mac, such as ⌘K.

## 0.1.30 - 2026-12-28

### Added
- **Never push with a finding**, an option for Gitleaks. It takes away **Push anyway**, for every push from UanOps, and the **Git** tab says how to allow a false alarm.
- UanOps asks before a package runs a command on your computer. Updates are installed with install scripts switched off, with npm, pnpm, Yarn and Bun, and a script that is new to a project waits for **Allow** or **Refuse**. Before, npm and Yarn 1 ran them all, and undo cannot take back what they do. What your project already allows in its own settings still runs. Your answers are in the project's **Settings**, and `uanops patches scripts` does the same as a command.

### Changed
- The README, the manual and the pages about security and contributing are up to date with the first public version. The manual says which keys to press on a Mac.

### Fixed
- An update now also says that it was installed with `--legacy-peer-deps` when npm needed that only while applying an override.

## 0.1.29 - 2026-12-27

### Fixed
- The installer for Windows fills its progress bar when it is done, and no longer stands still with a **Next** button before its last page.

## 0.1.28 - 2026-12-27

### Added
- UanOps works on a Mac: it starts, follows and stops projects, shows how busy the computer is, opens the browser, folders and Terminal, installs Gitleaks and runs scheduled scans. It is little tested, which it also says itself.
- There is an app for the Mac, in a `.dmg`, for Intel and Apple silicon. `tools/build-mac.sh` makes it.

### Changed
- The window cannot be made so small that buttons get out of reach.
- The README and the install guide say that the downloads are not signed yet, why, and what to do until then.
- **Settings** offers to install CVE Lite and Safe Chain as soon as UanOps has looked for them. Before, that took a scan.
- When Safe Chain is turned on for a project but not installed, **Packages** says so and offers to install it. Before, **Update** only failed.
- The manual says what to do when UanOps does not open on Linux, and has the commands to find, add and stop projects.

## 0.1.27 - 2026-12-27

### Added
- Packages for Linux: a `.deb` for Ubuntu, Debian and Mint, and an `.rpm` for Fedora. They bring what UanOps needs and put it in the menu.
- If a library for the window is missing on Linux, UanOps says which one and how to install it, also when it was started from a menu. `uanops check` names it too.
- Whoever builds UanOps on a Mac is told, in the window and in the terminal, that it cannot manage projects there yet. The build guide says why.

### Fixed
- On a small screen, the form for a new project scrolls. Before, **Add project** could be out of reach.
- On a small screen, the list of found projects shows more than one of them, and the text below it is no longer cut off.
- On Linux, the desktop knows the window as UanOps instead of Rune.

## 0.1.26 - 2026-12-27

### Fixed
- **Browse** opens the folder window when you add a project. Before, it only said that the window did not open.

## 0.1.25 - 2026-12-27

### Added
- An installer for Windows. It installs UanOps for you only, without administrator rights, puts it in the Start menu and under **Installed apps**, and says when Node.js or Git is missing. The zip is still there.
- **Settings > What UanOps needs** lists Node.js, Git, curl and the package managers your projects use, on each machine with projects. **Check again** also finds what you installed while UanOps was open.
- The dashboard says when one of them is missing, or when Node.js is older than a project asks for. So does **Add project**.
- `uanops check` says the same in a terminal.
- The first screen always has **Check again**, for Node.js and Git installed while UanOps is open.

### Changed
- A project that cannot start because npm, pnpm, Yarn, Bun or Node.js is missing says so, and where to get it.

## 0.1.24 - 2026-12-27

### Added
- **Settings > New projects** has port ranges. Projects you add get a free port from these, unless they name one themselves. Also as `settings set ports 4100-4199`.

### Changed
- With pnpm, Yarn and Bun, a vulnerable package that another one brings in is now fixed by updating that other one, as with npm. An override is used only where no such update exists within the same major version.
- In a small window, the buttons and tabs of a project go on to the next line instead of being cut off, **Overview** and **Git** put their panels below each other, lists leave out less useful columns, and the lower part of the sidebar stays in view.
- This edition is called UanOps CE, for Community Edition. The program is still `uanops`, and projects and settings stay where they are.
- **Check for a new version** looks at the public repository, once that has releases.

## 0.1.23 - 2026-12-27

### Added
- CVE Lite can scan with a vulnerability database on your computer instead of asking osv.dev. **Settings > Tool options** downloads, updates and removes it. It is off until you turn it on, and UanOps says when it is older than a week.
- Under **What looked at it**, a report of a project can be saved as a web page, SARIF, CycloneDX or SPDX.
- **Tool options** also has an advisory server of your own for CVE Lite; how long new versions wait, which packages need not wait and your own registries for Safe Chain; and looking inside encoded text and reporting allowed lines for Gitleaks.
- Commands: `tools database` and `tools report`.

### Changed
- A scan is made again when CVE Lite asks another source than before.

## 0.1.22 - 2026-12-27

### Fixed
- **Refresh** could say that it was done before it had looked, when it was pressed at the moment an earlier look ended.

## 0.1.21 - 2026-12-27

### Changed
- The buttons at the top of a project keep their place: always the same ones, in the same order and as wide, on every tab. What cannot be used now is grey. What is being done, such as "Starting", stands below the project's name.

### Added
- The packages come with the source code of the same version.

## 0.1.20 - 2026-12-27

### Fixed
- A dashboard line about several projects, such as "Look: Tidepool and 2 more", opened the list of all projects, with another one still selected beside it. **Check security** there then checked that other one. The list now shows only the projects of the line, with one of them selected. The numbers at the top do the same.
- What a check found is no longer shown on the page of another project.
- A press on the dashboard cannot reach another line when the list changes at that moment.
- **Clean up** counts the overrides that CVE Lite calls unnecessary, and opens exactly those.
- Numbers and **Updates by size** no longer open a page with an earlier selection.
- Security, recent activity and the numbers at the top cut off words in a window about 1200 wide.

## 0.1.19 - 2026-12-27

### Added
- Gitleaks as an optional tool, off until you turn it on in **Settings**. It looks for passwords and keys in your commits before every push from UanOps, also with an update or a pull request. If it finds something, nothing is pushed, and the **Git** tab shows where it is. **Push anyway** lets a false alarm through.
- `tools run gitleaks <project>` looks without pushing, and with `--all` in every commit.

## 0.1.18 - 2026-12-27

### Added
- More of what CVE Lite says about overrides has a button. One that lets in a major version no package accepts gets a limit, one that the lockfile does not follow is applied, and one that is only installed wrongly leads to a reinstall. Where there is no button, UanOps says why.
- CVE Lite now also checks overrides against the npm registry, and finds packages that are no longer supported or that hold back a fix.
- An open vulnerability shows which files of your project use the package.
- **Settings**, under **Security tools**, looks for newer versions of CVE Lite and Safe Chain. They are updated when you press the button, and the old version comes back if the new one does not work. `uanops tools updates` and `uanops tools update` do the same.

### Changed
- UanOps comes with CVE Lite 1.50.0.
- An old copy that pnpm keeps but nothing uses is no longer reported as an override that does not work.

## 0.1.17 - 2026-12-27

The first numbered build. Earlier ones all called themselves 0.1.0-dev.

### Changed
- UanOps no longer says it is up to date when there is no published release it could compare with.
- On Windows, commands typed in a terminal now show their answer there. `uanops version` says which version it is.
- `tools/package.sh` makes the packages for Windows and Linux, with the licences of everything inside and checksums.
- The manual has a page about installing, updating and removing UanOps, and what it connects to.
- When WSL does not answer, a line at the top says so and leads to what to do. A damaged helper in WSL is replaced by itself.
- UanOps is licensed under the GNU Affero General Public License, version 3. Settings, under **UanOps**, says so.
- A project's **Output** tab is now **Logs**: what its server prints, what UanOps did with it, and what the last update printed, with one box to find something in all of them.
- In a narrow window, table headings stay above their columns, less useful columns make room, and the search box moves to its own line.
- On Windows, a server that ends normally is no longer taken for a crash when its exit code comes a moment late.
- What can be clicked now looks like it: small buttons have an outline, names that lead somewhere are underlined, the pointer becomes a hand, and everything lights up under it.
- The app is now called UanOps, with its own logo and icon. The program is `uanops`, and variables start with `UANOPS_`. The first start moves the data folder of the old name, in Windows and in each WSL distro, to the new one; a scheduled task of the old name is replaced. Do not open the old program afterwards: it would start with an empty list.
- The dashboard has everything from the approved design, on real projects: Add project and Scan all, updates waiting beside each project, Open for what runs, how busy the machine is, updates by size, updates applied in each of the last twelve weeks, and recent activity.
- Needs attention lists things to do, most urgent first, each with where it leads. The same update in many projects, or one reason why many cannot be reached, is one line.
- While updating, a check that failed before the update says "Already failing", and "Still failing" afterwards. "Fails" is only what the update broke. Where a check cannot run because Next.js 16 removed `next lint`, UanOps says so.
- Updates that turned out to be too new to install yet have their own part of a project's list, with when they can be tried. They cannot be ticked and are not counted until then; after a commit they looked like updates that had not worked.
- When a vulnerable package cannot be updated because another one does not accept the fixed version, UanOps says which one, what it accepts, and whether there is a newer release of it: on the project's page, Patches, Security, the dashboard and in `patches scan` and `patches list`. Such an update is never ticked by itself or made in several projects at once; it can still be forced on the project's own page.
- A project's Settings has its panels in two columns, with Remove last.
- When a program such as Bun or pnpm is missing on Linux or in WSL, the message says so and where to get it, instead of "No such file or directory".
- The start command suggested for Vite, Astro and Angular projects names the port. They ignore the `PORT` variable, so their server ran on another port than UanOps watched.
- A project without a `dev` script gets its `start` script as start command.
- Windsurf is now called Devin Desktop and is opened with `devin-desktop`.

### Fixed
- Every page fits in a narrow window. The dashboard, Security, Patches, Dependencies, Logs, Settings and Help ran off the right edge; panels beside a list now go below it.
- A secret in a `.env` file is also hidden when its value has escaped quotes or backslashes in it.
- When a server stops straight away, the last line it printed is written down without the project's secrets.
- Two pull requests opened within the same second no longer get the same branch name. The second one failed and took the local branch of the first with it.
- **Refresh** stays in its corner. While UanOps looked, its longer text could push it to a second line and back every few seconds.
- In a narrow window, the list of updates in a project keeps its columns: the panels beside it move below it. Lists of commits leave out the author, so that the titles fit.
- When UanOps is closed or killed in the middle of an update, the npm it had started no longer goes on. It could install the update over the files that **Put it back** had just restored.
- The **Git** tab no longer commits while no branch is checked out: such a commit is lost at the next switch. It says so instead, as updates already did.
- After a forced stop, UanOps waits until the server has let go of its port. It could say that something else uses the port, or fail to restart.
- Screen readers are told whether a box is ticked.
- On the dashboard, ports of five digits and short uptimes fit in the list of what runs.
- While an update or the Biome setup runs in a project with many checks, the last steps are no longer drawn over the text below them.
- In a narrow window, the buttons at the top of a project's page go to a second line instead of off the edge.
- Text for an assistant or the clipboard also hides secrets that were encoded for an address or in JSON, and those in `.env` files higher up in the repository.
- An edit you make in `AGENTS.md`, `CLAUDE.md` or `tsconfig.json` while an update's pages are checked stays. Only what Next.js itself writes there is put back.
- CVE Lite and Safe Chain are installed with everything they need at the exact versions that were tried, each checked against its checksum.
- A folder that already has its packages is added after you say that you installed them yourself (`projects add --trust` and `projects find --add --trust` on the command line). Before, packages that came along in an archive were taken for yours, so that looking at the project could run them.
- On the first screen, the box about Node.js and Git is no longer cut off in a narrow window.
- The window opens whole on the screen, instead of partly behind the taskbar or past the edge, and opens where and as large as it was left.
- The icon has a thin edge and larger letters, so that it can be seen on a dark taskbar.
- What you change in package.json while an update runs is no longer lost or taken for part of the update. When files have to be put back, your version is kept as a stash in Git.
- After an update that was cut short, putting it back keeps what you did to those files since as a stash too.
- An override that fixes an old copy of a package no longer takes a newer major version of it back: with npm and pnpm it is limited to the old ones, with Yarn and Bun it is left out.
- Overrides work with pnpm 11, which reads them from `pnpm-workspace.yaml` only. An override that has no effect is told.
- When an update fails with pnpm, the old versions are really installed again, and a `pnpm-workspace.yaml` that pnpm made is removed. If the update stays, it is committed with it.
- An update is not committed while no branch is checked out, as in the middle of a rebase.
- A pull request that fails leaves the project on the branch it was on, whatever its name is, and switching branches may take as long as its hooks need.
- A script that changes folder or settings on the way, such as `cd web && vite build`, is no longer run in part.
- npm also keeps a `yarn.lock` up to date that lies beside its own lockfile, so that is checked, put back and committed too.
- Updates can be committed when a folder has accents in its name, and the Git tab can commit hundreds of files at once on Windows, and files that were removed with `git rm`.
- An install that only tidies up the lockfile no longer blocks the next update.
- Overrides can be made in projects that need `--legacy-peer-deps`, and packages that pnpm may build through `allowBuilds` are built.
- Housekeeping removes only what is in the project's own folder: a folder name with a comma in it, or a package behind a link, no longer leads it elsewhere.
- Housekeeping leaves a project alone while another one in its folder, or around it, runs or is being updated, and leaves the package caches alone while anything is installed.
- Housekeeping keeps your own copy of the main branch whatever its name is, still lists the rest when branches cannot be compared, and does not offer an old pnpm store that projects may run from.
- A project is not started while its packages are being installed or removed, or while it is being deployed.
- Commands that belong to no project no longer obey the settings of the folder UanOps was started from.
- Packages that came with a repository are not taken for installed because of upper and lower case, or because Git gave an error.
- More kinds of passwords are hidden: `..._PWD`, `..._PASSPHRASE` and the like, long ones of small letters only, and quoted ones with spaces.
- Clearing the Next.js cache no longer follows a `.next` that is a link to another folder.
- Copied output, failed checks, browser errors and log entries leave out the secrets UanOps knows of, as answers to assistants already did.
- Before a folder is added whose Git settings start programs, UanOps shows them and asks whether you trust it (`projects add --trust` on the command line).
- A package with several vulnerabilities counts as one vulnerable package on the command line, for assistants and in what each tool found.
- Looking at a project no longer runs code from it before its packages were installed on this machine: Git ignores programs a folder names in its settings, pnpm and Yarn are not asked until then, npm does not see your own environment variables, and Biome is not run when `node_modules` came with the repository.
- On Windows, a file such as `code.cmd` in a project is not taken for your editor.
- What assistants get passes the hiding of secrets in one place, also errors and commands, and before it is cut. Ordinary words such as `development` are no longer hidden.
- If UanOps was closed while it opened a site's pages, the server it left is ended at the next start, and does not block the project. Starting a project does not end the page check of an update under way.
- The page check compares only whether pages open when the browser started on one side only.
- The Lint tab shows messages and places for Biome before 2.4 too, and does not start Biome again while it is still looking.
- A scan does not fail when npm reports an error without a text.
- `settings list` showed the values after `vercel` beside the wrong names.
- Notes about overrides are hidden as soon as CVE Lite is turned off, not after the next scan.
- A vulnerability said "No fix yet" although a fixed version was out, when npm names only the last vulnerable version. The first safe one is looked up now.
- After an update of many packages, the list pushed Commit and Undo out of the window. The list now scrolls and the buttons stay in view. The same goes for a long reason why nothing was updated, and for Applied updates.
- A security update could put a package at an older version than it had, when an override for another copy named a lower one.
- A script that starts scripts in the packages of a workspace (`npm run build --workspaces`, `pnpm -r`, Turborepo, Lerna) was run as a check without looking at what those do. They are looked into now, and unknown steps are left out and named, as elsewhere.
- Settings showed npm's advisories with a grey "On" that looked like a switch that could not be used. It now says "Always on".
- Undoing an update no longer reports the vulnerabilities that come back with it as new.
- "Pull request opened" is no longer framed in red like a problem.
- Stopping a server that had already crashed no longer reports the crash a second time.
- A crash of a server that is not started again by itself is noticed within seconds, as Settings says, and no longer only with the next status check.
- The Overrides panel said "Nothing wrong with them" when CVE Lite had not looked but Safe Chain was installed.
- An editor that does not open is reported instead of nothing happening.
- With Safe Chain on, an update could fail over a version nobody asked for: npm picked one that was too new from its own cached list, because the range in package.json allows it. The exact versions are installed first now, and the ranges written afterwards.
- Connecting to WSL is tried up to three times when `wsl.exe` itself fails, as it can on a busy computer.
- The look-up of a lockfile in Safe Chain's list no longer includes the project's own name, which could be that of some malware.
- An install that was stopped halfway, by Cancel or by closing UanOps, could leave cut off files in packages that npm then took for installed; putting an update back did not repair them. UanOps now marks an install while it runs and starts from scratch after one that did not finish.
- CVE Lite is asked once more when osv.dev drops the connection.

### Added
- Choose on the Git tab which files to commit. The files of an update or a Biome setup that waits are not ticked, and **Commit it first** gives them their own commit.
- The default message of a commit names up to three files, or the folders the files are in.
- Copied lint errors about list keys say to check that a new key is unique in the real data.
- **Housekeeping**: measures build output, installed packages, package caches and merged branches on every machine with projects, and removes what you tick. Each is checked again first: nothing goes from a project that runs, that has an update waiting, or that Git keeps part of. It also lists stashes and work that is not committed or pushed. On the command line: `uanops tidy`.
- `uanops mcp`: a coding assistant such as Claude Code can look at your projects, updates, vulnerabilities, lint and browser errors, server output, check results and activity over the Model Context Protocol. It cannot change anything. Values from `.env` files are replaced by their names, and the usual forms of keys are hidden. Settings has the command that connects it.
- `uanops projects set <id> hold|release <package>`.
- Updates check the site itself: UanOps starts the project, opens up to 8 of its pages in a hidden browser before and after the update, and tells what is newly broken. Problems that were there already are listed too.
- Errors and warnings from the browser, for projects that run in development with Next.js 16: on the Output tab, on the dashboard, and to copy for a coding agent. `projects browser` shows them on the command line.
- A bar above each page shows where you are, and goes back and forward as in a browser. Also with Alt and the arrows, or the extra buttons of a mouse.
- Copy buttons: for lint errors, checks that fail, vulnerabilities, output, folders, commits, messages and commands in the manual. Lint errors, checks and vulnerabilities are written so that they can be handed to a coding agent as they are.
- Where a project's lint script cannot run (`next lint` with Next.js 16, or a linter that is not installed), UanOps says so and can set up Biome, with the settings of another project or Biome's own. It shows what Biome finds by rule, opens the editor at a line, and makes a rule a warning or turns it off. It goes like an update: checks before and after, then commit or undo. Also as `patches lint`.
- Projects that use Biome have a Lint tab with what it finds, also after its setup was committed. Errors are also under Needs attention on the Overview.
- Fix from a project's Security tab: the vulnerable packages that need no decision, all at once or one by one.
- CVE Lite fixes overrides it can fix by itself, of one rule or of all, from the Security tab or with `patches overrides`. It goes like an update: checks before and after, a new scan, then commit or undo. When a vulnerability comes back without an override, everything is put back.
- CVE Lite's change log is kept for each project, with what became of each update: on the Security tab, or with `tools log`. Without CVE Lite there is none.
- An update after which not everything could be scanned says so, instead of "Fixed".
- Help: a manual of 14 pages in `docs/manual`, also inside UanOps with F1 or Help in the sidebar. It opens at the page about the screen that is shown, can be searched, and its pages are in Ctrl K.
- Tooltips on every button and tab, and on many panels. With F2 they show at once; otherwise when the pointer rests. A test fails when a new button has none.
- Beside the Projects list: how safe the project is, when it was checked, and a button that checks it. The Security column says Clear, Incomplete or Not checked instead of nothing, and leads to the project's Security tab.
- A project's page has a Security tab: its vulnerabilities, where each comes in and how it is fixed, which tools looked and when, and what CVE Lite says about its overrides, by rule.
- CVE Lite can be run on one project by itself, in about a second: Check security on every project's page and beside the Projects list, for all projects on the dashboard and Security, Ctrl K, or `tools run cve-lite <project>`. What it finds replaces what it found before; the rest of the scan stays. The message afterwards leads to the results. When it fails, what was known stays.
- Every commit has a default message, shown in grey where it can be replaced: for an update, for several updates at once, and on the Git tab, where it says which files changed. The list of packages and checks below the message of an update can be left out. `patches commit`, `pr` and `commit-all` take `--message` and `--no-list`.
- Several finished updates can be committed, or committed and pushed, at once: `Commit finished` on Patches and Security, or `patches commit-all`. It lists them first. Projects where the update broke a check or a vulnerability is still there are named but not offered; those with a check that failed before too, or without checks, start unticked; and nothing is committed that cannot be pushed because the remote is ahead.
- Checks can be chosen per project, under Settings > Checks or with `projects checks` and `projects set <id> check`: switch one off, use another command, add your own, or allow a step that UanOps leaves out because it does not know it. An allowed step is tied to its exact command, and also runs with installs and prepared updates.
- Projects with several packages (npm, pnpm, Yarn and Bun workspaces): scans, updates, undo, commits and Dependencies cover the package.json of every package, and the versions in a pnpm or Bun catalog. Updates say which packages they are in. A folder that is one package of such a project says which folder to add instead.
- Yarn (1 and newer, also with Plug'n'Play) and Bun (`bun.lock` and `bun.lockb`): scans, updates, overrides, undo, reinstall, Dependencies, CVE Lite and Safe Chain work as they do for npm and pnpm. Versions that Yarn itself holds back for being too new are left out, or taken at the newest version that is old enough.
- A first screen for when there are no projects: what UanOps does, whether Node.js and Git are installed and where to get them, and one folder to find all projects in. The folder is suggested when a usual one has projects in it.
- Add project takes a folder with several projects too, and lists them to choose from. `projects find <folder> [--add]` does the same in a terminal.
- New projects are scanned as soon as they are added.
- Vercel, off until turned on in Settings: a Deploys tab on linked projects with the latest deployments, and buttons for a preview and for production. Also as `vercel list` and `vercel deploy`. It uses the `vercel` command where the project lives, so UanOps keeps no token.
- Schedule, in Settings and with `schedule`: scans, updates prepared once a day and a weekly summary to the webhook. With "Also while UanOps is closed", Windows Task Scheduler or systemd starts UanOps for a moment every hour to do what is due. All of it is off until turned on.
- Prepared updates, per project: security fixes, or all but new major versions, are installed and checked by themselves and then wait to be tried. They are never committed or pushed. If a check breaks, everything is put back, and the same updates are not tried again. What waits is on the dashboard and in Notifications.
- Projects in Windows folders can be started, stopped, scanned, updated and reinstalled from the Windows app, with npm or pnpm, CVE Lite and Safe Chain, as those in WSL can. Stop first presses Ctrl+C for the server, then ends every process it started. Servers go on when UanOps closes. When Node.js, Git or pnpm is missing in Windows, UanOps says so and where to get it.
- Terminal: shells inside UanOps, in the folder of a project in WSL or on this computer, one to a tab. They run on while another screen is shown, and end with UanOps. A project's Terminal button and Ctrl K open one there; Settings can send them to Windows Terminal or the system's terminal instead.
- Claude Desktop, Orca and Hermes as optional buttons for opening a project, beside Editor and Terminal and in Ctrl K. All are off until turned on in Settings or with `settings set <claude-desktop|orca|hermes> on`.
- Notifications: crashes, updates that went wrong and new critical or high vulnerabilities, with how many are new in the sidebar. Pressing one opens where to look; they can be marked as read, dismissed or cleared. `notifications list|read|clear` do the same from a command.
- A webhook for crashes and new critical vulnerabilities, for Slack, Discord or anything that takes JSON. Only its host is ever shown or logged.
- Settings: how often status is checked, how long a scan is reused, scans UanOps makes by itself, editor and terminal, CVE Lite on or off, Safe Chain for new projects, and the theme, which is now remembered. `settings list` and `settings set` do the same from a command.
- Ctrl K, or `/` outside a text box, finds any project or page and starts, stops, restarts, scans, updates or opens a project from the keyboard.
- A routine update whose version is too new for Safe Chain goes to the newest version that is old enough instead, unless that one is deprecated, has a known vulnerability or cannot be looked up. Security fixes wait, because an older version is not known to fix the problem.
- With Safe Chain on, an update leaves out the packages it would refuse for being too new and installs the rest, where one of them used to stop everything. It says what was left out and when to try again: with the result, in the list of updates, in Logs and in `patches apply`.
- Every table sorts by its columns: once, the other way, and back to its own order. The choice is kept for the next time.
- A box above a project's updates ticks all of them, without those on hold or without a fix, and says how many are new major versions. "Security fixes only" goes back to the suggested ones.
- A project's name opens the project wherever it is shown, and the way back leads to the page it was opened from.
- Logs: everything UanOps did and noticed (starts, crashes, updates, commits, settings, newly published vulnerabilities), from the window and from commands, with filters and Find; and the output of any project beside it. The last few are on the dashboard. `activity` lists them. Passwords in addresses and access tokens are not written down.
- Dependencies: every package of every project, also those that come in through others, with the versions in use, where versions differ, and who has which. Find takes `name@version`. `packages find <name>[@<version>]` does the same.
- Aikido Safe Chain as the first install gate. Turned on per project (Settings), for all at once (Security) or with `projects set <id> safe-chain on`, every update, reinstall and undo by UanOps goes through it. Downloads of known malware and versions younger than 48 hours are refused, and the whole lockfile is looked up before and after, because Safe Chain itself does not see cached packages. No install script runs before that. A gate that is turned on but missing or failing blocks the install. Installed with one button or `tools install safe-chain`.
- Projects whose installed packages differ from their lockfile, which audits do not see, are found by every scan and listed on Patches. Reinstall, there or on the Packages tab, installs what the lockfile says, leaves package.json and the lockfile as they are, and runs the checks. An update does this first when needed. `patches reinstall`.
- CVE Lite as the first security tool beside the package manager's audit: installed with one button or `tools install cve-lite`, into UanOps's own folder. Its findings join the same list, with who found each one and how likely an attack is; its override rules (OA, PD) fill the Overrides panel, by project and package. Overrides are shown, not changed.
- Security shows real vulnerabilities: one row for each problem however many projects have it, with its own severity and advisory, the affected projects, and a button that fixes them. What could not be checked is listed, so it does not pass for clean.
- UanOps looks for a newer release of itself when it opens, and from the sidebar or `release check`. It only links to the release page.
- Updating packages, per project: tick them on its Packages tab (security fixes that are not a new major are ticked already). UanOps installs them in the project's folder, runs its types, lint, tests and build before and after, scans again, and shows what broke. Then: commit, commit and push, open a pull request (draft when something is wrong), or undo. A failed or cancelled install puts everything back. Patches does the same for several projects at once, each checked by itself. `patches apply|undo|commit|pr|history`.
- While updating: every step with its time and result, and what the running command prints.
- An update that is cut short, for instance by closing UanOps, is noticed the next time and can be put back with one button. Two windows cannot update one project at once.
- Checks run only steps UanOps knows (Next.js, TypeScript, ESLint and the like). Others, such as a script that syncs a database, are left out and named; a project's own unknown install scripts are not run either.
- A start command such as plain `next dev` finds the project's own tools (it ended with code 127).
- A vulnerable package now aims for the version that fixes it instead of the latest, and every copy of it is fixed when it comes in several ways.
- Project page with Overview, Output, Git, Packages and Settings. New there: version, Node, CPU and health; recent commits and scripts; clearing the Next.js cache and dev lock file; a filter on output; commit, push, pull, branches and stash; holding packages; scanning one project; editing or removing a project; a health check address; pulling before start. Browser, Editor, Terminal and Files open the project in your own programs.
- Cargo workspace: `uanops-core` (no UI dependency) and `uanops-app` (binary `uanops`, `gui` feature on by default).
- Agent protocol (JSON-RPC over stdio) and `uanops agent --stdio`: `hello`, `run`, `read_file`, `port_open`, `spawn`, `kill_group`, `group_alive`; login-shell environment capture.
- "Ink" UI on invented data: Dashboard (landing screen), Projects, Patches, Security and Project detail with six tabs, each in dark and light. Replaces the first Projects and Patches mockups. Action buttons are not wired yet.
- The window shows real projects: names at once, then ports and git, refreshed every 30 seconds by a worker thread. `gui --sample` shows the full design on invented data.
- `projects list|show|import` with `--status` and `--json`; the registry is saved in the data folder (`UANOPS_DATA_DIR` overrides it).
- A turning arc marks each project while it is scanned, and Patches shows which projects a scan is on and how far it is. Project columns stay aligned beside long change counts.
- Add project, in the window and as `projects add <folder>`: choose this computer or a WSL distro, then the folder; name, port and commands come from its package.json. Copying the project list of a UanOps inside a distro is now an option there, not the way in.
- A list of issues, now on GitHub: Yarn, Bun, and starting and scanning projects in Windows folders.
- Package scanner for npm and pnpm: outdated packages, vulnerabilities and overrides across all projects, five at a time, kept for an hour or until the dependency files change. Patches screen by package, Packages tab per project, `patches scan|list`. A tool that fails or times out is shown as such. Read-only: applying updates is not built.
- Production servers (`projects start --production`, "Build and start"), start with UanOps, restart after a crash (five tries), environment variables per project, a 10 MB limit on logs.
- The Windows app keeps a distro attached while servers run in it, also after it closes.
- A restart of the machine no longer shows servers as crashed.
- Start, Stop and Restart from the window and the CLI (`projects start|stop|restart|logs`), with output, uptime and memory. Stop succeeds only when every process of the server is gone. A server that ends by itself shows as crashed.
- The Windows exe manages projects inside WSL: it carries the Linux agent and installs it on first connect. First run offers to connect a distro; `projects import --from wsl:<distro>` does the same. `hosts list`. Build with `tools/build-windows.sh`.
- `UANOPS_DATA_DIR` must be a full path.
- `Host` trait with `LocalHost` and `AgentHost` (WSL). Agent protocol 4: concurrent requests, a timeout on every command, cancel, IPv4 and IPv6 port checks, version check on connect. Replaces `WslAgent`.
