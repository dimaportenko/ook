//! `ook-testkit`'s integration tests, one binary: each test binary costs a link and, on macOS, up
//! to a few seconds on its first launch after every rebuild, and `cargo test` runs binaries one at
//! a time. One module per area.

mod fixture;
mod golden;
mod runtime_root;
