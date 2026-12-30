# Releasing UanOps CE

A release is a version that anyone can download. Builds for a few testers follow the same steps up to **Publish**.

Stop at the first step that fails. Nothing here happens by itself: a person decides to publish.

## 1. Make the version

1. Write what changed under `## Next` in `CHANGELOG.md`, for the people who use UanOps.
2. Run `tools/next-version.sh` and commit. A number is never used twice, also not for a build that went wrong.

## 2. Test it

Three times in a row, without a failure in between, on Linux and on Windows with WSL:

```bash
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
python3 tests/e2e/run.py --times 3
python3 tests/e2e/run.py --windows --times 3
```

A test that fails once and passes the next time has failed. Find out why. See [Testing](testing.md).

Also run the tests that use the real tools and the internet:

```bash
cargo test --locked -p uanops-core -- --ignored
```

## 3. Make the packages

```bash
tools/package.sh
```

It works from the last commit, tags it on this computer, and writes six packages to `out/packages`: the installer and the zip for Windows, the `.deb`, the `.rpm` and the archive for Linux, and the source code. `SHA256SUMS` holds the checksum of each. It stops when a licence is missing or when a file names a folder of this computer.

The app for the Mac is made on a Mac, from the source archive of this same version and with the notices that are in the other packages:

```bash
tools/build-mac.sh THIRD-PARTY-NOTICES.txt <folder>
```

Run `cargo test --locked --workspace` there too. Some of the tests start the real Node.js, so they fail on a Mac without it.

Copy the `.dmg` to `out/packages` and write the checksums again:

```bash
tools/checksums.sh
```

Look for secrets in what is about to be public, and read every find. The tests of `copy.rs` and `veil.rs` hold made-up keys.

```bash
gitleaks git .
```

## 4. Try the packages

For Linux, start with `tools/try-linux-packages.sh`. For Windows, start with `python3 tests/installer.py <the uanops.exe from the zip>`, inside WSL: it installs and uninstalls under another name, so it does not touch a UanOps that is there. Then try them by hand: not the build in `target/`, but the files that people get, each on a computer or account that never had UanOps:

1. Follow [Install](manual/install.md) word by word, with the checksum.
2. Write down what Windows says when it opens a program it does not know.
3. Add a project, start it, stop it, scan it, install an update and undo it.
4. Put it in place of the version before. Projects and settings have to stay.
5. Remove it as the manual says. Do it once with the installer, the zip, the `.deb`, the `.rpm` and the `.dmg`.

`uanops version` has to say the new number.

## 5. Publish

This needs the owner's approval, which names the version, the commit and the repository.

1. Push the commit and its tag.
2. Make a release on GitHub from that tag, as a draft. Add all eight files: seven packages and `SHA256SUMS`. GitHub shows the checksum of each file beside it. Put the checksums in the text too, and what the changelog says.
3. Say at the top that it is a beta, that Windows and macOS warn about it because it is not signed, and which systems it was tested on.
4. Leave **Set as a pre-release** off. UanOps does not tell people about pre-releases.
5. Publish it.

UanOps finds releases by the number GitHub gave the public repository, in `crates/uanops-core/src/release.rs`. It stays the same when that repository is renamed or moves to another organisation. A new repository has another one, which has to be in there before the packages are made:

```bash
gh api repos/<owner>/<name> --jq .id
```

## 6. Look at it from outside

Without being signed in to GitHub:

- Download every file and compare the checksums.
- Open the version before and press **Check for a new version**. It has to name this one.
- Open the links in the README, `SECURITY.md` and `CONTRIBUTING.md`.
- See that a security problem can be reported privately.

## When something is wrong

- **It loses work or leaks something:** take the files off the release at once, and say at the top of it why. Publish a fixed version with a new number.
- **A secret was published:** revoke it first. Removing it from Git does not make it unknown again.
- **Anything else:** say so in the release, and fix it in the next version.

Never replace the files of a version that is out. People compare them with the checksums they saw.
