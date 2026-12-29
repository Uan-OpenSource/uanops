# Contributing

Reports and ideas help the most now. **We cannot take code yet**, not even small fixes.

UanOps is developed in a private repository, and each release is published here as one commit. Issues and ideas are read here.

## Why no code yet

UanOps is free under the AGPL, version 3, and a commercial edition is planned as well. For that, whoever sends code has to agree that it can be used in both. The terms for this are not written yet. Until they are, please do not open pull requests: we would have to close them, however good they are.

You are free to change your own copy and to share it under the terms of the [licence](LICENSE).

## Report a problem

First look whether there is an issue about it already. If so, add what is different for you.

Otherwise open a new one and choose **Something does not work**. What helps most:

- the version: `uanops version`, or **Settings**
- where UanOps runs, and where the project is: a Windows folder, WSL, Linux or a Mac
- the package manager and its version
- the exact message, and the steps that lead to it
- what the **Logs** screen says around that time

Remove passwords, tokens, webhook addresses and names you do not want to be public, also from screenshots.

**A security problem does not belong in an issue.** See [SECURITY.md](SECURITY.md).

## Suggest something

Open an issue and choose **An idea or a missing feature**. Say what you want to get done and how you do it now. That is more useful than the design of a button.

Rust and Python projects are planned already. The Mac version is experimental, so reports from Macs help a lot, above all from those with Apple silicon.

You can describe a solution in words. Please do not paste code for us to take over, for the reason above. A few lines that show a problem are fine.

## Look around in the code

- [Building UanOps](docs/building.md): how to build it, and where things are
- [How UanOps is tested](docs/testing.md)

Set `UANOPS_DATA_DIR` to an empty folder when you try your own build, so it does not use your real projects and settings.
