#!/usr/bin/env bash
# Adds the slice-14 walk's public-domain books to a library data folder (#365): `docs/slice14-walk/seed-library.sh
# ../ook-walk-data`. Additive: it never empties the folder (`just walk --fresh` does, and the user's choice). Needs
# `corpus/` here (`just corpus`, or a link to the main checkout's). Books are fixtures/ and the corpus only (CC0 or
# public domain). A book already imported keeps its row (a second run adds nothing).
set -euo pipefail
cd "$(dirname "$0")/../.."
unset OPENAI_API_KEY GEMINI_API_KEY ANTHROPIC_API_KEY
DATA=${1:?usage: seed-library.sh DATA_DIR}
[ -f corpus/pg-2600.epub ] || { echo "seed: corpus/ missing: run \`just corpus\`" >&2; exit 1; }
cargo build -p ook-core --example import
# The long ones first: War and Peace (about 3,000 pages at 390 x 707, 1.2 s to count) and Shakespeare's complete works
# (7,300 pages, 2.4 s). Then medium and short ones, and the fixtures.
target/debug/examples/import --data-dir "$DATA" \
  corpus/pg-2600.epub corpus/pg-100.epub \
  corpus/se-herman-melville-moby-dick.epub corpus/se-fyodor-dostoevsky-crime-and-punishment-constance-garnett.epub \
  corpus/se-jane-austen-pride-and-prejudice.epub corpus/pgimg-1342.epub corpus/se-t-s-eliot-poetry.epub \
  fixtures/pg1661.epub fixtures/se-the-time-machine.epub fixtures/images.epub fixtures/links.epub fixtures/embedded-font.epub
