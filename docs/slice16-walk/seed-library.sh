#!/usr/bin/env bash
# Adds the slice-16 walk's books to a library data folder (#390, for #391): `docs/slice16-walk/seed-library.sh
# ../ook-walk-data`. Additive: it never empties the folder, and a book already there keeps its row. Needs `corpus/`,
# here or in the main checkout (`just corpus`). Public domain or CC0 only.
#
# A relative DATA_DIR is taken from the repo root, not from where you run this. Close Ook first: opening the library, as
# the import does, clears `books/.staging/`, where a running Ook may be adding a book.
#
# The same books are left in target/slice16-walk/, for AirDrop to the iPhone and the iPad.
set -euo pipefail
cd "$(dirname "$0")/../.."
unset OPENAI_API_KEY GEMINI_API_KEY ANTHROPIC_API_KEY
DATA=${1:?usage: seed-library.sh DATA_DIR}
CORPUS=corpus
[ -d "$CORPUS" ] || CORPUS=$(git worktree list --porcelain | sed -n '1s/^worktree //p')/corpus
DRACULA=$CORPUS/se-bram-stoker-dracula.epub
CRIME=$CORPUS/se-fyodor-dostoevsky-crime-and-punishment-constance-garnett.epub
for book in "$DRACULA" "$CRIME"; do
  [ -f "$book" ] || { echo "seed: $book missing: run \`just corpus\`" >&2; exit 1; }
done
OUT=target/slice16-walk
mkdir -p "$OUT"
cp "$DRACULA" "$OUT/dracula.epub"
cp "$CRIME" "$OUT/crime-and-punishment.epub"
cp fixtures/pg1661.epub "$OUT/sherlock-holmes.epub"
python3 -I docs/slice16-walk/french-book.py "$OUT/candide.epub"
cargo build -p ook-core --example import
# From the paths slice 14's script imports, not the copies: the library knows a book by its source path, so another path
# would add a second copy.
target/debug/examples/import --data-dir "$DATA" \
  "$CRIME" "$DRACULA" "$OUT/candide.epub" fixtures/pg1661.epub
echo "seed: the books are also in $PWD/$OUT"
