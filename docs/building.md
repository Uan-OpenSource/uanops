# Building UanOps

UanOps is written in Rust on [Rune](https://github.com/anomalyco/rune), a UI framework that is not released yet. Rune is pinned by commit in `Cargo.toml`. `rust-toolchain.toml` names the Rust version, and `rustup` fetches it.

```bash
cargo run                                              # the window, with your own projects and data
cargo run -- gui --sample                              # the design, with invented projects
cargo run -- --scene patches --snap out/patches.png    # a picture without a window; scenes are in crates/uanops-app/src/gui.rs
cargo build -p uanops-app --no-default-features        # quick build without a window: commands, helper, MCP
cargo build --locked --release -p uanops-app           # the program for Linux, in target/release/uanops
```

The first build takes a few minutes, because it includes all of Rune.

`cargo run` uses your real project list and settings. Set `UANOPS_DATA_DIR` to an empty folder to try something without touching them.

## On a Mac

There is no Mac download yet, but UanOps can be built on a Mac and used there. It is new and has had little testing, which it also says itself. It was tried on macOS 15 on an Intel processor. For Apple silicon the core is only known to compile.

Install Apple's command line tools with `xcode-select --install` and Rust from rustup.rs, then:

```
cargo build --release -p uanops-app
```

The program is `target/release/uanops`. It keeps its data in `~/Library/Application Support/UanOps`, and scheduled scans use launchd. Without a graphics card that supports Metal, as in most virtual machines, it draws with the processor.

To make an app for the Applications folder, in a `.dmg`, for Intel and Apple silicon at once:

```
tools/build-mac.sh <THIRD-PARTY-NOTICES.txt> [folder]
```

It needs only Apple's command line tools and Rust, and runs only on a Mac. `tools/package.sh` does not make it. The notices come from `python3 tools/notices.py <file>`, which also runs elsewhere. Without `UANOPS_SIGN_AS`, the name of a certificate from Apple, the app is not signed by anyone, and macOS asks before it opens a downloaded one.

What is missing is signing, and the click-through tests on a Mac.

## The Windows program

It is built on Linux or in WSL, with the Linux helper inside:

```bash
tools/build-windows.sh [folder to copy it to]
```

This needs `cargo-xwin`, `llvm`, and the targets `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-musl`. Linker warnings about PDB files mean nothing. Do not set `RUSTFLAGS`: it would replace the flags in `.cargo/config.toml`.

The installer for Windows is made with [NSIS](https://nsis.sourceforge.io) 3, on Linux too:

```bash
tools/build-installer.sh <version> <folder with uanops.exe and the texts> <installer.exe>
```

The packages for Linux need `dpkg-deb` and `rpmbuild`:

```bash
tools/build-linux-packages.sh <version> <folder with uanops and the texts> <folder for the packages>
```

`tools/try-linux-packages.sh` tries them on a clean Debian and Fedora, with Docker.

## Where things are

```
crates/uanops-core   everything without a window: machines, projects, scans, updates, Git
crates/uanops-app    the program `uanops`: window, commands, helper, MCP server
docs/manual/         the manual, which is also inside the app
tests/e2e/           scripts that click through the real window
tests/projects/      invented projects to try UanOps on by hand; tools/test-projects.sh packs them
tools/               the Windows build, the installer and the packages
```

## The packages

Every build that someone gets has its own number: 0.1.17, 0.1.18 and so on. Write what changed under `## Next` in `CHANGELOG.md`, then:

```bash
tools/next-version.sh           # counts on; commit what it changes
tools/package.sh [folder]       # builds that commit and tags it, such as v0.1.18
```

The second one makes the installer and the zip for Windows, the `.deb`, the `.rpm` and the archive for Linux, the source and `SHA256SUMS` from the last commit, by default in `out/packages`. It publishes nothing, and refuses a number that an earlier build has. Both programs are built from the source archive, which leaves out the working notes named in `.gitattributes`. The script needs a Git repository, so it does not run from that archive; the commands above do. The licences of everything inside are collected by `tools/notices.py`, which stops when one is missing.

How it is tested is in [testing.md](testing.md), and how a version is released in [releasing.md](releasing.md).
