//! The reader's domain: publications, reading positions and settings.
//!
//! Synchronous and free of UI and async code (#10).

pub mod epub;
pub mod reader;
pub mod settings;

pub use epub::{BookMeta, LinkTarget, Publication, Resource};
pub use reader::page_label;
pub use settings::{FontFamily, ReadingSettings, Theme};
