#!/usr/bin/env bash
# Downloads the 56-EPUB corpus from #14 into a directory (default ./corpus, gitignored) for
# `just corpus`. Idempotent: a book already there is kept, so a rerun downloads only what's missing.
#
# The list is `corpus.txt` on the research branch, pinned to the commit that wrote it, so every
# run sweeps the same books. The sources (Project Gutenberg's mirror, Standard Ebooks, the IDPF
# samples on GitHub) are public; downloads go one at a time with a pause between them, and a book
# that won't download is reported and skipped, not fatal: the PG mirror throttles.
set -euo pipefail

dir="${1:-corpus}"
list_url="https://raw.githubusercontent.com/dimaportenko/ook/988a853be345a51738bd062fa9a02551d1acc4e6/research/epub-parse-corpus/corpus.txt"
pause=2

fetch() { curl -fsSL --retry 3 --retry-delay 10 -A "ook-corpus-sweep" -o "$2" "$1"; }
origin() { sed -E 's#^(https?://[^/]+).*#\1#' <<<"$1"; }

mkdir -p "$dir"
if [[ ! -s "$dir/corpus.txt" ]]; then
    curl -fsSL --retry 3 -o "$dir/corpus.txt.part" "$list_url"
    mv "$dir/corpus.txt.part" "$dir/corpus.txt"
fi

have=0 got=0 failed=()
while IFS=$'\t' read -r name url; do
    [[ -z "$name" || "$name" == \#* ]] && continue
    out="$dir/$name.epub"
    if [[ -s "$out" ]]; then
        have=$((have + 1))
        continue
    fi
    echo "fetching $name" >&2
    fetch "$url" "$out.part" || true
    # Standard Ebooks answers with a "your download has started" page whose meta refresh carries
    # a download token; follow it once.
    if [[ -s "$out.part" ]] && ! unzip -tq "$out.part" >/dev/null 2>&1; then
        next=$(grep -oE 'url=[^"]*download-token=[^"]*' "$out.part" | head -n1 | sed 's/^url=//; s/&amp;/\&/g' || true)
        rm -f "$out.part"
        if [[ -n "$next" ]]; then
            [[ "$next" == /* ]] && next="$(origin "$url")$next"
            sleep "$pause"
            fetch "$next" "$out.part" || true
        fi
    fi
    if [[ -s "$out.part" ]] && unzip -tq "$out.part" >/dev/null 2>&1; then
        mv "$out.part" "$out"
        got=$((got + 1))
    else
        rm -f "$out.part"
        failed+=("$name")
    fi
    sleep "$pause"
done <"$dir/corpus.txt"

echo "corpus: $((have + got)) books in $dir ($got downloaded now)" >&2
if ((${#failed[@]})); then
    echo "corpus: ${#failed[@]} failed to download, skipped: ${failed[*]}" >&2
fi
