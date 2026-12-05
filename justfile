# The local gate and the test recipes from #21. `just check` before every push.

# Ignored tests come in two kinds: the corpus sweep (named `corpus_*`, `just corpus`) and
# timings (everything else ignored, `just perf`).

default: check

# fmt, clippy -D warnings, the workspace tests, and the iOS-simulator build.
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    cargo build -p ook-ios --target aarch64-apple-ios-sim

# Timing tests (ignored, release): they print their numbers and gate nothing.
perf:
    cargo test --workspace --release -- --ignored --nocapture --skip corpus_

# Deep property runs.
soak:
    PROPTEST_CASES=4096 cargo test --release -p ook-core -p ook-layout

# Rewrite every PNG and JSON golden from the current output. Review the diff before committing.
bless:
    OOK_BLESS=1 cargo test --workspace

# The corpus sweep (#14, #31): downloads the corpus into ./corpus (gitignored, kept between runs)
# and runs the ignored `corpus_*` tests in release, which print a line per book.
corpus:
    scripts/fetch-corpus.sh corpus
    cargo test --release -p ook-layout --test corpus -- --ignored --nocapture corpus_
