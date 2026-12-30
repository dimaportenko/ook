//! `ook-ui`'s integration tests, one binary: each test binary costs a link and, on macOS, about a
//! second on its first launch after every rebuild, and `cargo test` runs binaries one at a time.
//! One module per area; `just stress ook-ui app headless::<test>` runs one of them.

mod ai_settings;
mod book_template;
mod chat;
mod chat_links;
mod chat_look;
mod chat_model;
mod chat_panel;
mod chat_passage;
mod chrome_and_controls;
mod counting;
mod cover_guard;
mod first_open;
mod focus_rings;
mod fonts;
mod gpu_pages;
mod headless;
mod images;
mod layout_worker;
mod library;
mod links;
mod logs;
mod nesting;
mod notices;
mod opening;
mod paper_and_glass;
mod preferences;
mod scrubber;
mod selection;
mod settings;
mod settings_look;
mod settings_screen;
mod speak;
mod theme;
mod toc_look;
mod toc_pages;
mod turns;
mod typography;
mod voiceover;
mod wheel;

/// Rune's accessibility tree as `serde_json`'s value, which the golden compare and the tests' finders
/// read: Rune returns its own JSON type.
fn a11y_json(rt: &rune::Runtime<ook_ui::State>) -> serde_json::Value {
    serde_json::from_str(&rt.accessibility_json().to_string()).expect("Rune writes JSON")
}
