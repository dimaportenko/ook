//! The reader's domain: publications, reading positions and settings.
//!
//! Synchronous and free of UI and async code (#10).

pub mod anchor;
pub mod epub;
pub mod nav;
pub mod reader;
pub mod settings;
pub mod toc;

pub use anchor::{AnchorParseError, Position, TextAnchor};
pub use epub::{BookMeta, LinkTarget, Publication, Resource};
pub use nav::{Awaited, Move, Navigator, Spot, Target};
pub use reader::{chapter_label, page_label};
pub use settings::{FontFamily, ReadingSettings, Theme};
pub use toc::TocEntry;
