//! What each control does, in a sentence or two. One table for all of them, found by key, so that a control
//! gets its tooltip wherever it is shown; a test sees to it that a new button is not forgotten.
use super::*;
use rune::{Cx, HelpLook, Side};
use std::cell::Cell;

thread_local! {
    /// Tooltips on (F2): what has one answers at once, and is marked while the pointer is on it. And whether the theme is light.
    static SHOWN: Cell<(bool, bool)> = const { Cell::new((false, false)) };
    /// Whether keys go by the names of a Mac.
    static MAC: Cell<bool> = const { Cell::new(cfg!(target_os = "macos")) };
}

/// What to call keys: as on Windows and Linux, or as on a Mac.
pub(super) fn keys<'a>(other: &'a str, mac: &'a str) -> &'a str {
    if MAC.get() { mac } else { other }
}

/// Whether the theme is light, for controls that are made without a palette.
pub(super) fn light() -> bool {
    SHOWN.get().1
}

/// Before each view is made.
pub fn begin(s: &State, cx: &mut Cx<State>) {
    SHOWN.set((s.explain, s.light));
    MAC.set(cfg!(target_os = "macos") || s.mac);
    let mut look = HelpLook::system(true);
    (look.fill, look.ink, look.ring) = (c(0x262c35), paper(), Some((1.0, c(0x465061))));
    (look.radius, look.padding, look.font, look.max_w) = (6.0, [10.0, 7.0], inter(12.5, 450.0).lh(18.0), Some(290.0));
    (look.delay, look.on_focus) = (Some(if s.explain { 0.0 } else { 0.45 }), s.explain);
    cx.help_look(look);
}

/// The lines that name keys, for a Mac.
const MAC_TIPS: &[(&str, &str)] = &[
    ("go-back", "Back to where you were. Also Option and the left arrow, or the back button of your mouse."),
    ("go-forward", "Forward again, after going back. Also Option and the right arrow."),
];

/// By key; `x-*` is for all that start with `x-`.
#[rustfmt::skip]
const TIPS: &[(&str, &str)] = &[
    // The sidebar
    ("nav-0", "All projects at a glance, and what needs doing first."),
    ("nav-1", "Every project: start, stop, and open its page."),
    ("nav-2", "Updates for all projects, by package."),
    ("nav-3", "Known vulnerabilities in all projects, and which overrides need a look."),
    ("nav-4", "Every package of every project, and who uses which version."),
    ("nav-5", "What UanOps did and noticed, and what your servers print."),
    ("nav-6", "Shells inside UanOps, in a project's folder."),
    ("nav-7", "Choices for UanOps as a whole: checking, schedule, editor, security tools and alerts."),
    ("nav-8", "Crashes, updates that went wrong and new serious vulnerabilities."),
    ("nav-12", "What takes space on your machine and can be made again, to remove when you choose."),
    ("nav-9", "The manual, on the page about this screen."),
    ("tooltips", "Turns on instant tooltips: point at anything to read what it does."),
    ("find", "Go anywhere or do something by typing, such as \"start\" and a project's name."),
    ("theme", "Switches between dark and light."),
    ("release", "Asks GitHub whether a newer UanOps is out."),
    // Scans
    ("run-cve-lite", "CVE Lite looks for known vulnerabilities and risky overrides. About a second for each project. Changes nothing."),
    ("silent-help", "Opens the manual at what to do when WSL hangs."),
    ("licence", "Opens the full text of the licence in your browser."),
    ("setup-lint", "Installs Biome, writes its settings and the lint script, and shows what it finds. You can undo it."),
    ("lint-off", "UanOps no longer runs Lint for this project. Turn it on again on Settings, under Checks."),
    ("style-*", "Which rules Biome goes by: those another project of yours uses, or the ones Biome advises."),
    ("same-lint-*", "Opens that project, where Lint cannot run either."),
    ("lint-again", "Has Biome look again, after you changed the code or biome.json."),
    ("lint-rule-*", "Shows where it is in the code, and what you can do about it."),
    ("lint-place-*", "Opens your editor at this line."),
    ("lint-warn", "Still shows it, but it no longer makes Lint fail. This is written in biome.json."),
    ("lint-none", "Biome no longer looks for this. This is written in biome.json."),
    ("lint-read", "Opens the page about this rule on Biome's site."),
    ("fix-packages", "Installs the safe versions that need no decision, and runs your checks before and after. You can undo it."),
    ("fix-one", "Installs the safe version of this package and runs your checks before and after. You can undo it."),
    ("fix-overrides", "Corrects these in package.json. UanOps installs, runs your checks and scans again. You can undo it."),
    ("fix-rule", "Fixes only the overrides this rule is about. You can undo it."),
    ("record", "What was checked, fixed, undone and committed in this project, and when."),
    ("record-all", "Checks and what they found, or only what was changed."),
    ("record-file", "The complete log is a text file with one JSON object on each line."),
    ("run-cve-lite-*", "CVE Lite looks at this project again, for example after a fix. Changes nothing."),
    ("scan", "Looks for new versions and known vulnerabilities in every project. Changes nothing."),
    ("scanning", "A scan is running. You can go on working."),
    ("scan-one", "Looks for new versions and asks every security tool. Takes a few seconds longer than Check security. Changes nothing."),
    ("see-results", "Opens what the check found."),
    ("leave-help", "Back to where you were."),
    ("next-topic", "The next page of the manual."),
    ("safe", "Opens this project's vulnerabilities and overrides."),
    ("see-security", "Opens this project's vulnerabilities, with where each comes in and how to fix it."),
    ("gitleaks", "Whether Gitleaks looks for passwords and keys before every push. Turning it on installs it into UanOps's own folder."),
    ("check-needs", "Looks again for Node.js, Git and the package managers your projects use. It also finds what you installed just now."),
    ("panel What UanOps needs", "Programs that UanOps and your projects use, on each machine that has projects. UanOps does not install them."),
    ("check-plugins", "Asks npm and GitHub whether there are newer versions of the tools UanOps installed. Nothing is installed."),
    ("base-update", "Downloads the newest list of vulnerabilities to every machine with projects. The old one stays until it is complete."),
    ("base-remove", "Deletes the database and frees its space. Grey while scans go by it."),
    ("base-use", "Whether CVE Lite looks in the database here instead of asking osv.dev. Projects are then scanned again."),
    ("paper-*", "Has CVE Lite look at this project, saves the result as a file and opens its folder."),
    ("without-*", "Takes this one out."),
    ("save-osv", "CVE Lite asks this server from now on."),
    ("save-free", "Safe Chain no longer has these packages wait."),
    ("save-ports", "Projects you add from now on get their port from these ranges. The others keep theirs."),
    ("save-registries", "Safe Chain watches downloads from these registries too."),
    ("encoded", "Whether Gitleaks also decodes text to look inside it."),
    ("strict", "Whether Gitleaks also reports lines that someone marked as allowed."),
    ("block", "Whether a finding of Gitleaks always stops a push from UanOps, with no way past it."),
    ("cp-leak-ids", "Copies the ID of each finding, one on a line. In .gitleaksignore they allow exactly these."),
    ("leaks-settings", "Opens Settings, where Never push with a finding is under Gitleaks."),
    ("script-yes-*", "Lets this package run this command when it is installed. If a later version wants to run another command, UanOps asks again."),
    ("script-no-*", "Installs the package without running its command. If a check fails after that, this may be why."),
    ("script-all", "Your answer then holds for every project in UanOps."),
    ("script-forget-*", "Forgets this answer, so that UanOps asks again."),
    ("scripts-go", "Tries again, now with your answers."),
    ("builds-main", "This project does what the main Settings say, also when you change them."),
    ("builds-ask", "Nothing runs before you have seen the command and allowed it."),
    ("builds-manager", "Scripts run as they would if you installed in a terminal. With Safe Chain on, packages are checked first."),
    ("builds-never", "Nothing runs a command when UanOps installs packages. You can run what is missing yourself in a terminal."),
    ("panel Install scripts", "What you allowed or refused packages to run on your computer when they are installed."),
    ("fix-reinstall", "Installs exactly what the lockfile says and runs the checks. The lockfile stays as it is."),
    ("early-*", "Installs this version before it is two days old. Asks once more first. If it does not work, the old one comes back."),
    ("update-*", "Replaces UanOps's own copy of this tool. If the new version does not work, the old one comes back."),
    ("install-*", "Installs this tool into UanOps's own folder. Your projects stay as they are."),
    ("off-*", "This tool is turned off. Turn it on in Settings."),
    ("all-*", "Turns this on for every project, so that UanOps installs nothing without it."),
    ("none-*", "Turns this off for every project. Asks once more first. New projects have a switch of their own."),
    ("read", "Opens the advisory in your browser."),
    ("needed-check", "Leaves out each override on a copy and looks up what would come back. Nothing in the project changes."),
    ("needed-stop", "Stops trying. Nothing was changed."),
    ("needed-remove", "Takes the ticked ones out. UanOps installs, runs your checks and scans again. You can undo it."),
    ("spare-*", "Choose this override to be removed."),
    ("see-needed", "Security can try which overrides still keep a known vulnerability out."),
    ("false-*", "For when this finding is wrong. You can say why, and take it back later."),
    ("real-*", "Takes back that it is a false alarm."),
    ("report-*", "Opens a new issue for the makers of CVE Lite in your browser, filled in. Read it there. Nothing is sent before you submit it."),
    ("cp-alarm-*", "Copies the evidence for the makers of CVE Lite. It does not say which project it is from."),
    ("alarm-cancel", "Leaves the finding as it is."),
    ("alarm-save", "The finding no longer counts in this project. You find it under False alarms and can take it back."),
    ("read-rule", "Opens the explanation of this rule in your browser."),
    ("to-packages", "Opens the Packages tab, where you install the fix."),
    ("sev-*", "Shows only vulnerabilities this serious."),
    // Servers
    ("start", "Runs the project's start command, usually its dev script. Grey while something uses its port."),
    ("stop", "Ends the server and every process it started."),
    ("stop-*", "Ends the server and every process it started."),
    ("restart", "Stops the server and runs it again in the same way."),
    ("production", "Builds the project and runs it as in production. Grey while it runs, or without a build script."),
    ("browse-*", "Opens the running project in your browser."),
    ("refresh", "Looks at ports, Git and projects again now. It also happens by itself."),
    // A project
    ("details", "The project's own page: logs, Git, packages, security and settings."),
    ("go-back", "Back to where you were. Also Alt and the left arrow, or the back button of your mouse."),
    ("go-forward", "Forward again, after going back. Also Alt and the right arrow."),
    ("crumb-*", "Goes up to this."),
    ("cp-path", "Copies the project's folder."),
    ("cp-errors", "Copies every error with its files and lines, the folder and how to check it. Paste it to a coding agent or a colleague."),
    ("cp-all", "The same with warnings and hints."),
    ("cp-rule", "Copies this rule with all its files and lines, the folder and how to check it, for a coding agent or a colleague."),
    ("cp-check-*", "Copies what this check printed, with what was updated, for a coding agent or a colleague."),
    ("cp-finding", "Copies the vulnerability, how it comes in and what fixes it."),
    ("cp-override", "Copies what this rule found: the project, the override as it is now, why, and the fix."),
    ("cp-overrides", "Copies everything found about the overrides, and which are still needed if you had that checked."),
    ("cp-problem", "Copies the vulnerability and which projects have it."),
    ("cp-browser", "Copies every error and warning with the project and its folder, for a coding agent or a colleague."),
    ("cp-browser-*", "Copies this message with the project and its folder, for a coding agent or a colleague."),
    ("cp-log", "Copies the output as it is shown, also what the filter leaves. It may hold secrets that your server prints."),
    ("cp-leaks", "Copies which files, lines and commits it is about, never the secrets, for a coding agent or a colleague."),
    ("cp-notice", "Copies this message."),
    ("cp-incomplete", "Copies this message with the project and its folder, for a coding agent or a colleague."),
    ("cp-commit-*", "Copies the commit's number."),
    ("cp-event", "Copies this entry with its details."),
    ("cp-code-*", "Copies this."),
    ("tab-0", "What needs attention, scripts, recent commits and details."),
    ("tab-1", "What the server prints, what UanOps did with this project, and what the last update printed."),
    ("log-server", "What the project's server prints, and errors from the browser."),
    ("log-changes", "Every update, what it changed, which checks ran, and what was undone or committed."),
    ("log-activity", "What UanOps did with this project: starts, updates, commits, crashes."),
    ("log-update", "What the package manager and the checks printed during the last update."),
    ("tab-2", "Changes, commits, branches and stashes."),
    ("tab-3", "Updates to install, and what was installed before."),
    ("tab-4", "Everything that applies to this project alone."),
    ("tab-5", "Deployments on Vercel."),
    ("tab-7", "Mistakes that Biome finds in the code, and which rules it goes by."),
    ("tab-6", "Vulnerabilities and overrides, and how to fix them."),
    ("in-browser", "Opens the project in your browser. Grey while it does not run."),
    ("in-editor", "Opens the folder in the editor chosen in Settings."),
    ("in-terminal", "Opens a terminal in the project's folder."),
    ("in-files", "Shows the folder in your file manager."),
    ("in-*", "Opens the project in this program."),
    ("clear-cache", "Deletes the Next.js build cache. The next start is slower once."),
    ("dev-lock", "Deletes a lock file that a dev server left behind and that keeps it from starting."),
    ("e-save", "Saves these details. A running server keeps the old ones until its next start."),
    ("remove", "Takes the project off the list. Its folder is not touched. Asks once more."),
    ("add-variable", "Adds this variable for the project's server, from its next start."),
    ("unset-*", "Removes this variable, from the next start."),
    ("save-health", "UanOps asks this address whether the server works."),
    // Adding
    ("add-project", "Adds a project from a folder on this computer or in WSL."),
    ("browse", "Choose the folder."),
    ("usual-*", "Uses this folder."),
    ("find-projects", "Looks through this folder for Node.js projects."),
    ("add-waiting", "Adds the folders you ticked. Their Git settings can then run programs."),
    ("leave-waiting", "Does not add these. You can copy the list again later."),
    ("copy-list", "Copies the projects registered with UanOps inside this distro."),
    ("trust-folder", "Tick this only if you know where the folder came from."),
    ("trust-packages", "Tick this if you ran the install yourself, or know who did."),
    ("save", "Adds the project and scans it. Nothing in its folder changes."),
    ("save-all", "Adds the ticked projects and scans them. Nothing in their folders changes."),
    ("get-*", "Opens the download page in your browser."),
    ("cancel", "Back without adding anything."),
    // Updates
    ("update", "Runs the checks, installs what is ticked, and runs the checks again. You decide afterwards whether to commit."),
    ("comes-along", "Tries the ticked updates on a copy, and shows which other packages would change. Nothing in the project changes."),
    ("along-close", "Takes this list away. Nothing else changes."),
    ("every-update", "Ticks every update that can be installed, or none."),
    ("only-fixes", "Ticks only the security fixes that are not a new major version."),
    ("project-settings", "Opens the project's Settings, where the checks for its installs are turned on and off."),
    ("choose-checks", "Opens the project's Settings, where you choose what is run before and after an update."),
    ("cancel-update", "Stops and puts everything back as it was."),
    ("cancel-all", "Finishes the project being updated and leaves out the rest."),
    ("undo-update", "Puts the versions back that were there before the update."),
    ("dismiss-*", "Takes this message away. Nothing else changes."),
    ("hold-*", "A package on hold is not offered and not updated until you release it."),
    ("commit-push", "Commits only the files this update changed, then pushes. A push can start a deployment."),
    ("commit-only", "Commits only the files this update changed. Nothing is pushed."),
    ("pull-request", "Commits on a new branch and opens a pull request on GitHub."),
    ("edit-message", "Puts the default message in the box, so you can change it."),
    ("default-message", "Goes back to the default message."),
    ("several", "Updates all these projects, each installed and checked by itself. Nothing is committed."),
    ("commit-several", "Lists every finished update, so you can commit them together."),
    ("list-commit", "Commits the update in every ticked project."),
    ("list-push", "Commits and pushes the update in every ticked project. A push can start a deployment."),
    ("list-close", "Closes this list. Nothing is committed."),
    ("tidy-look", "Measures everything again."),
    ("tidy-all-*", "Ticks everything in this list, or clears the ticks. Nothing is removed yet."),
    ("tidy-more-*", "Shows the whole list, or only the largest."),
    ("tidy-go", "Asks once more, then removes what is ticked. Each is checked again first."),
    ("look-*", "Opens this project's Packages tab."),
    ("install-start", "Installs exactly what the lockfile says, runs the checks, then starts it."),
    ("dismiss-crash", "Stops saying that the server ended by itself. Nothing is started."),
    ("reinstall", "Installs exactly what the lockfile says and runs the checks. The lockfile stays as it is."),
    ("reinstall-*", "Installs exactly what the lockfile says and runs the checks. The lockfile stays as it is."),
    // Checks
    ("change-*", "Use another command for this check."),
    ("unown-*", "Goes back to what the project had by itself."),
    ("disallow-*", "Leaves this step out of checks and installs again."),
    ("allow-*", "Lets this step run with checks, installs and prepared updates. Asks once more."),
    ("save-check", "Runs this command before and after every update."),
    // Git
    ("commit", "Commits the files that are ticked, with this message."),
    ("every-file", "Ticks all of your own files, or clears the ticks."),
    ("file-tick-*", "Whether this file goes into the commit."),
    ("apart-show", "Opens the update, with what it changed and how its checks went."),
    ("apart-commit", "Commits only what the update changed. Your own changes stay for the next commit."),
    ("check-leaks", "Has Gitleaks look for passwords and keys in the commits that are not pushed yet. Pushes nothing."),
    ("leaks-again", "Has Gitleaks look at the commits once more. Pushes nothing."),
    ("leaks-push", "Pushes although Gitleaks found something, for a false alarm. Only what is listed here is let through. Asks once more."),
    ("push", "Sends your commits to the remote. This can start a deployment."),
    ("pull", "Gets the commits of others."),
    ("fetch", "Asks the remote whether there is something new. Changes no files."),
    ("create-branch", "Makes a branch from here and switches to it."),
    ("branch-*", "Switches the project's folder to this branch."),
    ("pop-*", "Puts these changes back in the folder."),
    ("stash", "Puts all changes aside, so the folder is as the last commit left it."),
    ("drop-*", "Deletes these stashed changes for good. Asks once more."),
    // Deploying
    ("deploy-preview", "Sends the folder as it is, uncommitted changes too, and gives you an address to try."),
    ("deploy-production", "Sends the folder as it is, uncommitted changes too, and replaces the live site. Asks once more."),
    ("deployment-*", "Opens this deployment in your browser."),
    ("deployments-again", "Asks Vercel for the latest deployments."),
    ("back-up", "Shows what a backup would hold and what is only on this computer. Nothing is saved yet."),
    ("archive", "For a finished project: one checked file is left, and the folder goes. Shows first what that means. Nothing is deleted yet."),
    ("archive-links", "The links are saved, but not the files they lead to. Those stay where they are."),
    ("archive-go", "Saves the archive, compares every file with it, and only then deletes the folder. Asks once more."),
    ("archive-look", "Looks again at the project and whether its site is online."),
    ("archive-site", "Opens the project on Vercel, where you can take it down."),
    ("archive-keep", "Archives it although its site stays online. UanOps goes on looking its packages up."),
    ("archive-offline", "You are sure that no site of it is online. UanOps remembers that you said so."),
    ("archive-online", "It is online somewhere. UanOps goes on looking its packages up."),
    ("archive-address", "Only to open it from the list later. It can stay empty."),
    ("archived-offline-*", "UanOps remembers that you said so, and does not watch it."),
    ("archived-online-*", "Reads the packages from the archive, and looks them up from now on."),
    ("archived-check-*", "Looks its packages up now. Sends their names and versions to npm's registry."),
    ("archived-open-*", "Opens its address in your browser."),
    ("archived-down-*", "Stops watching it, once you have taken it down. Asks once more."),
    ("archive-restore-*", "Brings the project back into its old folder, or another one. The archive stays."),
    ("archive-back-*", "Gives the folder its name back. The project stays in the list."),
    ("archive-finish-*", "Reads the archive again, then deletes what is left of the folder. Asks once more."),
    ("archives-again", "Reads the list once more."),
    ("filter-archived", "Projects that were put away, and where their files are."),
    ("show-archived", "Projects that were put away, and where their files are."),
    ("backup-push", "Opens the Git tab, where you push. The backup waits on the Overview."),
    ("backup-to", "Where the backup goes. Best on a disk other than the one with your projects."),
    ("backup-browse", "Opens a window to choose the folder."),
    ("backup-tar", "The usual kind on Linux and Mac."),
    ("backup-zip", "Every system opens it by itself."),
    ("backup-env", "Files such as .env, and variables set in UanOps, are often passwords. Without them you type them again after restoring."),
    ("backup-free", "Deletes installed packages and build output once the backup is checked. The project stays, and an install brings them back."),
    ("backup-whole", "Looks at the whole repository, with every project in it."),
    ("backup-go", "Saves one file in that folder, then reads it back and compares every file."),
    ("backup-stop", "Stops, and leaves no half file."),
    ("backup-again", "Looks at the project once more."),
    ("backup-cancel", "Closes this. Nothing is saved."),
    ("backup-done", "Closes this. The backup stays."),
    ("copy-backup", "Copies the path of the backup."),
    ("back-install", "Installs what the lockfile names and runs the project's checks."),
    ("back-done", "Closes this."),
    ("restore", "Brings a project back from a file that UanOps made, into a new folder."),
    ("backup-file", "The .tar.gz or .zip that UanOps made."),
    ("backup-file-browse", "Opens a window to choose the backup."),
    ("restore-read", "Says what is in it. Nothing is unpacked yet."),
    ("restore-to", "The project's files go here. It has to be new or empty."),
    ("restore-browse", "Opens a window to choose the folder."),
    ("restore-go", "Unpacks it there, compares every file, and adds the project to the list."),
    ("restore-cancel", "Stops restoring, or goes back."),
    ("trust-backup", "Only tick this if you know these programs."),
    ("restore-keep", "Adds the restored project to the list."),
    ("restore-discard", "Deletes the folder that was just restored. The backup stays."),
    ("copy-now", "Makes a copy of your list and settings now. Nothing happens when the last one is the same."),
    ("copy-folder", "Opens the folder with the copies."),
    ("copy-restore", "Takes this copy back. What is there now is kept as a copy first."),
    ("copy-back", "Puts the projects back into the list, and your settings as they were."),
    ("kept-*", "Shows what restoring this copy would change. Nothing changes yet."),
    ("backups", "The folder that is offered for every backup."),
    ("save-backups", "Saves this folder for the next backups."),
    ("browse-backups", "Opens a window to choose the folder."),
    ("backup-format-*", "The kind of file a backup is, unless you choose the other one for it."),
    ("link-vercel", "Lists your projects on Vercel, to choose the one this folder belongs to."),
    ("not-on-vercel", "Stops saying this. You can turn it on again in the project's Settings."),
    ("on-vercel", "Whether UanOps says that the folder is not linked to Vercel."),
    ("team-*", "Shows the projects of this team."),
    ("site-*", "Links the folder to this project. Nothing is deployed, and nothing changes on Vercel."),
    ("link-cancel", "Leaves the folder as it is."),
    // Lists
    ("all-jobs", "Shows everything that needs attention, or only the first few."),
    ("open-project", "Opens the page of the project whose output this is."),
    ("in-everything", "Looks for this name in all packages, not only in those of the filter."),
    ("choose-*", "Updates this project too when you press the button below."),
    ("find-package", "A name, name@version, or the CVE or GHSA number of a vulnerability."),
    ("on-advisory", "Opens its description in your browser."),
    ("see-updates", "Opens this package on Patches."),
    ("on-npm", "Opens the package's page on npmjs.com."),
    ("read-all", "Marks every notification as read. They stay on the list."),
    ("clear-all", "Takes every notification off the list. Logs keeps them."),
    ("notice", "Takes this message away."),
    ("sort-projects-4", "Vulnerable packages. Press to sort by it."),
    ("sort-projects-6", "Files not committed, and commits to push or pull. Press to sort by it."),
    ("sort-*", "Press to sort by this column, again for the other way, and once more for the usual order."),
    // Terminal
    ("new-terminal", "Opens another shell. The ones you have stay open."),
    ("term-end", "Scrolls down to where the shell is now."),
    ("term-again", "Starts a new shell in the same place."),
    ("term-back", "Back to the shell you had open."),
    // Settings
    ("background", "Adds or removes a task in your system that starts UanOps for a moment every hour."),
    ("prepare-all", "Every project gets its security fixes installed and checked once a day. You try and commit them."),
    ("prepare-none", "No project is updated by itself any more."),
    ("connect", "Copies the command that connects Claude Code to UanOps."),
    ("connect-wsl", "Copies the command for a Claude Code that runs inside WSL."),
    ("save-webhook", "Saves the address. It is never shown in full again."),
    ("test-webhook", "Sends one message now, to see whether it arrives."),
    ("remove-webhook", "Forgets the address. No more alerts are sent."),
    // Panels, by their title
    ("panel Needs attention", "What to do, the most urgent first. Each line leads to where you can do it."),
    ("panel In the browser", "Errors and warnings from the pages you opened since the server started. For Next.js 16, in development."),
    ("panel Overrides", "Versions this project forces for packages that others bring in, and what CVE Lite says about them."),
    ("panel Overrides and upkeep", "Versions this project forces for packages that others bring in, what is wrong with them, and packages that are given up."),
    ("panel What looked at it", "Which tools checked this project, when, and what they found."),
    ("panel What was checked", "How many projects each tool looked at. What could not be checked is named."),
    ("panel Vulnerabilities", "Known problems in the versions this project uses. Press one to see how to fix it."),
    ("panel Updates by size", "Patch and minor versions should not break anything. A major one may need changes in your code."),
    ("panel Under way and to finish", "Updates that are running, or installed and waiting for you to try and commit."),
    ("panel Installed, not committed", "This update is in the project's folder. Try the project, then commit or undo it."),
    ("panel Installs", "What checks packages for malware when UanOps installs them."),
    ("panel Checks", "What is run before and after an update, to see whether it broke something."),
    ("panel Prepared updates", "Updates UanOps installs and checks by itself. They wait for you and are never committed."),
    ("panel Health check", "Notices a server that runs but does not answer."),
    ("panel Upkeep", "Files that Next.js leaves behind."),
    ("panel Stash", "Changes put aside without a commit."),
    ("panel This machine", "How busy the machine is that most of your projects are on."),
];

/// What is said about a control.
pub fn of(key: &str) -> Option<&'static str> {
    if MAC.get() && let Some((_, text)) = MAC_TIPS.iter().find(|(k, _)| *k == key) {
        return Some(text);
    }
    let find = |k: &str| TIPS.iter().find(|(x, _)| *x == k).map(|(_, text)| *text);
    let mut start = key;
    find(key).or_else(|| loop {
        start = &start[..start.rfind('-')?];
        if let Some(text) = find(&format!("{start}-*")) {
            return Some(text);
        }
    })
}

/// Gives a control its tooltip, if there is one for its key.
pub(super) fn tip(e: El, key: &str) -> El {
    let Some(text) = of(key) else { return e };
    let (on, light) = SHOWN.get();
    let e = e.help(text);
    // Only what is pointed at is marked, in grey: a mark on everything says nothing.
    if on { e.hover(if light { c(0x16191e) } else { paper() }.alpha(0.12)) } else { e }
}
/// For what is at the left edge of the window.
pub(super) fn beside(e: El, key: &str) -> El {
    let e = tip(e, key).help_side(Side::Right);
    // The sidebar is dark in both themes.
    if SHOWN.get().0 { e.hover(paper().alpha(0.12)) } else { e }
}

/// Above the page while tooltips are on.
pub(super) fn banner(s: &State, p: &Pal) -> Option<El> {
    s.explain.then(|| row().h(38.0).px(20.0).gap(18.0).items_center().fill(p.surface).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(t("Tooltips are on.", STRONG, p.text)).child(body("Point at something to see what it does. Buttons work as usual.", p.text).grow(1.0).shrink().truncate())
        .child(link("tips-manual".into(), "Open the manual", p).on_press(help::show)).child(link("tips-off".into(), "Turn off", p).on_press(|s: &mut State| s.explain = false)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tooltip_is_short_and_there_once() {
        for (n, (key, text)) in TIPS.iter().enumerate() {
            assert!(text.len() < 150 && text.ends_with('.'), "{key}: {text}");
            assert!(TIPS[..n].iter().all(|(k, _)| k != key), "{key} twice");
        }
        assert_eq!(of("hold-@types/react-dom"), of("hold-zod"));
        assert_ne!(of("run-cve-lite"), of("run-cve-lite-3"));
        assert!(of("nothing-3").is_none() && of("nothing").is_none());
    }

    #[test]
    fn what_names_a_key_names_that_of_a_mac_too() {
        let pc = |t: &str| t.contains("Ctrl") || t.contains("Alt ");
        let named: Vec<_> = TIPS.iter().filter(|(_, t)| pc(t)).map(|(k, _)| *k).collect();
        assert_eq!(named, MAC_TIPS.iter().map(|(k, _)| *k).collect::<Vec<_>>());
        assert!(MAC_TIPS.iter().all(|(_, t)| !pc(t) && t.len() < 150 && t.ends_with('.')));
        MAC.set(true);
        assert_eq!((of("go-back"), keys("Ctrl K", "⌘K")), (Some(MAC_TIPS[0].1), "⌘K"));
        MAC.set(false);
        assert!(of("go-back").is_some_and(pc) && keys("Ctrl K", "⌘K") == "Ctrl K");
    }

    /// A path of Windows has no place to break at, other than one of Linux.
    #[test]
    fn a_long_path_stays_beside_the_list() {
        for path in [r"C:\Users\somebody\AppData\Local\Temporary\projects\tidepool", "/home/somebody/projects/with/a/long/way/to/it/tidepool"] {
            let app = App { id: "a".into(), name: "a".into(), problem: Some(format!("{path} is not there")), ..App::default() };
            let mut rt = rune::Runtime::new(State { source: Source::Live, apps: vec![app], cats: vec!["Projects".into()], page: 1, ..State::default() }, view, (1200.0, 680.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(path))), "it is shown");
            let past: Vec<String> = rt.overflow_warnings().into_iter().map(|w| w.message).collect();
            assert!(past.is_empty(), "{past:?}");
        }
    }

    /// The buttons of the real screens, as they are written in the source.
    #[test]
    fn what_can_be_pressed_shows_it() {
        // The hand, and not on what lies behind a list.
        let app = App { id: "a".into(), name: "a".into(), ..App::default() };
        let at = |s: State, x: f32, y: f32| {
            let mut rt = rune::Runtime::new(s, view, (1200.0, 680.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            rt.pointer_move(x, y);
            rt.frame(0.1);
            rt.cursor()
        };
        let live = || State { source: Source::Live, apps: vec![app.clone()], ..State::default() };
        assert_eq!(at(live(), 60.0, if cfg!(target_os = "macos") { 152.0 } else { 128.0 }), Cursor::Pointer, "the sidebar");
        assert_ne!(at(live(), 60.0, 445.0), Cursor::Pointer, "nothing there");
        // And it changes under the pointer.
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let (mut seen, mut without) = (0, Vec::new());
        for file in std::fs::read_dir(ui).unwrap().map(|f| f.unwrap().path()).filter(|f| !f.ends_with("detail.rs")) {
            let source = std::fs::read_to_string(&file).unwrap();
            let source = source.split("#[cfg(test)]").next().unwrap();
            for role in ["button", "link", "tab", "radio", "checkbox", "option"] {
                for (i, _) in source.match_indices(&format!(".role(\"{role}\")")) {
                    let start = [";\n", "{\n", "}\n"].iter().filter_map(|x| source[..i].rfind(x)).max().unwrap_or(0);
                    let end = source[i..].find(';').map_or(source.len(), |n| i + n);
                    seen += 1;
                    if !["hover", "lively("].iter().any(|h| source[start..end].contains(h)) {
                        without.push(format!("{} line {}", file.file_name().unwrap().to_string_lossy(), source[..i].lines().count()));
                    }
                }
            }
        }
        assert!(seen > 30, "found only {seen}");
        assert!(without.is_empty(), "these do not change under the pointer, see `lively`: {without:#?}");
    }

    #[test]
    fn no_button_goes_without_one() {
        // Only on the sample screens, or they say all there is to say.
        const PLAIN: [&str; 14] = ["add", "open", "logs", "apply", "att-x", "pin-x", "byproject", "history", "rescan", "run-open-x", "run-stop-x", "tips-manual", "tips-off", "go"];
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let (mut seen, mut without) = (0, Vec::new());
        for file in std::fs::read_dir(ui).unwrap().map(|f| f.unwrap().path()).filter(|f| !f.ends_with("detail.rs")) {
            let source = std::fs::read_to_string(&file).unwrap();
            for start in ["steady(\"", "primary(\"", "secondary(\"", "link(\"", "link(format!(\"", "sure(s, \"", "sure(s, format!(\"", "copy(\"", "copy(&format!(\""] {
                for rest in source.split(start).skip(1) {
                    let raw = rest.split('"').next().unwrap();
                    let key = raw.split('{').enumerate().map(|(n, part)| if n == 0 { part.to_string() } else { format!("x{}", part.split_once('}').map_or("", |x| x.1)) }).collect::<String>();
                    seen += 1;
                    // The scanners, each by its id.
                    let key = key.replace("run-x-x", "run-cve-lite-x");
                    if of(&key).is_none() && !PLAIN.contains(&key.as_str()) && !key.starts_with("s-") {
                        without.push(format!("{key} in {}", file.file_name().unwrap().to_string_lossy()));
                    }
                }
            }
        }
        assert!(seen > 60, "found only {seen} buttons");
        assert!(without.is_empty(), "give these a line in TIPS: {without:#?}");
    }
}
