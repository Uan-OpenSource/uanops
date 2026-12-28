#!/bin/bash
# Puts demo projects back as they were at the start. Usage: ./reset.sh [project]...
set -eu
cd "$(dirname "$0")"
export COREPACK_ENABLE_DOWNLOAD_PROMPT=0
[ $# -gt 0 ] || set -- $(ls -d */ | tr -d / | grep -v '^remotes$')
for p in "$@"; do
    # Only the projects made for this: they have a tag `start` and a remote here.
    [ -d "remotes/$p.git" ] && git -C "$p" rev-parse -q --verify refs/tags/start >/dev/null || { echo "$p is not a demo project" >&2; exit 1; }
    echo "== $p"
    git -C "$p" checkout -q -f main
    git -C "$p" reset -q --hard start
    git -C "$p" clean -q -fdx
    # Most were pushed completely at the start. One has a commit that was not.
    at=main
    ! git -C "$p" rev-parse -q --verify refs/tags/pushed >/dev/null || at=refs/tags/pushed
    git -C "$p" push -q --force origin "$at:refs/heads/main"
    with=npm
    [ ! -e "$p/pnpm-lock.yaml" ] || with=pnpm
    [ ! -e "$p/yarn.lock" ] || with=yarn
    [ ! -e "$p/bun.lock" ] || with=bun
    command -v $with >/dev/null || { echo "   $with is not installed, so its packages are not either. That is a good test for UanOps."; continue; }
    (
        cd "$p"
        case "$(ls)" in
            *pnpm-lock.yaml*) pnpm install --frozen-lockfile ;;
            *yarn.lock*) yarn install ;;
            *bun.lock*) bun install --frozen-lockfile ;;
            *) npm ci --no-audit --no-fund ;;
        esac
    ) > /dev/null || echo "   the install failed: run it in $p to see why" >&2
done
