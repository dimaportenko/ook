//! `ook-layout`'s integration tests, one binary: each test binary costs a link and, on macOS, up
//! to a few seconds on its first launch after every rebuild, and `cargo test` runs binaries one at
//! a time. One module per area. `support` is shared; the snapshots are `layout__<module>__<name>`.

mod support;

mod anchors;
mod author_styles;
mod block_tree;
mod breaks;
mod cache;
mod corpus;
mod count;
mod edges;
mod examples;
mod fonts;
mod golden;
mod hyphenation;
mod images;
mod inline;
mod languages;
mod links;
mod missing;
mod nesting;
mod pages;
mod perf;
mod replaced;
mod selection;
mod settings;
