//! The reader's domain: publications, reading positions, settings and the library.
//!
//! Synchronous and free of UI and async code (#10).

pub mod ai;
pub mod anchor;
pub mod clock;
pub mod config;
pub mod epub;
pub mod library;
pub mod nav;
mod open;
pub mod reader;
pub mod scrub;
pub mod secrets;
pub mod settings;
pub mod stack;
pub mod toc;
pub mod voice;

pub use anchor::{AnchorParseError, Position, TextAnchor};
pub use config::Config;
pub use epub::{BookMeta, Encrypted, LinkTarget, Publication, Resource};
pub use library::{ImportSummary, Importer, Library, Staged};
pub use nav::{Awaited, Move, Navigator, Spot, Target};
pub use reader::{BookPage, chapter_label, folio, folio_label, page_words, scrubber_words, toc_pages};
pub use settings::{Choice, FontFamily, ReadingSettings, Theme, Typography};
pub use toc::TocEntry;
