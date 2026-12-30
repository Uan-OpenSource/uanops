# Security

UanOps looks for known vulnerabilities in the packages your projects use, including those that come in through other packages.

## Check a project

1. Press **Check security**. It is on every project's page and beside the list of projects.
2. Wait about a second.
3. Press **See results** in the message that appears.

This runs **CVE Lite**, a tool that compares the project's packages with a public list of vulnerabilities and looks at its overrides. It reads and reports. It changes nothing in the project.

If the button says **Install CVE Lite**, press it once. The tool goes into UanOps's own folder, not into your project.

## Projects you just cloned

A project can contain programs, so UanOps does not run any of it just to look. Until its packages are installed on this machine:

- pnpm and Yarn are not asked for updates, because both can run files of the project. The scan says so.
- npm is asked, but does not see your own environment variables.

Biome is not run at all if `node_modules` is part of the repository. If you do not know where a project comes from, read it before you install or start it.

## Check security or Full scan

- **Check security** runs CVE Lite alone. It takes about a second.
- **Full scan** also looks for new versions and asks the package manager's own audit. It takes a few seconds more.

If a project has not been scanned yet, or its packages changed since, **Check security** makes a full scan.

## All projects at once

Press **Check security** on the dashboard or on the **Security** screen. To check one project again there, select a problem and press **Check again** beside the project.

## Read the results

- **Critical** and **High**: fix these first.
- **Moderate** and **Low**: fix them with your next updates.
- **Fixed in** is the version to go to. "New major" means it may need changes in your code. "Held back" means another package does not accept it yet.
- **New** marks one that is published as a CVE, but not in the OSV database yet. CVE Lite finds these early. The audit of your package manager does not know them, and often there is no fixed version yet. This needs CVE Lite 1.51 or newer: **Settings** shows which one you have.

On a project's **Security** tab, press a vulnerability to see where it comes in, how to fix it, which tools found it and how likely an attack is. **Go to its update** opens the place where you install the fix.

## Fix vulnerabilities

1. Open the project's **Security** tab. Stop the project first if it is running.
2. Press **Fix packages**, or open one vulnerability and press **Fix this**.
3. Watch it on the **Packages** tab. UanOps runs your checks, installs the safe versions, runs the checks again and scans.
4. Try the project, then commit or undo.

This takes only fixes that need no decision. New major versions, packages that are held back and versions that are too new stay on the **Packages** tab for you to choose.

## Overrides

An override in `package.json` forces a version of a package that others bring in. CVE Lite checks them by rule, with numbers such as OA008. You find them on the project's **Security** tab, below the vulnerabilities. Press a rule to read what it found.

**Copy** takes over what one rule found, and **Copy all** everything about the overrides, for a colleague or a coding agent. It names the project and its folder, the override as it is now, what is wrong and the fix.

Most of these have a button. Press **Fix** below the list, or open a rule and press **Fix this one**. UanOps shows what will change first:

- An override that is no longer needed is removed.
- One in the wrong place is moved to where your package manager reads it.
- One that lets vulnerable versions in gets a higher lowest version.
- One that lets in a major version no package accepts is limited, such as `>=7.5.1` to `>=7.5.1 <8`.
- One that the lockfile does not follow is applied by installing again.
- If only the installed packages are out of step, the button is **Reinstall packages**.

A package only moves when its version no longer fits the new range. With Safe Chain turned on, UanOps then takes the newest version that fits, is old enough and has no known vulnerability. If there is none, that override stays as it was: it is listed as left out, with the hours to wait, and the others are fixed.

UanOps never adds an override this way. Rule DM001 is about packages: their makers no longer support them, or they hold back a fix. Those have no button, because you have to choose what to use instead.

UanOps then installs, runs your checks before and after, and scans again. If a vulnerability comes back without the override, everything is put back. Otherwise you try it, then commit or undo. Nothing is fixed without you asking for it.

## Which overrides are still needed

An override stays in `package.json` long after its reason is gone. Press **Check which are still needed** under **Overrides and upkeep**. UanOps leaves out each one on a copy, asks npm or pnpm which versions they would take, and looks those up. It does so with your lockfile and with a new one. Nothing is installed and nothing in the project changes.

- **Still needed**: a known vulnerability comes back without it. You see which.
- **Not for security**: none comes back. You see the versions a new lockfile would take instead.
- **Cannot tell**: a registry did not answer or wants a login. This does not mean that it can go.

UanOps also leaves out all that are not for security together, because one can depend on another. If a new lockfile alone would get rid of a vulnerable version, it says so.

To remove some, tick them and press **Remove**. Nothing is ticked for you: an override can also be there because a newer version does not work. UanOps then installs, runs your checks before and after, and scans again. If a vulnerability comes back, everything is put back. Otherwise you try it, then commit or undo.

This works with npm and pnpm, not yet with Yarn and Bun, and goes by npm's list of known vulnerabilities. That list does not have those marked **New** yet, so look at them yourself before you remove an override. The answers are gone when you close UanOps or when the lockfile changes. In a terminal it is `uanops patches needed <id>`.

## False alarms

A rule can be wrong. OA008 for example complains about an old `minimatch` 3 when the override is `minimatch@^10`, which is only about version 10. Open the rule to see the override and the versions in the lockfile. When these prove that the finding is false, UanOps says so.

Press **False alarm**, say why if you like, and press **Mark it**. The finding then no longer counts in this project, **Fix** leaves it alone, and it moves to **False alarms** below the list. It counts again when you press **Count it again**, or when the override, the versions it is about or the finding change.

**Copy report** and **Open an issue** tell the makers of CVE Lite. The report has the override, the versions and what the tool said, but not the name or folder of your project. The name of a package is left out if your project's `.npmrc` gets it from another registry than npm's. Read it before you send it: UanOps sends nothing by itself.

You cannot mark a known vulnerability in a package this way, nor a finding that CVE Lite can fix by itself.

## Where a package is used

Open a vulnerability to see **Used in**: the files of your project that import the package. CVE Lite reads this from their text, so a package may still be used where it finds nothing, such as in a config file.

## The change log

CVE Lite keeps a record of what it checks and fixes. UanOps saves it for each project, and shows it in one list with what UanOps did itself: updates installed, put back, undone or committed. Press **Change log** beside CVE Lite on the project's **Security** tab. **Open its folder** shows CVE Lite's file, with one JSON object on each line. The list is also under **Logs**, then **Changes**, even without CVE Lite. See [Updates](updates.md).

The log stays on this computer. It grows to about 8 MB for each project, then the oldest part goes.

## Without asking osv.dev

CVE Lite asks osv.dev which vulnerabilities there are. It can also look in a database on your own computer, for example without internet or when package names must not go to that site.

1. Open **Settings** and find **Tool options**.
2. Press **Download database**. It is a download of about 230 MB, takes 550 MB of disk space, and needs 2 GB of memory while it is put together. With projects in both Windows and WSL, each gets its own.
3. Turn on **Scan with that database**.

The database is only as new as its last update, and UanOps never updates it by itself. After a week the dashboard, **Settings** and the project's **Security** tab say so. Press **Update database** then. If an update fails, the old one stays.

- Not checked in this way: packages that are no longer supported, and overrides against npm.
- The version it names as a fix can be older than what osv.dev and npm would lead to.
- Your package manager's own audit still sends package names to its registry.

If your company runs a server that answers like osv.dev, fill it in under **Your own advisory server** instead.

## Save a report

On a project's **Security** tab, under **What looked at it**, CVE Lite can write down what it finds:

- **Web page**: to read or to send to someone.
- **SARIF**: the findings, for GitHub and other tools.
- **CycloneDX** and **SPDX**: a list of everything the project uses, also called an SBOM.

It looks at the project again for this. The file goes into the folder `reports` in UanOps's data folder, which then opens. It names your packages, so look before you share it.

## Without CVE Lite

CVE Lite is optional. Turn it off in **Settings**, or do not install it. Its button, its notes about overrides and its change log are then gone. UanOps still finds vulnerabilities with your package manager's own audit, and still fixes them.

## Gitleaks

Gitleaks looks for passwords and keys in your commits before UanOps pushes them. It is off until you turn it on in [Settings](settings.md), and it sends nothing anywhere. **Tool options** in Settings has it look inside encoded text, report lines marked `gitleaks:allow` too, or never push with a finding. See [Git](git.md).

## Safe Chain

Aikido Safe Chain checks what is installed. It refuses known malware, and versions younger than 48 hours unless you choose another time in **Settings**, under **Tool options**. Turn it on in a project's **Settings**, or for all projects on the **Security** screen. **Turn off for all** is in **Settings**, under **Security tools**, and asks once more first: what UanOps installs is then no longer checked for malware. While it is on, UanOps installs nothing without it: if it is not installed yet, **Packages** offers **Install Safe Chain** in place of the update.

Whether Safe Chain is on or not, a package's own install command only runs when you allow it. See [Updates](updates.md).

## A clean result

"No known vulnerabilities" means that nobody has reported one for the versions you have. **What looked at it** shows which tools ran and when. If one of them did not finish, UanOps says so instead of calling the project clean.
