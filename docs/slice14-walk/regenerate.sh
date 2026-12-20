#!/usr/bin/env bash
# Regenerates slice 14's walk captures (#365) into docs/slice14-walk/*.png (ignored by git: never commit them).
# Run from a clean checkout of the commit under test (a dirty tree stamps the build `-dirty`), with the
# `corpus/` folder here (`just corpus` in the main checkout, or a symlink to it). Headless: no window, no key,
# no keychain, no user book. Builds `ook-macos --features devtools` (debug) once, a heavy build: don't run it
# beside another. Same method as docs/slice13-walk/regenerate.sh.
set -euo pipefail
cd "$(dirname "$0")/../.."
unset OPENAI_API_KEY GEMINI_API_KEY ANTHROPIC_API_KEY
OUT=docs/slice14-walk
[ -f corpus/pg-2600.epub ] || { echo "regenerate: corpus/pg-2600.epub missing: run \`just corpus\` (or link the main checkout's corpus/)" >&2; exit 1; }
cargo build -p ook-macos --features devtools
BIN=target/debug/ook-macos
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir "$WORK/data"

# War and Peace (public domain, 367 spine items), mid-book. The snap's clock never lets the counter land,
# so the folio shows the chapter part and the scrubber is by chapter (the walk's real windows count).
BOOK=corpus/pg-2600.epub
SPINE=100
# snap NAME SCENE WxH SCALE [extra --snap args...]
snap() {
  local name=$1 scene=$2 size=$3 scale=$4; shift 4
  local log; log=$(timeout 120 "$BIN" --snap "$OUT/$name.png" --scene "$scene" --settle \
    --data-dir "$WORK/data" --size "$size" --scale "$scale" "$@" "$BOOK" --spine "$SPINE" 2>&1)
  echo "$name: $(grep -o 'at-rest frames [0-9]*' <<<"$log")"
}
suffix() { [ "$1" = day ] && echo "" || echo "-$1"; }

# 1280 x 900 at 1x ("mac") and 390 x 844 at 2x ("phone"), each theme: scrubber hidden, shown, and dragged
# (the preview bubble).
for t in day sepia night; do
  s=$(suffix $t)
  for spec in "1280x900 1 mac" "390x844 2 phone"; do
    read -r size scale pre <<<"$spec"
    snap "$pre-$t-hidden" "book$s"                $size $scale
    snap "$pre-$t-shown"  "book-scrubber$s"       $size $scale
    snap "$pre-$t-drag"   "book-scrubber-drag$s"  $size $scale
  done
  # Compact landscape.
  snap "landscape-$t-shown" "book-scrubber$s"      844x390 2
  snap "landscape-$t-drag"  "book-scrubber-drag$s" 844x390 2
done
# The comfort settings on the group and the bubble.
snap rt-mac-day-shown    book-scrubber            1280x900 1 --prefer reduce-transparency
snap rt-phone-night-shown book-scrubber-night     390x844  2 --prefer reduce-transparency
snap rt-phone-night-drag book-scrubber-drag-night 390x844  2 --prefer reduce-transparency
snap ic-mac-day-shown    book-scrubber            1280x900 1 --prefer increase-contrast
snap ic-phone-night-drag book-scrubber-drag-night 390x844  2 --prefer increase-contrast
# After a scrub jump: a script opens the scrubber from the folio and clicks the track at 85 % (x 1000 on
# the 1050 pt group at 1280 x 900), and the capture is the page it lands on. The script forces every frame,
# so "at-rest frames" counts the frames a real window wouldn't draw; "animating frames" stops at the same
# number at 3 s and 8 s (47 for the show, 36 for show + jump), which is what the headless frames-at-rest rows read.
cat >"$WORK/jump.json" <<'JSON'
[{"t": 0.4, "type": "move", "key": "page-0", "wait_s": 5},
 {"t": 0.5, "type": "click", "key": "folio"},
 {"t": 1.0, "type": "click", "x": 1000, "y": 850}]
JSON
for at in 3 8; do
  log=$(timeout 120 "$BIN" --snap "$OUT/mac-day-after-jump.png" --scene book --script "$WORK/jump.json" --at $at --settle \
    --data-dir "$WORK/data" --size 1280x900 --scale 1 "$BOOK" --spine "$SPINE" 2>&1)
  echo "mac-day-after-jump at $at s: $(grep -o 'animating frames [0-9]*' <<<"$log")"
done
echo "done: $(ls "$OUT"/*.png | wc -l) PNGs in $OUT (expect 30)"
