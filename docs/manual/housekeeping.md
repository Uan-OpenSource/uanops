# Housekeeping

Projects leave a lot behind on your disk: old builds, installed packages, downloads. **Housekeeping** in the sidebar measures it and lets you remove what can be made again.

Nothing is removed until you tick it, press **Remove** and say yes. Your code, settings and `.env` files are never in these lists.

## What you can remove

- **Build output**: folders such as `.next`. The next start or build makes them again, and is slower that one time.
- **Installed packages**: `node_modules`. Good for projects you have not touched in a while. Before you start such a project again, reinstall its packages: open its **Packages** tab and press **Reinstall**.
- **Package caches**: what npm and pnpm keep of everything they downloaded. For pnpm, only what no project uses any more is removed, so it frees less than the size shown. A store that an older pnpm left behind, such as `pnpm v3`, goes completely. It is listed only if no project in UanOps uses it. Other projects keep working: pnpm downloads what they need again.
- **Merged branches**: local branches whose commits are all in the main branch. The copy on GitHub stays. Git refuses if a commit would be lost.

The time in each line is that of the project's last commit.

## What cannot be ticked

- A project that runs: stop it first.
- A project with an update that waits to be committed or undone.
- A project that shares its folder with one of those, such as a site inside a larger project.
- `node_modules` without a lockfile, because a new install could give you other versions.

`dist`, `build` and `out` are left alone, because people keep their own files in folders with these names. Folders that are partly committed to Git are left alone too. So is anything that is reached through a link to another folder.

## Only you can tell

Stashes, files that are not committed and commits that are not pushed. UanOps only shows where they are. Press a name to go there.

## From the command line

```
uanops tidy
uanops tidy build:my-project cache:npm --yes
```
