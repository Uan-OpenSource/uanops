#!/bin/sh
# Installs the .deb and the .rpm on clean systems in containers, opens the window on a virtual screen, and removes them again.
# Usage: tools/try-linux-packages.sh [folder]     (default: out/packages; needs Docker, which keeps the two images it downloads)
set -eu
cd "$(dirname "$0")/.."
from="$(cd "${1:-out/packages}" && pwd)"
work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT
cp "$from"/uanops-*-linux-x64.deb "$work/uanops.deb"
cp "$from"/uanops-*-linux-x64.rpm "$work/uanops.rpm"
tar -xzf "$from"/uanops-*-linux-x64.tar.gz --strip-components=1 -C "$work"
version="$(basename "$from"/uanops-*-linux-x64.deb | sed 's/^uanops-\(.*\)-linux-x64.deb$/\1/')"

cat > "$work/try.sh" <<'T'
bad=0
ok() { what="$1"; shift; if "$@" > /tmp/said 2>&1; then echo "  ok   $what"; else echo "  FAIL $what"; tail -5 /tmp/said; bad=1; fi; }
there() { [ -x /usr/bin/uanops ] && [ -f /usr/share/applications/uanops.desktop ] && [ -f /usr/share/icons/hicolor/scalable/apps/uanops.svg ]; }
gone() { ! ls /usr/bin/uanops /usr/share/applications/uanops.desktop /usr/share/icons/hicolor/*/apps/uanops.* 2> /dev/null; }
opens() { "$1" & p=$!; sleep 5; kill "$p" 2> /dev/null && ! grep -q 'cannot open\|panicked' /tmp/said; }
says_why() { ! /w/uanops 2> /tmp/why && cat /tmp/why && grep -q "libxkbcommon-x11.so.0.*$1" /tmp/why; }
T
cat > "$work/debian.sh" <<'T'
. /w/try.sh; export DEBIAN_FRONTEND=noninteractive HOME=/root
ok "the list of packages" apt-get update
ok "a virtual screen" apt-get install -y xvfb
Xvfb :7 > /dev/null 2>&1 & sleep 1; export DISPLAY=:7
ok "without its libraries it says how to install them" says_why "sudo apt install .*libxkbcommon-x11-0"
cp /w/uanops.deb /tmp; ok "installs" apt-get install -y /tmp/uanops.deb
ok "program, menu entry and icon are there" there
ok "is version $1" sh -c "uanops version | grep -Fx 'uanops $1'"
ok "opens" opens uanops
ok "installs over itself" apt-get install -y --reinstall /tmp/uanops.deb
ok "can be removed" apt-get remove -y uanops
ok "nothing of it is left" gone
exit $bad
T
cat > "$work/fedora.sh" <<'T'
. /w/try.sh; export HOME=/root
ok "a virtual screen" dnf install -y --setopt=install_weak_deps=False xorg-x11-server-Xvfb
Xvfb :7 > /dev/null 2>&1 & sleep 1; export DISPLAY=:7
ok "without its libraries it says how to install them" says_why "sudo dnf install .*libxkbcommon-x11"
ok "installs" dnf install -y /w/uanops.rpm
ok "program, menu entry and icon are there" there
ok "is version $1" sh -c "uanops version | grep -Fx 'uanops $1'"
ok "opens" opens uanops
ok "installs over itself" dnf reinstall -y /w/uanops.rpm
ok "can be removed" dnf remove -y uanops
ok "nothing of it is left" gone
exit $bad
T
one() { # name, image
    if docker run --rm -v "$work:/w:ro" "$2" bash "/w/$1.sh" "$version" > "$work/$1.out" 2> "$work/$1.err"; then end="passed"; else end="FAILED"; fi
    echo "$2: $end"; cat "$work/$1.out"
    [ "$end" = passed ] || { tail -5 "$work/$1.err"; return 1; }
}
echo "UanOps $version"
one debian debian:13-slim & a=$!
one fedora fedora:latest & b=$!
bad=0; wait "$a" || bad=1; wait "$b" || bad=1
exit "$bad"
