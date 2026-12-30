#!/bin/sh
# Makes the installer for Windows with NSIS. Usage: tools/build-installer.sh <version> <folder with the files> <installer.exe> [name, and what a silent uninstall answers about the data: both for tests]
set -eu
version="$1"
files="$(cd "$2" && pwd)"
out="$(cd "$(dirname "$3")" && pwd)/$(basename "$3")"
cd "$(dirname "$0")/installer"
PATH="$HOME/.local/wintools/bin:$PATH"
# A copy of NSIS that was unpacked rather than installed has to be told where its parts are.
own="$HOME/.local/wintools/root/usr/share/nsis"
if [ -z "${NSISDIR:-}" ] && [ -d "$own" ]; then export NSISDIR="$own"; fi
makensis -V2 -WX "-DVERSION=$version" "-DFILES=$files" "-DOUT=$out" ${4:+"-DNAME=$4"} ${5:+"-DDATA=$5"} uanops.nsi
