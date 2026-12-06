#!/usr/bin/env bash
# Builds and runs the commit under test for a by-hand walk (#89), without touching the main
# checkout's branch or any uncommitted work there.
#
# Usage: scripts/walk.sh [<ref>]
#   <ref>   origin/main (default), a PR number (that PR's head), a branch, a tag or a commit
#
# It fetches, checks `ref` out in one persistent detached worktree, `ook-walk` beside the main
# checkout, and runs `cargo run --release -p ook-macos -- fixtures/pg1661.epub` there. The
# worktree has its own target/ (APFS-cloned from the main checkout's on first use) and stays
# warm between walks: scripts/tidy.sh leaves it alone. The build is a release build made with
# OOK_DEV_BUILD=1, so the window shows the commit (chrome bar: tap the centre) and stderr
# prints `ook: <commit>` at launch.
set -euo pipefail

ref=${1:-origin/main}
main=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
wt="$(dirname "$main")/ook-walk"

git -C "$main" fetch --quiet --prune origin
if [[ $ref =~ ^[0-9]+$ ]]; then
    git -C "$main" fetch --quiet origin "pull/$ref/head"
    sha=$(git -C "$main" rev-parse FETCH_HEAD)
elif git -C "$main" rev-parse --verify --quiet "origin/$ref^{commit}" >/dev/null; then
    sha=$(git -C "$main" rev-parse "origin/$ref^{commit}")
else
    sha=$(git -C "$main" rev-parse --verify "$ref^{commit}")
fi

if [ ! -e "$wt/.git" ]; then
    git -C "$main" worktree add --quiet --detach "$wt" "$sha"
    if [ -d "$main/target" ]; then
        echo "walk: cloning the main checkout's target/ into $wt (first use)"
        cp -c -R "$main/target" "$wt/target"
    fi
fi
# The walk worktree is ours: whatever is in it goes, so the stamp never says -dirty.
git -C "$wt" checkout --quiet --detach --force "$sha"
git -C "$wt" clean --quiet -fd

echo "walk: $(git -C "$wt" rev-parse --short=7 HEAD) $(git -C "$wt" log -1 --format=%s)"
cd "$wt"
OOK_DEV_BUILD=1 exec cargo run --release -p ook-macos -- fixtures/pg1661.epub
