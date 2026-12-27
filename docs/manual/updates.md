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

## Update several projects

**Patches** lists updates by package, over all projects. The buttons there update every project that needs it. Each project is installed and checked by itself, so one that breaks does not stop the others.

When they are done, **Commit finished** lists what is ready and commits it, or commits and pushes it. Projects that need a look first are named with the reason.

## Why an update is not offered

- **Too new to install yet**: Safe Chain refuses versions younger than 48 hours, or the time you chose in **Settings**. The list says when you can try again.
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
