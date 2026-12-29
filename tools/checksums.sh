#!/bin/bash
# Writes the SHA-256 of every package in a folder: a file for each, such as uanops-0.1.32-linux-x64.deb.sha256, and SHA256SUMS with all of them.
# Usage: tools/checksums.sh [folder]     Run it again after adding the .dmg.
set -euo pipefail
cd "${1:-$(dirname "$0")/../out/packages}"
shopt -s nullglob
all=(uanops-*.deb uanops-*.dmg uanops-*.exe uanops-*.rpm uanops-*.tar.gz uanops-*.zip)
[ ${#all[@]} -gt 0 ] || { echo "No packages in $PWD" >&2; exit 1; }
rm -f uanops-*.sha256 SHA256SUMS
sha256sum "${all[@]}" | LC_ALL=C sort -k2 > SHA256SUMS
while read -r line; do echo "$line" > "${line##* }.sha256"; done < SHA256SUMS
cat SHA256SUMS
