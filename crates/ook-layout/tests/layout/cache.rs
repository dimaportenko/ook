//! The chapter cache (#13, #62): the current chapter and its two neighbours, under one layout key.

use crate::support;

use std::sync::Arc;

use ook_core::ReadingSettings;
use ook_layout::{Chapter, ChapterCache, LayoutKey, Viewport};

fn key(width: f32) -> LayoutKey {
    LayoutKey {
        settings: ReadingSettings::default(),
        viewport: Viewport { width, height: 860.0 },
        scale: 2.0,
        font_set: 0,
    }
}

fn chapter() -> Arc<Chapter> {
    let bytes = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>Text.</p></body></html>"#;
    Arc::new(support::chapter(bytes, support::VIEWPORT))
}

#[test]
fn neighbours_cached_and_evicted() {
    let (narrow, wide) = (key(600.0), key(700.0));
    let mut cache = ChapterCache::new(15);

    assert_eq!(cache.focus(5, narrow), [5, 6, 4], "current, then next, then previous");
    let laid_out: Vec<_> = (4..=6).map(|_| chapter()).collect();
    for (index, chapter) in (4..=6).zip(&laid_out) {
        assert!(cache.insert(index, narrow, chapter.clone()));
    }
    assert!(cache.focus(5, narrow).is_empty(), "the window is laid out");

    // A turn into the next chapter: spine 4 leaves the window, 5 and 6 stay.
    assert_eq!(cache.focus(6, narrow), [7]);
    assert!(cache.get(4, &narrow).is_none());
    assert!(Arc::ptr_eq(&cache.get(5, &narrow).unwrap(), &laid_out[1]));
    assert!(Arc::ptr_eq(&cache.get(6, &narrow).unwrap(), &laid_out[2]));
    assert!(
        !cache.insert(4, narrow, chapter()),
        "a chapter outside the window isn't kept"
    );

    // A resize: nothing laid out under the old key is served or kept.
    assert_eq!(cache.focus(6, wide), [6, 7, 5]);
    assert!(cache.get(6, &narrow).is_none() && cache.get(6, &wide).is_none());
    assert!(!cache.insert(6, narrow, chapter()), "a stale layout isn't kept");
    assert!(cache.insert(6, wide, chapter()));
    assert_eq!(cache.focus(6, wide), [7, 5], "only what's missing is asked for");

    // The spine's ends have one neighbour.
    assert_eq!(cache.focus(0, wide), [0, 1]);
    assert_eq!(cache.focus(14, wide), [14, 13]);
}
