# Backups and archives

A backup is one file with a whole project. It is for what Git does not have: commits you have not pushed, stashes, files that are not committed, and `.env` files. If all of that is pushed, your code is safe already. Files that Git ignores, such as a local database or uploads, are only in a backup.

## Back up

Open a project and press **Back up** on its Overview. UanOps first shows what is only on this computer, what the backup would hold and what it leaves out. Nothing is saved yet.

If there are commits you have not pushed, it suggests pushing them first. **Go to Git** opens the tab for it, and the Overview looks again when you are done. You can also back up without pushing.

- **Folder**: a disk other than the one with your projects is best. UanOps remembers the first one, and you can change it in **Settings**. For a project in WSL it can also be a folder of Windows, such as `D:\Backups`.
- **Format**: `.tar.gz` or `.zip`. Both hold the same. Every system opens a `.zip` by itself.
- **With variables**: `.env` files and variables you set in UanOps. They are often passwords, and the backup is not encrypted. Keep it where only you can read it, or untick this.
- **Free up space too**: once the backup is checked, this deletes what it left out, such as `node_modules` and build output. The project stays, and you install its packages again before you start it.

Then press **Back up**. UanOps reads the finished file back and compares every file before it says that it is saved. Do not change the project's files meanwhile, or it stops and says which one changed.

Some things cannot be in a backup, and UanOps names them before it saves: databases in Docker, what a link leads to outside the project, and other working folders made with `git worktree`. A project that is a folder in a larger repository can only be backed up with all of that repository, and UanOps asks first. While an update waits to be committed or undone, there is no backup.

## Restore

Press **Add project** on Projects, then **Restore a backup**, and choose the file. UanOps says which project it is and when it was saved.

Choose a new or empty folder and press **Restore**. Nothing outside that folder is changed. The project comes back with its files, all of Git, its commands, variables, held packages and update history, and with its old port if that is free. How updates are checked, and which packages may run install scripts, you choose again.

- If the backup decides which programs are started, UanOps lists all of it and asks before it goes on: Git settings and hooks, also in repositories further down, commands other than those of `package.json`, variables such as `NODE_OPTIONS`, and installed packages. Only agree if you know them.
- Links that lead out of the project are left out, and named.
- Press **Install its packages** afterwards. They are not in the backup.
- Starting by itself and preparing updates are off until you turn them on again.

## Archive a finished project

**Archive** on a project's Overview does what **Back up** does, and then deletes the project's folder and takes it off the list. One file is left, from which you can restore the project whenever you want.

It first shows what goes into the archive and which folder is deleted. `.env` files and variables always go in, because the originals are deleted. Keys in them keep working until you revoke them where you got them.

The archive can go into any folder outside the project. It is often the only copy left, so UanOps warns about places where it is easily lost:

- **The same disk as the project**: if that disk fails, the archive is gone too.
- **Inside WSL**: removing the distro deletes the archive with it.
- **A folder that syncs**, such as OneDrive: a file deleted on one computer is gone on all, and your passwords go to that service.

An external drive is best, or a second copy somewhere else.

Press **Archive**, then **Really remove the folder?**. UanOps makes the archive and reads it back, sets the folder aside under another name, and compares every file in it with the archive. Only when all are the same does it take the project off the list and delete the folder. If a file changed meanwhile, the folder gets its name back and nothing is deleted.

UanOps does not archive a project that runs, waits for an update to be finished, shares its folder with another project in the list, or is a part of a larger repository. It also refuses when other working folders made with `git worktree` depend on it, when something in it cannot be saved, or when a folder in it is mounted from somewhere else. If links lead out of the project, you have to say that you go on without what they lead to.

## If its site is online

A site stays online when its project is archived, and then nobody would hear of a new vulnerability in it. So UanOps asks before it goes on:

- **On Vercel**: if the folder is linked and Vercel is turned on in [Settings](settings.md), UanOps looks for itself. If the site is online, take it down first with **Open it on Vercel**, then press **Look again**. Or tick **Keep it online, and watched**.
- **Otherwise** it asks **Is it online anywhere?** and waits for your answer. The address is optional.

UanOps looks again right before the folder goes. It never takes a site down itself, and does not touch GitHub.

For a site that stays online, UanOps keeps its address and the names and versions of the packages in its lockfile, nothing else. It looks these up in npm's list of known vulnerabilities as often as **Scan every** says, or once a day if that is **Never**. This happens while UanOps is open, or every hour if it may work while it is closed. A new vulnerability is a notification and stands under **Needs attention**.

- What is online can differ from the folder you archived, if that had changes you never deployed.
- Packages that your `.npmrc` gets from another registry are not looked up. UanOps names them.
- CVE Lite cannot look at it, because it needs the folder.
- UanOps does not check whether the site works.

## Archived projects

**Archived**, beside the categories on Projects, lists them with where each file is, and says when a file is gone or has another size. **Restore** fills in the form below with the old folder. The archive stays after that, until you delete it yourself.

Below each stands whether its site is online, when its packages were last looked up, and what was found. If there was no answer, it says since when. **Check now** looks again. After you have taken the site down, press **It is offline now**, and UanOps stops watching it. To fix a vulnerability, restore the project. A project you archived with 0.1.37 or 0.1.38 shows **Is its site online?**, because these versions did not ask.

For a project in WSL, Windows does not see the space that is free now until the disk of WSL is compacted.

If UanOps or the computer stops in the middle, the next start says so, and **Archived** shows how to go on. **Put the folder back** undoes it when nothing was deleted yet. **Finish deleting** compares what is left with the archive once more and deletes it. If somebody changed or added files there since, it names them and deletes nothing. UanOps does neither by itself.

## Without UanOps

Any program that opens a `.tar.gz` or `.zip` can open a backup. The files are in the folder `project`, and `README.txt` says what was left out.

The same works as commands. See [Command line](commands.md).
