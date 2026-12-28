#!/bin/bash
# Makes the test projects for Windows and Linux from tests/projects: each a Git repository with a remote beside it.
# Usage: tools/test-projects.sh [output folder]
set -eu
cd "$(dirname "$0")/.."
from=$PWD/tests/projects
mkdir -p "${1:-out/test-projects}"
out=$(cd "${1:-out/test-projects}" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/OpsProjects/remotes"
cd "$work/OpsProjects"
# Nothing of the person who runs this gets in: no name, no settings, no hooks.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=Demo GIT_AUTHOR_EMAIL=demo@example.com GIT_COMMITTER_NAME=Demo GIT_COMMITTER_EMAIL=demo@example.com

for d in "$from"/*/; do
    p=$(basename "$d")
    [ -f "$d/package.json" ] || continue
    # Only what belongs to the project, not packages somebody installed there.
    mkdir "$p"
    git -C "$from" ls-files -z --cached --others --exclude-standard -- "$p" | tar -C "$from" --null -T - -cf - | tar -xf -
    git -C "$p" init -q -b main
    git -C "$p" config core.fileMode false
    git -C "$p" add -A
    git -C "$p" commit -qm "Start"
    git clone -q --bare "$p" "remotes/$p.git"
    git -C "remotes/$p.git" remote remove origin
    if [ "$p" = smuggler-npm ]; then
        # The remote does not get this commit. The tag `pushed` tells the reset scripts where the remote starts.
        git -C "$p" tag pushed
        key=$(od -An -v -N32 -tx1 /dev/urandom | tr -d ' \n')
        printf '{\n  "harbor": "https://harbor.example.com",\n  "harborApiKey": "%s"\n}\n' "$key" > "$p/harbor.json"
        git -C "$p" add -A
        git -C "$p" commit -qm "Add the harbor settings"
    fi
    git -C "$p" tag start
    git -C "$p" remote add origin "../remotes/$p.git"
    git -C "$p" fetch -q
    git -C "$p" branch -q --set-upstream-to origin/main
done
rm -f "$work"/OpsProjects/*/.git/hooks/*.sample "$work"/OpsProjects/remotes/*/hooks/*.sample

cd "$work"
cp "$from/linux/README.md" "$from/linux/reset.sh" OpsProjects/
chmod +x OpsProjects/reset.sh
tar --owner=0 --group=0 --numeric-owner -czf "$out/test-projects-linux.tar.gz" OpsProjects
rm OpsProjects/README.md OpsProjects/reset.sh
cp "$from/windows/README.md" OpsProjects/
# With the line ends of Windows, however this was checked out.
for f in setup.cmd setup.ps1; do sed 's/\r$//; s/$/\r/' "$from/windows/$f" > "OpsProjects/$f"; done
python3 - "$out/test-projects-windows.zip" <<'PY'
import os, sys, zipfile
with zipfile.ZipFile(sys.argv[1], 'w', zipfile.ZIP_DEFLATED) as z:
    for d, dirs, files in os.walk('OpsProjects'):
        if not dirs and not files:
            z.writestr(d + '/', '')  # Git does not open a repository without its empty folders.
        for f in files:
            z.write(os.path.join(d, f))
PY
cd "$out"
sha256sum test-projects-linux.tar.gz test-projects-windows.zip | tee SHA256SUMS
