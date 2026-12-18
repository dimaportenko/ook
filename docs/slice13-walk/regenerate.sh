#!/usr/bin/env bash
# Regenerates slice 13's walk captures (#328) into docs/slice13-walk/*.png (ignored by git: never commit them).
# Run from a clean checkout of the commit under test (a dirty tree stamps the build `-dirty`), after `just corpus`
# in the main checkout (the `corpus/` folder must be here, or a symlink to it). Headless: no window, no keychain,
# no key. Builds `ook-macos` (debug, `devtools`) once, which is a heavy build: don't run it beside another.
set -euo pipefail
cd "$(dirname "$0")/../.."
unset OPENAI_API_KEY GEMINI_API_KEY ANTHROPIC_API_KEY
OUT=docs/slice13-walk
[ -d corpus ] || { echo "regenerate: corpus/ missing: run \`just corpus\` (or link the main checkout's)" >&2; exit 1; }
cargo build -p ook-macos --features devtools
cargo build -p ook-core --example import
BIN=target/debug/ook-macos
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

# The seeded library: 17 public-domain or CC0 books, in a temp --data-dir per theme.
BOOKS=(fixtures/pg1661.epub fixtures/se-the-time-machine.epub fixtures/images.epub fixtures/links.epub
       fixtures/embedded-font.epub corpus/pgimg-1342.epub)
for f in corpus/se-*.epub; do case $f in *time-machine*) ;; *) BOOKS+=("$f") ;; esac; done
mkdir "$WORK/day"
target/debug/examples/import --data-dir "$WORK/day" "${BOOKS[@]}" >/dev/null
for t in sepia night; do
  cp -R "$WORK/day" "$WORK/$t"
  sqlite3 "$WORK/$t/library.sqlite3" "INSERT INTO settings (id, theme) VALUES (1,'$t') ON CONFLICT(id) DO UPDATE SET theme=excluded.theme;"
done

P=fixtures/pg1661.epub
# snap NAME SCENE THEME WxH SCALE [extra --snap args...]
snap() {
  local name=$1 scene=$2 theme=$3 size=$4 scale=$5; shift 5
  local log; log=$(timeout 120 "$BIN" --snap "$OUT/$name.png" --scene "$scene" --settle \
    --data-dir "$WORK/$theme" --size "$size" --scale "$scale" "$@" 2>&1)
  echo "$name: $(grep -o 'at-rest frames [0-9]*' <<<"$log")"
}

for t in day sepia night; do
  toc=book-toc; [ "$t" = day ] || toc=book-toc-$t
  for spec in "1280x900 1 mac" "390x844 2 phone"; do
    read -r size scale pre <<<"$spec"
    snap "$pre-$t-library"  library            "$t" "$size" "$scale"
    snap "$pre-$t-delete"   library-delete     "$t" "$size" "$scale"
    snap "$pre-$t-aa"       library-book-panel "$t" "$size" "$scale"
    snap "$pre-$t-toc"      "$toc"             "$t" "$size" "$scale" "$P" --spine 3
    snap "$pre-$t-settings" settings           "$t" "$size" "$scale"
  done
done
# Compact landscape.
snap landscape-day-library  library            day   844x390 2
snap landscape-day-aa       library-book-panel day   844x390 2
snap landscape-night-toc    book-toc-night     night 844x390 2 "$P" --spine 3
# Reduce Transparency.
RT=(--prefer reduce-transparency)
snap rt-mac-day-delete   library-delete     day   1280x900 1 "${RT[@]}"
snap rt-mac-day-aa       library-book-panel day   1280x900 1 "${RT[@]}"
snap rt-mac-sepia-toc    book-toc-sepia     sepia 1280x900 1 "${RT[@]}" "$P" --spine 3
snap rt-phone-night-aa     library-book-panel night 390x844 2 "${RT[@]}"
snap rt-phone-night-delete library-delete     night 390x844 2 "${RT[@]}"
# A listbox open in Aa: a --script click on the trigger, captured at 3 s.
click() { printf '[{"t": 0.4, "type": "move", "key": "%s", "wait_s": 5}, {"t": 0.5, "type": "click", "key": "%s"}]' "$1" "$1" >"$WORK/$1.json"; }
click theme-trigger; click font-trigger
snap mac-day-aa-listbox        library-book-panel day   1280x900 1 --script "$WORK/theme-trigger.json" --at 3
snap phone-night-aa-listbox    library-book-panel night 390x844  2 --script "$WORK/font-trigger.json" --at 3
snap rt-mac-sepia-aa-listbox   library-book-panel sepia 1280x900 1 "${RT[@]}" --script "$WORK/theme-trigger.json" --at 3
echo "done: $(ls "$OUT"/*.png | wc -l) PNGs in $OUT (expect 41). Listbox runs read many at-rest frames: a script forces every frame."
