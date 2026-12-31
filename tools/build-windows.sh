#!/bin/sh
# Builds the Windows exe with the Linux agent inside it. Usage: tools/build-windows.sh [--debug] [folder to copy it to]
# --debug: the one for tests/e2e, which can be driven from outside.
set -eu
cd "$(dirname "$0")/.."
kind=release
if [ "${1:-}" = --debug ]; then kind=debug; shift; fi
PATH="$HOME/.local/wintools/bin:$PATH"
target="${CARGO_TARGET_DIR:-$PWD/target}"
# Paths of the builder's own home folder are not written into the programs.
hide() { printf 'target.%s.rustflags=["--remap-path-prefix=%s=~"]' "$1" "$HOME"; }
cargo build --locked --release -p uanops-app --no-default-features --target x86_64-unknown-linux-musl --config "$(hide x86_64-unknown-linux-musl)"
UANOPS_AGENT="$target/x86_64-unknown-linux-musl/release/uanops"
export UANOPS_AGENT
folder="${1:-}"
if [ $kind = debug ]; then
    # Without a graphics card the window is drawn by the processor, and unoptimised code takes three times as long for that.
    set -- --config profile.dev.opt-level=1 --config 'profile.dev.package."*".opt-level=2' --config profile.dev.debug=0
else
    set -- --release
fi
cargo xwin build --locked "$@" -p uanops-app --target x86_64-pc-windows-msvc --config "$(hide x86_64-pc-windows-msvc)"
exe="$target/x86_64-pc-windows-msvc/$kind/uanops.exe"
if [ -n "$folder" ]; then
    mkdir -p "$folder"
    cp "$exe" "$folder/"
    exe="$folder/uanops.exe"
fi
ls -l "$exe"
