# Updates

UanOps installs updates in the project's own folder, on your computer. You try the project there, and commit when you are happy with it. Nothing is committed by itself.

## Update one project

1. Open the project and its **Packages** tab.
2. Tick what you want. Security fixes that are not a new major version are ticked already.
3. Press the **Update** button.
4. Watch the steps. UanOps runs the project's checks, installs the updates, runs the checks again and scans once more.
5. Start the project and try it.
6. Press **Commit**, **Commit and push** or **Open pull request**. Or press **Undo** to put everything back.

Stop the project before you update it.

## What comes along

An update can bring other packages with it. **What comes along**, below the list, tries the ticked updates on a copy and shows which other packages would be added, removed or changed. Known vulnerabilities among them come first, and then what has to wait because it is too new. Nothing in the project changes. This works with npm and pnpm.

The result of an update names them too, so you see them before you commit.

## Pages

A build can pass while a page is broken. For a site, UanOps therefore starts the project, opens the home page and up to 7 pages linked from it, and stops the project again. It does this before and after the update and compares the two.

**Pages** fails only when something is wrong that was not wrong before: a page that no longer opens, or a new error in the browser. What was wrong already is listed with the update, so you can look at it another time.

- The browser is Chrome, Chromium, Edge or Brave, on the machine the project is on. For a project in WSL, that is a browser inside WSL. You do not see it, and it does not use your own profile.
- Without a browser, UanOps only sees whether the pages answer.
- UanOps does not fill in forms or sign in, and leaves out addresses that look like they sign out or delete something. Known visitor counters are blocked.
- The site runs with the project's own settings, so opening a page reads from the same database as when you start it yourself.

It takes about half a minute for a middle-sized site. Switch it off in the project's **Settings**, under **Checks**.

## What the checks say

- **Passes**: it works.
- **Already failing**: it failed before the update too, so the update is not to blame.
- **Still failing**: the same, afterwards.
- **Fails**: the update broke it. Look at the output, then fix it or undo the update.

The checks are the project's types, lint, tests, build and pages, as far as it has them. Choose them in the project's **Settings**, under **Checks**.

## When Lint cannot run

UanOps says so on the **Packages** and **Lint** tabs, and can set up Biome instead. See [Lint](lint.md).

## Install scripts

Some packages want to run a command on your computer when they are installed. Undo puts files and versions back, but not what such a command did. UanOps therefore installs every update with these commands switched off, with npm, pnpm, Yarn and Bun, and asks you first.

1. If an update brings a command that is new to the project, UanOps stops, puts everything back and shows the package and its command on the **Packages** tab.
2. Press **Allow** or **Refuse**. Tick **Same answer in all projects** if it holds everywhere.
3. Press **Update again**.

- Some packages need their command to work, for example because it fetches a program for your system. If you refuse it and a check fails, that may be why.
- You are asked again when a later version wants to run another command. UanOps compares the command itself, not the files it starts. A new version of a package you allowed can do something else with the same command.
- What your project itself already allows is not asked about: approved packages with pnpm, trusted packages with Bun, `dependenciesMeta` with newer Yarn, and `allowScripts` with newer npm. What those hold back stays off. npm 12 holds back everything that is not approved; the update then says which package it was, and `npm approve-scripts` with its name approves it.
- A version that was installed before the update is not asked about either, because its command ran back then.
- Updates that UanOps prepares by itself never allow anything. With **Ask me**, they wait for your answer.

Your answers are in the project's **Settings**, under **Install scripts**. **Ask again** forgets one.

If you do not want to be asked, choose something else under **Install scripts** in the main **Settings**, or in the Settings of one project:

- **Ask me**: as described above. This is how UanOps starts out.
- **Same as my package manager**: scripts run as they would in a terminal. npm 11 and older and Yarn 1 run all of them. pnpm, Bun, npm 12 and newer Yarn go by what is approved there. Updates that UanOps prepares by itself then run them too, while you are away.
- **Never run**: scripts stay off. That includes packages you have allowed, packages that your package manager has approved, and the install scripts of the project itself, such as `postinstall`. The update says what was skipped, and an undo does not run them either. If something is missing after that, run it yourself in a terminal.

With the first two, a package you have allowed or refused keeps that answer. With Safe Chain on, packages are checked before any of their commands run.

This holds for what UanOps installs. If you install packages in a terminal, your package manager goes by its own rules.

## Update several projects

**Patches** lists updates by package, over all projects. The buttons there update every project that needs it. Each project is installed and checked by itself, so one that breaks does not stop the others.

When they are done, **Commit finished** lists what is ready and commits it, or commits and pushes it. Projects that need a look first are named with the reason.

## Why an update is not offered

- **Too new to install yet**: Safe Chain refuses versions younger than 48 hours, or the time you chose in **Settings**. The list shows them in a part of their own, with the hours left, and they cannot be ticked until then. When there is an older version that is old enough, the update can be ticked and says which one it goes to for now. Packages that an update brings along also go to a version that is old enough. When there is none that fits, that update is left out and says what it waits for, and the others are installed. With Yarn and Bun, Safe Chain then stops the whole update and everything is put back.
- **Held back by another package**: a package that uses it does not accept the fixed version. UanOps says which one, and whether there is a newer release of it. You can still tick it on the project's own page. That forces the version with an override and may break the other package.
- **On hold**: you pressed **Hold**. Press **Release** to be offered it again.
- **No fix yet**: nobody has published a fixed version.

## New major versions

A new major version can need changes in your code. Those are never ticked for you. Update them one at a time, so you know which one broke something.

## If you keep working meanwhile

An update can take minutes. Leave `package.json` and the lockfile alone until it is done.

- If you change them before UanOps starts to install, nothing is updated and your change stays.
- If you change them while it installs, everything is put back. Your version is kept as a stash, which you find in the project's **Git** tab.
- If you change them while the last checks run, your change stays. UanOps then no longer undoes or commits that update, so use Git for it.

If UanOps was closed in the middle of an update, the project says so when you open UanOps again, and whatever the update still had running is ended. **Put it back** restores the files and packages. It also keeps what you did to those files since as a stash.

## The commit message

Each update has a default message, shown in grey. Type your own to replace it, or press **Edit** to change the default. Untick **List packages and checks** to leave out the list below it.

## Reinstall

If the installed packages differ from the lockfile, UanOps says so. **Reinstall** installs exactly what the lockfile says and changes neither `package.json` nor the lockfile.

If none of the packages is installed, as after a fresh clone, the panel says **Packages are not installed**. Press **Install packages**. If you press **Start** first and the project cannot run without them, UanOps offers **Install and start**. Without a lockfile, install them once in the terminal, so that you decide on the versions.

## What was changed before

Open the project's **Logs** tab and press **Changes**. Each update says what went from which version to which, and which checks passed, failed or did not run. **Failed as before** means that the update did not break it. A check that is switched off is listed as not run, never as passed. What was undone, put back, committed or reinstalled is in the list too. It does not need CVE Lite, but includes what CVE Lite recorded.

The list begins with version 0.1.31. Older entries are only there for projects that CVE Lite looked after.

`uanops patches changes <project>` prints the same list. With `--json`, each entry also has the project's ID, the time and the commit the project was on.
