#!/bin/sh
# Xcode's pre-compile phase (ADR-0004): builds the ook-ios staticlib the Ook target links, for
# $RUST_TARGET (device or simulator) in $RUST_PROFILE (debug or dist), both set by project.yml.
# A cargo failure fails the Xcode build.
set -eu

# Named, so that a Release build can't quietly link another profile's library.
case "$RUST_PROFILE" in
    debug) profile=dev ;;
    dist) profile=dist ;;
    *) echo "build-rust: RUST_PROFILE must be debug or dist, not '$RUST_PROFILE'" >&2; exit 1 ;;
esac

# cargo runs in a clean environment, as from a terminal: Xcode exports the iOS SDK and many
# other settings that break the C builds of host-side build scripts. rustup (not on Xcode's
# PATH) picks the toolchain from rust-toolchain.toml; .cargo/config.toml sets the iOS minimum.
cd "$SRCROOT/../.."
exec env -i \
    HOME="$HOME" \
    PATH="${CARGO_HOME:-$HOME/.cargo}/bin:/usr/bin:/bin:/usr/sbin:/sbin" \
    ${CARGO_HOME:+CARGO_HOME="$CARGO_HOME"} \
    ${RUSTUP_HOME:+RUSTUP_HOME="$RUSTUP_HOME"} \
    DEVELOPER_DIR="$DEVELOPER_DIR" \
    cargo build -p ook-ios --target "$RUST_TARGET" --profile "$profile"
