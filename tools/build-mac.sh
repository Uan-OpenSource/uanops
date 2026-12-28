#!/bin/sh
# Makes UanOps.app and a .dmg with it. Runs on a Mac with Apple's command line tools and Rust.
# Usage: tools/build-mac.sh <THIRD-PARTY-NOTICES.txt> [folder] [target...]
# (default: out/packages, for Intel and Apple silicon in one app; publishes nothing)
set -eu
notices="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
cd "$(dirname "$0")/.."
out="${2:-out/packages}"
shift; [ $# = 0 ] || shift
[ $# -gt 0 ] || set -- x86_64-apple-darwin aarch64-apple-darwin
mkdir -p "$out"
out="$(cd "$out" && pwd)"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
export MACOSX_DEPLOYMENT_TARGET=12.0
work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT

app="$work/disk/UanOps.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources"
kinds=$#
for target in "$@"; do
    rustup target add "$target"
    cargo build --locked --release -p uanops-app --target "$target" --config "target.$target.rustflags=[\"--remap-path-prefix=$HOME=~\"]"
    cp "target/$target/release/uanops" "$work/$target"
done
(cd "$work" && lipo -create "$@" -output "$app/MacOS/uanops")
chmod 755 "$app/MacOS/uanops"
[ "$(strings -a "$app/MacOS/uanops" | grep -cF "$HOME" || true)" = 0 ] || { echo "the program holds a path of this computer" >&2; exit 1; }
[ "$("$app/MacOS/uanops" version 2>/dev/null)" = "uanops $version" ] || { echo "the program does not say version $version" >&2; exit 1; }

sed "s/@VERSION@/$version/" tools/mac/Info.plist > "$app/Info.plist"
plutil -lint "$app/Info.plist"
icons="$work/uanops.iconset"
mkdir "$icons"
for n in 16 32 128 256 512; do
    sips -z $n $n crates/uanops-app/assets/logo/uanops-icon-mac-1024.png --out "$icons/icon_${n}x$n.png" > /dev/null
    sips -z $((n * 2)) $((n * 2)) crates/uanops-app/assets/logo/uanops-icon-mac-1024.png --out "$icons/icon_${n}x$n@2x.png" > /dev/null
done
iconutil -c icns "$icons" -o "$app/Resources/uanops.icns"
cp LICENSE "$app/Resources/LICENSE.txt"
cp "$notices" "$app/Resources/THIRD-PARTY-NOTICES.txt"

# Without an account at Apple this is only a mark that nothing was changed. Apple silicon runs nothing without one.
codesign --force --sign "${UANOPS_SIGN_AS:--}" "$work/disk/UanOps.app"
codesign --verify --strict "$work/disk/UanOps.app"
ln -s /Applications "$work/disk/Applications"
cp LICENSE "$work/disk/LICENSE.txt"
name="uanops-$version-mac-$([ "$kinds" -gt 1 ] && echo universal || echo "${1%%-*}").dmg"
hdiutil create -quiet -ov -fs HFS+ -format UDZO -volname "UanOps $version" -srcfolder "$work/disk" "$out/$name"
hdiutil verify -quiet "$out/$name"
echo "$out/$name"
