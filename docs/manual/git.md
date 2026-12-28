# Git

The **Git** tab of a project shows its changes, commits, branches and stashes.

## Commit

Tick the files that belong together, then press **Commit**. Files without a tick stay as they are. The default message names the files, or the folders they are in. Type your own to replace it.

Without a branch, for instance after checking out an old commit or during a rebase, UanOps does not commit, because the commit would be lost at the next switch. Switch to a branch or make a new one first.

## Push and pull

**Push** sends your commits to the remote. If a service such as Vercel or GitHub Actions is linked to that branch, a push may start a deployment. **Pull** gets the commits of others.

## Look for secrets before a push

With Gitleaks turned on in [Settings](settings.md), UanOps looks for passwords and keys in your commits before it pushes them. This also covers **Commit and push** and pull requests on the **Packages** tab. If Gitleaks finds something, nothing is pushed. The **Git** tab then lists the files, lines and commits, never the secret itself. **Look now** checks without pushing.

If a find is real, take it out of the commit itself. Deleting it in a new commit is not enough, because the old commit still holds it. For the last commit, remove it from the file and run `git commit --amend` in the terminal. If anyone else may have seen the secret, replace it too.

If it is a false alarm, press **Push anyway**. That lets through only what is listed. To keep it from coming back, put the comment `gitleaks:allow` on that line, or describe it in a `.gitleaks.toml` file in your project.

To have no way past a finding, turn on **Never push with a finding** in Settings, under **Tool options**. It is there once Gitleaks is on. **Push anyway** is then gone, for every push from UanOps. To allow a false alarm, press **Copy IDs**, put them in a file named `.gitleaksignore` in the top folder of the repository, and press **Check again**. The comment `gitleaks:allow` helps only if it is in the same commit as the line.

If Gitleaks is on but not installed, or cannot read the commits, UanOps does not push either and says why.

Gitleaks finds what looks like a known kind of key, so it can miss some. It does not see what only a merge commit adds, and it does not look when you push from a terminal or another program.

## Branches and stashes

Switch branches or make a new one here. A stash puts your changes aside without committing them. Deleting a stash cannot be undone, so UanOps asks twice.

## Updates have their own commit

**Commit** on the **Packages** tab commits only the files that the update changed. Your own work in the same project stays uncommitted. See [Updates](updates.md).

While an update or a Biome setup waits, its files are on the **Git** tab too, but without a tick. Press **Commit it first**, then commit your own work. You can still tick them, for one commit with everything.

Pull requests are opened with GitHub's `gh` command, which has to be installed and signed in where the project lives.
