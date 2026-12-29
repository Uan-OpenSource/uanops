# Backing up and restoring

A backup is one file with a whole project. It is for what Git does not have: commits you have not pushed, stashes, files that are not committed, and `.env` files. If all of that is pushed, your code is safe already. Files that Git ignores, such as a local database or uploads, are only in a backup.

## Back up

Open a project and press **Back up** on its Overview. UanOps first shows what is only on this computer, what the backup would hold and what it leaves out. Nothing is saved yet.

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

## Without UanOps

Any program that opens a `.tar.gz` or `.zip` can open a backup. The files are in the folder `project`, and `README.txt` says what was left out.

The same works as commands. See [Command line](commands.md).
