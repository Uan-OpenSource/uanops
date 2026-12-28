#!/bin/sh
# Makes the .deb and the .rpm. Usage: tools/build-linux-packages.sh <version> <folder with uanops and the texts> <folder for the packages>
# Needs dpkg-deb and rpmbuild. SOURCE_DATE_EPOCH sets the time of the files.
set -eu
version="$1"
files="$(cd "$2" && pwd)"
out="$(cd "$3" && pwd)"
cd "$(dirname "$0")/.."
PATH="$HOME/.local/wintools/bin:$PATH"
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(date +%s)}"
umask 022
work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT

tree() { # folder, folder for the licences
    install -Dm755 "$files/uanops" "$1/usr/bin/uanops"
    install -Dm644 tools/linux/uanops.desktop "$1/usr/share/applications/uanops.desktop"
    install -Dm644 crates/uanops-app/assets/logo/uanops-icon.svg "$1/usr/share/icons/hicolor/scalable/apps/uanops.svg"
    install -Dm644 crates/uanops-app/assets/logo/uanops-icon-256.png "$1/usr/share/icons/hicolor/256x256/apps/uanops.png"
    install -Dm644 -t "$1/usr/share/doc/uanops" "$files/INSTALL.txt" "$files/README.txt"
    install -Dm644 -t "$1/$2" "$files/LICENSE.txt" "$files/THIRD-PARTY-NOTICES.txt"
}

deb="$work/deb"
tree "$deb" usr/share/doc/uanops
cat > "$deb/usr/share/doc/uanops/copyright" <<T
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: UanOps CE
Source: https://github.com/Uan-OpenSource/uanops

Files: *
Copyright: 2026 Uan Software
License: AGPL-3.0-only
 The full text is in LICENSE.txt, and the licences of parts made by others are
 in THIRD-PARTY-NOTICES.txt, both in this folder.
T
mkdir "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<T
Package: uanops
Version: $version
Architecture: amd64
Maintainer: Uan Software
Section: devel
Priority: optional
Homepage: https://github.com/Uan-OpenSource/uanops
Installed-Size: $(du -sk --apparent-size "$deb/usr" | cut -f1)
Depends: libc6 (>= 2.39), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, curl, git
Recommends: ca-certificates, libfontconfig1, libvulkan1, mesa-vulkan-drivers, xdg-desktop-portal, xdg-utils
Description: Keep your local Node.js projects running and patched
 UanOps starts and stops your dev servers, finds outdated and vulnerable
 packages, and installs updates in the project's own folder. It runs the
 project's checks before and after, and can put everything back.
 .
 Node.js is needed too. Install it the way your projects expect.
T
(cd "$deb" && find usr -type f | LC_ALL=C sort | xargs md5sum > DEBIAN/md5sums)
chmod 644 "$deb/DEBIAN/control" "$deb/DEBIAN/md5sums"
find "$work" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
dpkg-deb --root-owner-group -Zxz --build "$deb" "$out/uanops-$version-linux-x64.deb" > /dev/null

tree "$work/rpm" usr/share/licenses/uanops
find "$work/rpm" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
rpmbuild --quiet -bb --target x86_64 --define "version $version" --define "tree $work/rpm" --define "_topdir $work/top" \
    --define "_dbpath $work/db" --define "_rpmdir $work/made" tools/linux/uanops.spec
cp "$work"/made/x86_64/*.rpm "$out/uanops-$version-linux-x64.rpm"
