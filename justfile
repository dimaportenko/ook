# The local gate and the test recipes from #21. `just check` before every push.

# Ignored tests come in three kinds: the corpus sweep (named `corpus_*`, `just corpus`), Rune-gap
# tests that fail until a Rune bump brings the fix (named `rune_gap_*`, skipped everywhere), and
# timings (everything else ignored, `just perf`). Two more kinds are ignored and run by hand: the live
# provider tests (`live_*`, `just smoke`) and the snapshot writers (`snap_*`, `OOK_CHAT_SNAPS`);
# `just perf` skips both.

default: check

# fmt, clippy -D warnings, the workspace tests, the iOS-simulator build, and its launch path's stack
# (#239: the Debug app overflowed the iOS main thread's stack at launch).
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    cargo build -p ook-ios --target aarch64-apple-ios-sim
    python3 -I scripts/ios-stack-frames.py

# The iOS app for a generic simulator, signing off (#45). Local only: needs Xcode 27 and XcodeGen.
# `config` is Debug or Release. Derived data goes to target/xcode. Clippy first: `just check`'s runs
# on the Mac, so it never sees `ook-ios`'s iOS-only code (#389).
check-ios config="Debug":
    cargo clippy -p ook-ios --target aarch64-apple-ios-sim -- -D warnings
    xcodegen generate --quiet --spec apps/ios/project.yml
    xcodebuild build -quiet -project apps/ios/Ook.xcodeproj -scheme Ook -configuration {{config}} -destination 'generic/platform=iOS Simulator' -derivedDataPath target/xcode CODE_SIGNING_ALLOWED=NO

# The iOS app for the simulator, signed (Debug), so its keychain works (#284): the chat's key
# checks need it. `check-ios`'s unsigned build has no keychain, so its chat only says "Secret store
# unavailable". Derived data goes to target/xcode-signed.
sim-signed:
    xcodegen generate --quiet --spec apps/ios/project.yml
    xcodebuild build -quiet -project apps/ios/Ook.xcodeproj -scheme Ook -configuration Debug -destination 'generic/platform=iOS Simulator' -derivedDataPath target/xcode-signed -allowProvisioningUpdates DEVELOPMENT_TEAM=F2MP7G7FM5

# Timing tests (ignored, release): they print their numbers and gate nothing. `--ignored` also
# selects the live provider tests (`live_*`, `just smoke`) and the snapshot writers (`snap_*`, which
# need `OOK_CHAT_SNAPS`), so both are skipped by name, and the provider keys are unset so nothing
# here can send a real request (#315). `just perf dist` times the shipped builds' profile, and takes
# minutes longer to build.
perf profile="release":
    env -u OPENAI_API_KEY -u GEMINI_API_KEY -u ANTHROPIC_API_KEY cargo test --workspace --profile {{profile}} -- --ignored --nocapture --skip corpus_ --skip rune_gap_ --skip live_ --skip snap_

# Deep property runs.
soak:
    PROPTEST_CASES=4096 cargo test --release -p ook-core -p ook-layout

# Reproduce a flake: run one test `runs` times, `jobs` at a time, beside a CPU burner per core.
# e.g. `just stress ook-ui app headless::no_turn_past_book_ends`: each crate has one integration
# test binary (`app`, `layout`), and a test's name starts with its module. Fails if any run failed.
stress package target test runs="1000" jobs="16":
    scripts/stress.sh {{package}} {{target}} {{test}} {{runs}} {{jobs}}

# The live provider tests (#247, #253): real API calls with your own keys, a few cents. Never in
# `check` or CI. `OPENAI_API_KEY=… GEMINI_API_KEY=… just smoke` runs every provider's (a provider
# whose key isn't set fails its test); `GEMINI_API_KEY=… just smoke gemini` runs one.
smoke provider="":
    @case "{{provider}}" in ""|openai|gemini) ;; *) echo "smoke: provider must be openai or gemini, not '{{provider}}'" >&2; exit 1;; esac
    cargo test -p ook-ai -- --ignored live_{{provider}}

# Rewrite every PNG and JSON golden from the current output. Review the diff before committing.
bless:
    OOK_BLESS=1 cargo test --workspace

# The corpus sweep (#14, #31): downloads the corpus into ./corpus (gitignored, kept between runs)
# and runs the ignored `corpus_*` tests in release, which print a line per book.
corpus profile="release":
    scripts/fetch-corpus.sh corpus
    cargo test --profile {{profile}} -p ook-layout --test layout -- --ignored --nocapture corpus_

# Build and run the commit under test (#89): `just walk` is origin/main, `just walk 94` is PR #94's head,
# or give a branch, tag or commit. One persistent worktree, `ook-walk`, so rebuilds stay warm; the
# window shows the commit (in the chrome at the top). See docs/agents/delegating.md.
# `--library` opens the library over the persistent ook-walk-data folder; `--fresh` empties it first.
walk *args:
    scripts/walk.sh {{args}}

# Each worktree's target/ is 3-27 GB; see docs/agents/delegating.md. `just tidy --help` for flags.
# Remove finished worktrees and their target/. Dry run unless --yes; keeps dirty, unpushed, in use.
tidy *args:
    scripts/tidy.sh {{args}}

# Prune stale artifacts from this checkout's target/debug/deps (#337): 60,000+ loose objects in a
# long-lived worktree slow macOS font fallback in tests (~10x for one test). Deletes libraries' loose
# objects and executables linked over --hours (24) before their newest variant; no crate rebuilds.
# `--dry-run` only counts. Only on your own target/. See docs/agents/delegating.md.
prune-deps *args:
    python3 -I scripts/prune-deps.py {{args}}

# Ook.app (#105, ADR-0004): the `dist` binary (stripped; its dSYM in ook-dsyms/macos beside the
# main checkout), Info.plist and icon in target/bundle/Ook.app, signed with the local Apple
# Development identity for team F2MP7G7FM5, not sandboxed. Local only.
bundle-macos:
    scripts/bundle-macos.sh

# The third-party notices (#170, #206): crates/ook-ui/NOTICES.txt, the crates the apps ship (#260) by
# cargo-about plus the bundled fonts' and hyphenation patterns' notices. A dev tool, not a dependency; it needs the
# network (to fetch crates on a cold cache), so it isn't in `just check`: the guard test is.
# Install: cargo install cargo-about --locked --features cli --version 0.9.3
notices:
    scripts/notices.sh
