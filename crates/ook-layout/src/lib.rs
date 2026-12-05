//! The reader-owned book engine (ADR-0001): XHTML content document → styled blocks → typeset →
//! paginated `Page`s → RGBA raster. Rune-free and `Send`, so it runs on a worker thread and on
//! Linux CI.
//!
//! The engine lands in the slice-1 layout ticket; this crate exists now so the workspace, the
//! Linux CI job and the dependency direction (`ook-layout` → `ook-core`, no Rune) are in place.
