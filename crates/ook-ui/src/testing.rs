//! Fake services for driving [`app`](crate::app) in tests (#21 Q4). Slice 1 needs only a
//! publication backed by a committed fixture.

use std::time::Duration;

use rune::Runtime;

use crate::{Book, Services, State};

/// The committed Sherlock Holmes EPUB (`fixtures/pg1661.epub`). The path points into the source
/// tree, so this is for tests run from a checkout.
pub fn services() -> Services {
    Services::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/pg1661.epub"))
}

/// Runs frames until the layout worker has finished the chapter and the mounted pages' rasters
/// (or failed), waiting on the worker's channel rather than the clock, so what a test sees never
/// depends on timing.
///
/// While the book is busy but the worker owes nothing, the next move is the app's (#52): the
/// view's layout report, which asks for the first layout, lands a frame after the view is laid
/// out. Then it runs another frame instead of waiting.
///
/// Panics if the worker sends nothing for 30 s, or the app asks it for nothing for
/// `APP_FRAMES` frames.
pub fn settle(rt: &mut Runtime<State>) {
    const APP_FRAMES: usize = 8;
    rt.frame(0.0);
    let mut app_frames = 0;
    while rt.state.book().is_some_and(Book::busy) {
        if rt.state.book().is_some_and(Book::owed) {
            app_frames = 0;
            let mut got = false;
            rt.update(|s, _| got = s.book.as_mut().is_some_and(|b| b.wait(Duration::from_secs(30))));
            assert!(got, "the layout worker sent nothing for 30 s");
        } else {
            app_frames += 1;
            assert!(
                app_frames <= APP_FRAMES,
                "the app asked the worker for nothing in {APP_FRAMES} frames"
            );
        }
        rt.frame(0.0);
    }
}

#[cfg(test)]
mod tests {
    use rune::Env;

    use super::{services, settle};
    use crate::Status;

    /// #52: the worker can open the publication before the first frame, so its first update is
    /// in before the app has asked it for a layout. `settle` still ends on a laid-out chapter.
    #[test]
    fn settle_lays_out_when_the_worker_opened_before_the_first_frame() {
        let mut rt = crate::app(services()).headless_runtime((800.0, 600.0), Env::new(false, 2.0));
        // Take the worker's first update (the publication opened) before any frame runs.
        rt.update(|s, _| assert!(s.book.as_mut().unwrap().wait(std::time::Duration::from_secs(30))));
        settle(&mut rt);
        let book = rt.state.book().unwrap();
        assert!(matches!(book.status(), Status::Ready), "{:?}", book.status());
        assert!(book.pixels(book.current()).is_some());
    }
}
