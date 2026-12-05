#!/usr/bin/env bash
# Runs one test many times in parallel beside CPU burners, to reproduce a flake that only shows
# under load (#52, PR #54). Usage: scripts/stress.sh <package> <test-target> <test-name> [runs] [jobs]
# Prints each failing run's output and exits 1 if any run failed.
set -euo pipefail

pkg="$1" target="$2" name="$3" runs="${4:-1000}" jobs="${5:-16}"

bin=$(cargo test -p "$pkg" --test "$target" --no-run --message-format=json 2>/dev/null |
    jq -r --arg t "$target" 'select(.reason == "compiler-artifact" and .target.name == $t and .executable != null) | .executable' |
    tail -1)
[[ -x "$bin" ]] || { echo "stress: no test binary for -p $pkg --test $target" >&2; exit 2; }
"$bin" --exact "$name" --list --format terse 2>/dev/null | grep -q . ||
    { echo "stress: no test named $name in $target" >&2; exit 2; }

logs=$(mktemp -d)
burners=()
for _ in $(seq "$(sysctl -n hw.ncpu 2>/dev/null || nproc)"); do
    yes >/dev/null &
    burners+=($!)
    disown
done
trap 'kill "${burners[@]}" 2>/dev/null; rm -rf "$logs"' EXIT

seq "$runs" | xargs -P "$jobs" -I{} sh -c \
    '"$0" --exact "$1" -q >"$2/{}.log" 2>&1 && rm "$2/{}.log" || true' "$bin" "$name" "$logs"

failed=$(find "$logs" -name '*.log' | wc -l | tr -d ' ')
for f in "$logs"/*.log; do [[ -e "$f" ]] && { echo "--- run $(basename "$f" .log)"; tail -20 "$f"; }; done
echo "stress: $name failed $failed of $runs runs ($jobs at a time, under load)"
[[ "$failed" == 0 ]]
