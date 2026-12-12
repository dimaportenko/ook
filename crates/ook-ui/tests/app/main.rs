//! `ook-ui`'s integration tests, one binary: each test binary costs a link and, on macOS, about a
//! second on its first launch after every rebuild, and `cargo test` runs binaries one at a time.
//! One module per area; `just stress ook-ui app headless::<test>` runs one of them.

mod first_open;
mod fonts;
mod headless;
mod images;
mod layout_worker;
mod library;
mod links;
mod opening;
mod settings;
mod theme;
mod turns;
mod typography;
mod wheel;
