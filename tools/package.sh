#!/bin/sh
# Makes what people download, from the last commit: an installer and a zip for Windows, a .deb, an .rpm and an archive for Linux, the source, and SHA256SUMS.
# Usage: tools/package.sh [folder]     (default: out/packages; publishes nothing)
set -eu
cd "$(dirname "$0")/.."
repo="$PWD"
out="${1:-$repo/out/packages}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
[ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "There are changes that are not committed. Packages are made from commits." >&2; exit 1; }
commit="$(git rev-parse --short=12 HEAD)"
when="$(git show -s --format=%ct HEAD)"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"

# A number stands for one build, so that a report can be matched to its code.
if tagged="$(git rev-parse -q --verify "refs/tags/v$version^{commit}")" && [ "$tagged" != "$(git rev-parse HEAD)" ]; then
    echo "$version is taken by an earlier build. Run tools/next-version.sh and commit first." >&2
    exit 1
fi

work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT
mkdir "$work/source"
# The same source that people get, so the programs are proof that it is complete. .gitattributes says what is left out.
git archive --prefix="uanops-$version-source/" HEAD > "$work/source.tar"
tar -x --strip-components=1 -C "$work/source" -f "$work/source.tar"
for private in CLAUDE.md HANDOFF.md docs/SPEC.md docs/spikes docs/public-release design; do
    [ ! -e "$work/source/$private" ] || { echo "$private must not be in the source archive" >&2; exit 1; }
done
! grep -rlF -e "$HOME" "$work/source" || { echo "these name a folder of this computer" >&2; exit 1; }
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/target}"
export CARGO_TARGET_DIR
cd "$work/source"
cargo build --locked --release -p uanops-app --target x86_64-unknown-linux-gnu \
    --config "target.x86_64-unknown-linux-gnu.rustflags=[\"--remap-path-prefix=$HOME=~\"]"
linux="$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/uanops"
tools/build-windows.sh
windows="$CARGO_TARGET_DIR/x86_64-pc-windows-msvc/release/uanops.exe"
python3 tools/notices.py "$work/notices.txt"

for program in "$linux" "$windows"; do
    # Counted, because `grep -q` would end `strings` early.
    [ "$(strings "$program" | grep -cF -e "$HOME" -e "$work" -e UANOPS_WSL_HOME)" = 0 ] || { echo "$program holds a path of this computer or a setting for tests" >&2; exit 1; }
done
[ "$("$linux" version)" = "uanops $version" ] || { echo "the program does not say version $version" >&2; exit 1; }

readme() { # system, how to start
    cat <<T
UanOps CE $version for $1

$2
INSTALL.txt says what you need, how to update and how to remove it. Press F1 in UanOps for the manual.

This is an early version. Use it on projects that are in Git.
The program is not signed. Compare the download with SHA256SUMS before you open it.

Built from commit $commit.
Copyright (C) 2026 Uan Software
UanOps is free software under the GNU Affero General Public License, version 3, without any warranty.
The full text is in LICENSE.txt, and the licences of parts made by others are in THIRD-PARTY-NOTICES.txt.
The source code of this version is uanops-$version-source.tar.gz. Whoever gave you UanOps also gives you that.
T
}
fill() { # folder, program, system, how to start
    mkdir -p "$1"
    cp "$2" "$1/"
    cp LICENSE "$1/LICENSE.txt"
    cp "$work/notices.txt" "$1/THIRD-PARTY-NOTICES.txt"
    # Links to other pages of the manual lead nowhere from here.
    sed 's/\[\([^]]*\)\]([^)]*)/\1/g' docs/manual/install.md > "$1/INSTALL.txt"
    readme "$3" "$4" > "$1/README.txt"
    find "$1" -exec touch -d "@$when" {} +
}
name="uanops-$version"
fill "$work/w/$name-windows-x64" "$windows" "Windows (x64)" "Put this folder where you want to keep it, and open uanops.exe."
fill "$work/l/$name-linux-x64" "$linux" "Linux (x64)" "Put uanops in a folder on your PATH, such as ~/.local/bin, and run it."
chmod 755 "$work/l/$name-linux-x64/uanops"
sed 's/^Put this folder.*/Open UanOps from the Start menu./' "$work/w/$name-windows-x64/README.txt" > "$work/readme"
mkdir "$work/i"
cp -p "$work/w/$name-windows-x64"/* "$work/i/"
cp "$work/readme" "$work/i/README.txt"
printf '\n\n%s\n\nThe installer itself was made with NSIS, https://nsis.sourceforge.io, which has the zlib/libpng licence.\n' "$(printf '=%.0s' $(seq 80))" >> "$work/i/THIRD-PARTY-NOTICES.txt"
SOURCE_DATE_EPOCH="$when" "$work/source/tools/build-installer.sh" "$version" "$work/i" "$work/$name-windows-x64-setup.exe"
sed 's/^Put uanops in a folder.*/Open UanOps from the menu, or run uanops./' "$work/l/$name-linux-x64/README.txt" > "$work/readme"
mkdir "$work/p" "$work/made"
cp -p "$work/l/$name-linux-x64"/* "$work/p/"
cp "$work/readme" "$work/p/README.txt"
SOURCE_DATE_EPOCH="$when" "$work/source/tools/build-linux-packages.sh" "$version" "$work/p" "$work/made"
rm -f "$out"/uanops-*.deb "$out"/uanops-*.rpm "$out"/uanops-*-setup.exe "$out"/uanops-*.zip "$out"/uanops-*.tar.gz "$out/SHA256SUMS"
(cd "$work/w" && find "$name-windows-x64" | LC_ALL=C sort | TZ=UTC zip -qX -@ "$out/$name-windows-x64.zip")
tar -C "$work/l" --sort=name --owner=0 --group=0 --numeric-owner -cf - "$name-linux-x64" | gzip -9n > "$out/$name-linux-x64.tar.gz"
gzip -9n < "$work/source.tar" > "$out/$name-source.tar.gz"
cp "$work/$name-windows-x64-setup.exe" "$work/made/$name-linux-x64.deb" "$work/made/$name-linux-x64.rpm" "$out/"
cd "$out"
sha256sum "$name-linux-x64.deb" "$name-linux-x64.rpm" "$name-linux-x64.tar.gz" "$name-source.tar.gz" "$name-windows-x64-setup.exe" "$name-windows-x64.zip" > SHA256SUMS
cd "$repo"
[ -n "${tagged:-}" ] || git tag -a "v$version" -m "UanOps $version" "$commit"
echo "UanOps $version from $commit:"
ls -l "$out"
