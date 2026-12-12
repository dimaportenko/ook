#!/usr/bin/env bash
# Regenerates crates/ook-ui/NOTICES.txt (#170, #206): the third-party notices the Settings screen's
# Acknowledgements section shows and the iOS and macOS bundles carry. Needs the network only for
# the crates cargo-about reads from the cargo cache (run `cargo fetch` first on a cold machine), so
# it isn't part of `just check`; the fast guard in crates/ook-ui/tests/app/notices.rs is.
#
# cargo-about is a dev tool, not a dependency. Install the pinned version:
#   cargo install cargo-about --locked --features cli --version 0.9.3
set -euo pipefail
cd "$(dirname "$0")/.."

want=0.9.3
have=$(cargo about --version 2>/dev/null | awk '{print $2}') || true
if [ "${have:-}" != "$want" ]; then
    echo "notices: cargo-about $want is needed (found '${have:-none}')." >&2
    echo "  cargo install cargo-about --locked --features cli --version $want" >&2
    exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
timeout 600 cargo about generate --config notices/about.toml --all-features --locked --format json -o "$tmp/about.json"
python3 -I scripts/notices.py "$tmp/about.json" crates/ook-ui/NOTICES.txt
echo "notices: crates/ook-ui/NOTICES.txt ($(wc -c < crates/ook-ui/NOTICES.txt | tr -d ' ') bytes, cargo-about $have)"
