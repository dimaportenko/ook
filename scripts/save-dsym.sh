#!/bin/sh
# Keeps a shipped build's dSYM, so its crash reports can be read after the next build has replaced
# it: target/dsyms/<platform>/<date>-<commit>-<uuid>.zip (~60 MB, a quarter of
# the dSYM). Usage: save-dsym.sh <platform> <x.dSYM>
# The UUID is what a crash report names its binary by; the date and commit are for people.
set -eu

platform=$1
dsym=$2
cd "$(dirname "$0")/.."
uuid=$(/usr/bin/xcrun dwarfdump --uuid "$dsym" | awk 'NR==1 {print $2}')
[ -n "$uuid" ] || { echo "save-dsym: no UUID in $dsym" >&2; exit 1; }
commit=$(git rev-parse --short=7 HEAD 2>/dev/null || echo nogit)
[ -z "$(git status --porcelain 2>/dev/null)" ] || commit=$commit-dirty
dir=target/dsyms/$platform
# The same binary again (a rebuild that changed nothing): one copy.
rm -f "$dir"/*-"$uuid".zip
out=$dir/$(date +%Y%m%d-%H%M)-$commit-$uuid.zip
mkdir -p "$dir"
# The trailing /: cargo's `target/<profile>/*.dSYM` is a link into `deps`, and ditto must follow it.
/usr/bin/ditto -c -k "$dsym/" "$out"
echo "save-dsym: $out ($(du -sh "$out" | awk '{print $1}'))"
