#!/bin/sh
# Gives the next build its number: 0.1.17 becomes 0.1.18, in Cargo.toml, Cargo.lock and the changelog.
# Every build that someone gets has a number of its own. Commit what this changes, then run tools/package.sh.
set -eu
cd "$(dirname "$0")/.."
now="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
case "$now" in *[!0-9.]*|"") echo "cannot count on from version '$now'" >&2; exit 1 ;; esac
grep -q '^## Next$' CHANGELOG.md || { echo "CHANGELOG.md has no '## Next' with what changed since $now" >&2; exit 1; }
next="${now%.*}.$((${now##*.} + 1))"
sed -i "0,/^version = \"$now\"$/s//version = \"$next\"/" Cargo.toml
sed -i "s/^## Next$/## $next - $(date +%F)/" CHANGELOG.md
cargo metadata --offline --format-version 1 >/dev/null
echo "$next"
