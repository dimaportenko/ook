//! [`ChapterCache`]: laid-out chapters keyed by `(spine index, layout key)`, keeping only the
//! current chapter and its two neighbours (#13). Synchronous, with no threads: the book view's
//! worker drives it.

use std::collections::BTreeMap;
use std::sync::Arc;

use ook_core::Typography;

use crate::chapter::Chapter;
use crate::typeset::Viewport;

/// Everything a layout depends on besides the content document: a chapter laid out under one
/// key is never served under another. The theme isn't in it (#203): a page's colours are the
/// raster's business ([`crate::raster`] takes the theme), so a theme change never lays a chapter
/// out again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutKey {
    /// The reading settings that move text: the theme's left out.
    pub typography: Typography,
    pub viewport: Viewport,
    /// Device pixels per point.
    pub scale: f32,
    /// Which fonts the engine sets text in. The caller picks the value and changes it whenever
    /// the fonts do. It stays 0 in the book view: a book's embedded fonts register when it opens,
    /// into an engine made for it (#183), so the faces a chapter can see never change while the
    /// book is open.
    pub font_set: u64,
}

/// The current chapter and its two neighbours, laid out under one [`LayoutKey`].
///
/// Generic over what a laid-out chapter is, so a caller can cache its own stand-in for a
/// document that failed to parse. The chapters are shared, so a view may keep the pages it shows
/// after the cache moves on.
#[derive(Debug)]
pub struct ChapterCache<C = Chapter> {
    spine_count: usize,
    focus: Option<(usize, LayoutKey)>,
    chapters: BTreeMap<usize, Arc<C>>,
}

impl<C> ChapterCache<C> {
    /// An empty cache for a spine of `spine_count` content documents.
    pub fn new(spine_count: usize) -> ChapterCache<C> {
        ChapterCache {
            spine_count,
            focus: None,
            chapters: BTreeMap::new(),
        }
    }

    /// Makes `index` the current chapter under `key`. Evicts every chapter outside
    /// `index-1..=index+1` and every chapter if the key changed, and returns the chapters still
    /// to lay out, in order: the current one, the next, then the previous. Ones already cached
    /// and ones past the spine's ends are left out.
    pub fn focus(&mut self, index: usize, key: LayoutKey) -> Vec<usize> {
        if self.focus.is_none_or(|(_, old)| old != key) {
            self.chapters.clear();
        }
        self.focus = Some((index, key));
        self.chapters.retain(|&i, _| i.abs_diff(index) <= 1);
        [Some(index), index.checked_add(1), index.checked_sub(1)]
            .into_iter()
            .flatten()
            .filter(|&i| i < self.spine_count && !self.chapters.contains_key(&i))
            .collect()
    }

    /// Keeps `chapter`, laid out for spine `index` under `key`, if it belongs to the current
    /// window and key. Returns whether it was kept: a layout the cache has moved on from is
    /// dropped.
    pub fn insert(&mut self, index: usize, key: LayoutKey, chapter: Arc<C>) -> bool {
        let wanted = self
            .focus
            .is_some_and(|(focus, current)| current == key && index < self.spine_count && index.abs_diff(focus) <= 1);
        if wanted {
            self.chapters.insert(index, chapter);
        }
        wanted
    }

    /// Spine `index`'s chapter, if it's cached under `key`.
    pub fn get(&self, index: usize, key: &LayoutKey) -> Option<Arc<C>> {
        let (_, current) = self.focus?;
        (current == *key).then(|| self.chapters.get(&index).cloned()).flatten()
    }
}
