#!/usr/bin/env bash
# Frees disk taken by finished worktrees of this repo: each one's target/ is 3-27 GB, and parallel
# worktrees filled the disk and stalled every agent. See docs/agents/delegating.md.
#
# Usage: scripts/tidy.sh [--yes] [--all] [--trim-incremental] [<worktree path>...]
#   (no flag)           dry run: print what would go and why the rest stays
#   --yes               actually remove
#   --all               consider every linked worktree, not only finished ones: a clean, pushed
#                       worktree goes even if an agent still owns it, so only when none are running
#   <path>...           consider just these worktrees
#   --trim-incremental  also drop the main checkout's target/*/incremental (rebuilt on demand)
#
# A worktree is finished when its branch's PR is merged (gh, at or past the local HEAD), its
# upstream branch is gone from origin, or it is a detached HEAD already in origin/main.
# Whatever is selected, a worktree is kept if it has uncommitted or untracked changes, commits
# that are on no origin ref and in no merged PR, or a process whose cwd is inside it. The main
# checkout and its target/ are never removed. Nothing outside `git worktree list` is touched.
set -euo pipefail

act=0 all=0 trim=0 paths=""
for arg in "$@"; do
    case "$arg" in
        --yes) act=1 ;;
        --all) all=1 ;;
        --trim-incremental) trim=1 ;;
        --dry-run) act=0 ;;
        -h|--help) sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        -*) echo "tidy: unknown flag $arg" >&2; exit 2 ;;
        *) paths="$paths$(cd "$arg" && pwd -P)"$'\n' ;;
    esac
done

main=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
main=$(cd "$main" && pwd -P)
here=$(git rev-parse --show-toplevel)
here=$(cd "$here" && pwd -P)
mode=$([ $act = 1 ] && echo "" || echo " (dry run: pass --yes to remove)")

free_gb() { df -k "$main" | awk 'NR==2 { printf "%d", $4 / 1048576 }'; }
size_kb() { du -sk "$1" 2>/dev/null | awk '{ print $1 }'; }
human() { awk -v k="$1" 'BEGIN { if (k >= 1048576) printf "%.1f GB", k / 1048576; else printf "%d MB", k / 1024 }'; }

echo "tidy: $(free_gb) GB free before$mode"
git fetch --prune --quiet origin

cwds=$(lsof -a -d cwd -Fn 2>/dev/null | sed -n 's/^n//p' || true)
under() { awk -v r="$1" '$0 == r || index($0, r "/") == 1 { f = 1 } END { exit !f }'; }
in_use() { printf '%s\n' "$cwds" | under "$1"; }

# Merged PRs as "branch oid" lines; empty if gh is missing or offline (then only upstream-gone counts).
merged_prs=$(gh pr list --state merged --limit 500 --json headRefName,headRefOid \
    --jq '.[] | "\(.headRefName) \(.headRefOid)"' 2>/dev/null || true)

freed=0
reclaim() { # path label
    local kb; kb=$(size_kb "$1")
    if [ $act = 1 ]; then
        if git worktree remove "$1"; then
            freed=$((freed + kb)); echo "removed  $1 ($2, $(human "$kb"))"
        else
            echo "kept     $1: git worktree remove refused"
        fi
    else
        freed=$((freed + kb)); echo "remove   $1 ($2, $(human "$kb"))"
    fi
}

while IFS=$'\t' read -r wt branch; do
    wt=$(cd "$wt" 2>/dev/null && pwd -P) || continue
    [ "$wt" = "$main" ] && continue
    label=${branch:-detached}
    # `just walk`'s persistent worktree (#89): its warm target/ is the point.
    if [ "$(basename "$wt")" = ook-walk ]; then
        echo "keep     $wt ($label): the \`just walk\` worktree"; continue
    fi
    if [ -n "$paths" ]; then
        printf '%s' "$paths" | grep -qxF "$wt" || continue
    fi

    head=$(git -C "$wt" rev-parse HEAD)
    finished=""
    if [ -n "$branch" ]; then
        for oid in $(printf '%s\n' "$merged_prs" | awk -v b="$branch" '$1 == b { print $2 }'); do
            git merge-base --is-ancestor "$head" "$oid" 2>/dev/null && finished="PR merged" && break
        done
    fi
    if [ -n "$finished" ]; then
        :
    elif [ -n "$branch" ] && [ -n "$(git config "branch.$branch.merge" || true)" ] &&
        ! git rev-parse --verify --quiet "$branch@{upstream}" >/dev/null 2>&1; then
        finished="upstream gone"
    elif [ -z "$branch" ] && git merge-base --is-ancestor "$head" origin/main; then
        finished="in origin/main"
    fi

    if [ -z "$finished" ] && [ $all = 0 ] && [ -z "$paths" ]; then
        echo "keep     $wt ($label): not merged"; continue
    fi
    if [ "$wt" = "$here" ]; then
        echo "keep     $wt ($label): tidy is running from it"; continue
    fi
    if [ -n "$(git -C "$wt" status --porcelain)" ]; then
        echo "keep     $wt ($label): uncommitted changes"; continue
    fi
    if [ "$finished" != "PR merged" ] && [ -n "$(git rev-list -1 "$head" --not --remotes=origin)" ]; then
        echo "keep     $wt ($label): unpushed commits"; continue
    fi
    if in_use "$wt"; then
        echo "keep     $wt ($label): a process is working in it"; continue
    fi
    reclaim "$wt" "$label, ${finished:-selected}"
done < <(git worktree list --porcelain | awk '
    /^worktree / { if (p != "") print p "\t" b; p = substr($0, 10); b = "" }
    /^branch / { b = substr($0, 19) }
    END { if (p != "") print p "\t" b }')

[ $act = 1 ] && git worktree prune

if [ $trim = 1 ]; then
    # Incremental caches only speed up rebuilds of the workspace's own crates; dependencies stay.
    if lsof -a -c cargo -c rustc -d cwd -Fn 2>/dev/null | sed -n 's/^n//p' | under "$main"; then
        echo "keep     $main/target/*/incremental: cargo is building in the main checkout"
    else
        for inc in "$main"/target/*/incremental "$main"/target/*/*/incremental; do
            [ -d "$inc" ] || continue
            kb=$(size_kb "$inc"); freed=$((freed + kb))
            [ $act = 1 ] && rm -rf "$inc"
            echo "$([ $act = 1 ] && echo removed || echo remove)   $inc ($(human "$kb"))"
        done
    fi
fi

echo "tidy: $([ $act = 1 ] && echo freed || echo would free) $(human "$freed"); $(free_gb) GB free"
[ "$(free_gb)" -lt 30 ] && echo "tidy: under 30 GB free: tidy before spawning more worktrees" >&2
exit 0
