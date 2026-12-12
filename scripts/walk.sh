#!/usr/bin/env bash
# Builds and runs the commit under test for a by-hand walk (#89), without touching the main
# checkout's branch or any uncommitted work there.
#
# Usage: scripts/walk.sh [<ref>] [--library [--fresh]]
#   <ref>      origin/main (default), a PR number (that PR's head), a branch, a tag or a commit
#   --library  open the library instead of the fixture, over a persistent walk data folder,
#              ook-walk-data beside the main checkout (never the real one, #102)
#   --fresh    empty that folder first
# Plain walks open the fixture as a loose book, and its Close shows the same walk library.
#
# To put books in the walk's library before Add lands (#107):
#   cargo run -p ook-core --example import -- --data-dir ../ook-walk-data fixtures/pg1661.epub
#
# It fetches, checks `ref` out in one persistent detached worktree, `ook-walk` beside the main
# checkout, and runs `cargo run --release -p ook-macos -- fixtures/pg1661.epub` there. The
# worktree has its own target/ (APFS-cloned from the main checkout's on first use) and stays
# warm between walks: scripts/tidy.sh leaves it alone. The build is a release build made with
# OOK_DEV_BUILD=1, so the window shows the commit (in the chrome bar at the top) and stderr
# prints `ook: <commit>` at launch.
set -euo pipefail

ref=origin/main
library=0
fresh=0
for arg in "$@"; do
    case $arg in
        --library) library=1 ;;
        --fresh) fresh=1 ;;
        -*) echo "walk: unknown flag $arg" >&2; exit 2 ;;
        *)
            if [ -n "${ref_given:-}" ]; then
                echo "walk: one ref only, got $ref and $arg" >&2
                exit 2
            fi
            ref=$arg
            ref_given=1
            ;;
    esac
done
if [ "$fresh" = 1 ] && [ "$library" = 0 ]; then
    echo "walk: --fresh needs --library" >&2
    exit 2
fi
main=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
wt="$(dirname "$main")/ook-walk"
data="$(dirname "$main")/ook-walk-data"

git -C "$main" fetch --quiet --prune origin
# A PR number is at most six digits; a longer all-digit ref is a commit.
if [[ $ref =~ ^[0-9]{1,6}$ ]]; then
    git -C "$main" fetch --quiet origin "pull/$ref/head"
    sha=$(git -C "$main" rev-parse FETCH_HEAD)
else
    # A local ref (branch, tag, commit, origin/main) wins over `origin/<ref>`, which may be stale.
    sha=$(git -C "$main" rev-parse --verify --quiet "$ref^{commit}" || true)
    remote=$(git -C "$main" rev-parse --verify --quiet "origin/$ref^{commit}" || true)
    if [ -z "$sha" ]; then
        sha=${remote:?walk: no such ref: $ref}
    elif [ -n "$remote" ] && [ "$remote" != "$sha" ]; then
        echo "walk: warning: local $ref and origin/$ref differ; using local ($ref)" >&2
    fi
fi

# Someone may have deleted ../ook-walk by hand: forget a registered but missing worktree.
git -C "$main" worktree prune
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
if [ "$library" = 1 ]; then
    if [ "$fresh" = 1 ]; then
        rm -rf "$data"
    fi
    mkdir -p "$data"
    echo "walk: library in $data"
    OOK_DEV_BUILD=1 exec cargo run --release -p ook-macos -- --data-dir "$data"
fi
# The loose book's Close shows the walk's library too, not the dev folder's.
mkdir -p "$data"
OOK_DEV_BUILD=1 exec cargo run --release -p ook-macos -- --data-dir "$data" fixtures/pg1661.epub
