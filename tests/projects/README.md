# Test projects

Nine small, invented Node.js projects to try UanOps on by hand: every package manager it knows, vulnerable packages, a failing test, a crash, a browser error and a key in a commit. The table in `windows/README.md` says what each is for.

**Their packages are old and vulnerable on purpose.** Do not update them here, and do not put them online. A scanner that looks at this folder will complain.

Each project has to be a Git repository of its own, with a remote to push to, and a repository cannot hold others. So only their files are here. This makes the rest:

```
tools/test-projects.sh
```

It writes `test-projects-windows.zip`, `test-projects-linux.tar.gz` and their checksums into `out/test-projects`. Both hold the same projects. What differs is the README and the script that installs the packages and puts the projects back: `windows/setup.cmd` and `linux/reset.sh`.

The key in `smuggler-npm` is not here either. The script makes up a new one each time, which opens nothing.

The click-through tests in `tests/e2e` do not use these. They make their own.
