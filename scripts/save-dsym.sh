#!/bin/sh
# Keeps a shipped build's dSYM, so its crash reports can be read after the next build has replaced
# it: ook-dsyms/<platform>/<date>-<commit>-<uuid>.zip (~60 MB, a quarter of the dSYM), beside the
# main checkout, so it outlives the worktree that made the build (outside a git checkout: in
# target/). The newest 10 per platform are kept; a simulator build's isn't. A failed save fails the
# build. Usage: save-dsym.sh <platform> <x.dSYM>
# The UUID is what a crash report names its binary by; the date and commit are for people.
set -eu

platform=$1
dsym=$2
keep=10
case $platform in
    *iphonesimulator) echo "save-dsym: a simulator build, not kept"; exit 0 ;;
esac
cd "$(dirname "$0")/.."
uuid=$(/usr/bin/xcrun dwarfdump --uuid "$dsym" | awk 'NR==1 {print $2}')
[ -n "$uuid" ] || { echo "save-dsym: no UUID in $dsym" >&2; exit 1; }
commit=$(git rev-parse --short=7 HEAD 2>/dev/null || echo nogit)
[ -z "$(git status --porcelain 2>/dev/null)" ] || commit=$commit-dirty
if common=$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null); then
    root=$(dirname "$(dirname "$common")")
else
    root=$PWD/target
fi
dir=$root/ook-dsyms/$platform
name=$(date +%Y%m%d-%H%M)-$commit-$uuid.zip
mkdir -p "$dir"

# Written aside and renamed, so a failed write (a full disk) leaves every kept copy as it was.
tmp=$(mktemp "$dir/.save-dsym.XXXXXX")
trap 'rm -f "$tmp"' EXIT
# The trailing /: cargo's `target/<profile>/*.dSYM` is a link into `deps`, and ditto must follow it.
/usr/bin/ditto -c -k "$dsym/" "$tmp"
chmod 644 "$tmp"
mv -f "$tmp" "$dir/$name"

# The others this script named, newest first. Nothing else in the folder is ever deleted.
own='[0-9]{8}-[0-9]{4}-([0-9a-f]{7,40}|nogit)(-dirty)?-[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}\.zip'
others() {
    ls "$dir" | grep -Ex "$own" | grep -Fxv "$name" | sort -r
}
# The same binary again (a rebuild that changed nothing): one copy.
others | grep -e "-$uuid\.zip\$" | while read -r old; do rm -f "$dir/$old"; done
others | tail -n +$keep | while read -r old; do rm -f "$dir/$old"; done
echo "save-dsym: $dir/$name ($(du -h "$dir/$name" | awk '{print $1}'))"
