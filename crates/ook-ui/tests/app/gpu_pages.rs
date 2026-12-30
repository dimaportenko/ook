//! On iOS a mounted page is held as its texture and a packed copy, not as bytes too (#233,
//! `ook_ui`'s `packed`). Rune drops the textures on a memory warning and in the background, and the
//! frame that needs one again must draw the page: never blank, never an old look. A headless
//! runtime has no GPU, so [`Gpu`] stands in for the host's: it takes the uploads a frame makes and
//! says what the page on screen is drawn from.

use std::collections::HashMap;

use ook_core::{Spot, Theme, Typography};
use ook_ui::Services;
use ook_ui::testing::{self, TestLibrary, settle};
use rune::render::Kind;
use rune::{Key, KeyEvent, Mods};

use crate::library::open_book;
use crate::settings::{Rt, league};
use crate::theme::{assert_still_for, pick};

const FRAME: f64 = 1.0 / 120.0;

/// The host's side of the image atlas: each of its pages' texture, by index.
#[derive(Default)]
struct Gpu(HashMap<usize, Vec<u8>>);

impl Gpu {
    /// Draws the view as `RuneView` does: builds it, and uploads what's new. The atlas keeps no
    /// bytes of its own.
    fn draw(&mut self, rt: &mut Rt) {
        let core = rt.core_mut();
        core.images.release_cpu_pages();
        core.build();
        for i in 0..core.images.pages.len() {
            let page = &core.images.pages[i];
            if !page.is_active() {
                self.0.remove(&i);
                continue;
            }
            let (width, len) = (page.width as usize, (page.width * page.height * 4) as usize);
            let texture = self.0.entry(i).or_default();
            texture.resize(len, 0);
            core.images.drain_page_uploads(i, false, |x, y, w, h, rgba| {
                for row in 0..h as usize {
                    let to = ((y as usize + row) * width + x as usize) * 4;
                    let from = row * w as usize * 4;
                    texture[to..to + w as usize * 4].copy_from_slice(&rgba[from..from + w as usize * 4]);
                }
            });
        }
    }

    fn frame(&mut self, rt: &mut Rt, dt: f64) {
        rt.frame(dt);
        self.draw(rt);
    }

    /// Whether the last frame drew `page` from its texture.
    fn drew(&self, rt: &Rt, page: &[u8]) -> bool {
        (rt.core().instances.iter())
            .filter(|i| i.kind() == Some(Kind::Image))
            .any(|i| self.0.get(&(i.params[0] as usize)).is_some_and(|t| t == page))
    }

    /// What Rune does on a memory warning (then Ook's hook runs) and on going to the background.
    fn drop_textures(&mut self, rt: &mut Rt) {
        rt.core_mut().drop_images();
        rt.core_mut().rest();
        self.0.clear();
    }

    fn memory_warning(&mut self, rt: &mut Rt) {
        self.drop_textures(rt);
        rt.update_if(ook_ui::on_memory_warning);
    }
}

fn ios() -> Services {
    Services {
        ios: true,
        ..testing::services()
    }
}

/// Spine 3's first pages as the worker draws them: a Mac's book, which keeps its bytes.
fn pages(theme: Theme) -> Vec<Vec<u8>> {
    let mut rt = league(testing::services());
    if theme != Theme::Day {
        pick(&mut rt, theme);
    }
    (0..3)
        .map(|page| bytes(&rt, page).expect("a Mac's page has its bytes"))
        .collect()
}

/// The bytes the app still holds of spine 3's `page`.
fn bytes(rt: &Rt, page: usize) -> Option<Vec<u8>> {
    let pixels = rt.state.book().unwrap().pixels(Spot { spine_index: 3, page });
    Some(pixels.expect("the page is drawn").to_rgba()?.2)
}

/// Spine 3's first page on the GPU, its frames at rest.
fn opened(services: Services) -> (Rt, Gpu) {
    let (mut rt, mut gpu) = (league(services), Gpu::default());
    gpu.draw(&mut rt);
    (rt, gpu)
}

/// As [`opened`] on iOS, with the worker held back from drawing from here on.
fn opened_then_held() -> (Rt, Gpu) {
    let (mut rt, mut gpu) = (league(testing::hold_rasters(ios())), Gpu::default());
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    testing::hold_rasters_again(&mut rt);
    gpu.draw(&mut rt);
    (rt, gpu)
}

fn turn(rt: &mut Rt) {
    let key = Key::Right;
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
}

/// The bytes of a page that has its texture are gone, and only on iOS.
#[test]
fn a_page_on_the_gpu_keeps_no_bytes() {
    let page = &pages(Theme::Day)[0];
    for services in [testing::services(), ios()] {
        let kept = !services.ios;
        let (rt, gpu) = opened(services);
        assert!(gpu.drew(&rt, page));
        assert_eq!(bytes(&rt, 0).is_some(), kept, "the page on screen");
        assert_eq!(bytes(&rt, 1).is_some(), kept, "the next page");
    }
}

/// So does a book opened from the library.
#[test]
fn a_library_books_page_on_the_gpu_keeps_no_bytes() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let services = Services {
        ios: true,
        ..library.services()
    };
    let (mut rt, mut gpu) = (testing::headless(services, (800.0, 600.0), 2.0), Gpu::default());
    settle(&mut rt);
    open_book(&mut rt, id);
    gpu.draw(&mut rt);
    let book = rt.state.book().unwrap();
    let cover = book.pixels(book.spot().unwrap()).expect("the cover is drawn");
    assert!(cover.to_rgba().is_none());
}

/// The first frame after a memory warning, and after the background, has the page on screen, and
/// a turn right then has the next page from its first frame. Again and again, with the worker held:
/// nothing waits for it. Then nothing more is drawn.
#[test]
fn dropped_textures_come_back_in_the_frame_that_needs_them() {
    let pages = pages(Theme::Day);
    let (mut rt, mut gpu) = opened_then_held();

    for _ in 0..2 {
        gpu.memory_warning(&mut rt);
        gpu.frame(&mut rt, FRAME);
        assert!(gpu.drew(&rt, &pages[0]), "blank after a memory warning");
        assert!(bytes(&rt, 0).is_none(), "its bytes stayed");

        rt.set_live_visible(false);
        gpu.drop_textures(&mut rt);
        rt.set_live_visible(true);
        gpu.frame(&mut rt, FRAME);
        assert!(gpu.drew(&rt, &pages[0]), "blank after the background");
    }
    assert!(!rt.state.book().unwrap().busy(), "the worker was asked");
    assert_still_for(&mut rt, 1.0, "after its textures came back");

    gpu.memory_warning(&mut rt);
    turn(&mut rt);
    for frame in 0..60 {
        gpu.frame(&mut rt, FRAME);
        assert!(gpu.drew(&rt, &pages[1]), "the next page was blank in frame {frame}");
    }
}

/// A slide whose textures go in the middle of it goes on with both its pages.
#[test]
fn textures_dropped_in_a_slide_come_back() {
    let pages = pages(Theme::Day);
    let (mut rt, mut gpu) = opened(ios());
    turn(&mut rt);
    for _ in 0..6 {
        gpu.frame(&mut rt, FRAME);
    }
    assert!(testing::sliding(&rt));
    gpu.memory_warning(&mut rt);
    gpu.frame(&mut rt, FRAME);
    assert!(testing::sliding(&rt));
    assert!(gpu.drew(&rt, &pages[0]) && gpu.drew(&rt, &pages[1]));
}

/// A page comes back in the look the view shows: the old theme until the new one swaps in, then
/// the new one, never the old again.
#[test]
fn a_dropped_page_comes_back_in_the_theme_shown() {
    let (day, night) = (&pages(Theme::Day)[0], &pages(Theme::Night)[0]);
    let (mut rt, mut gpu) = opened_then_held();

    pick(&mut rt, Theme::Night);
    gpu.memory_warning(&mut rt);
    gpu.frame(&mut rt, FRAME);
    assert!(gpu.drew(&rt, day), "Night hasn't been drawn yet");

    testing::release_rasters(&mut rt);
    settle(&mut rt);
    gpu.draw(&mut rt);
    assert!(gpu.drew(&rt, night) && !gpu.drew(&rt, day));
    assert!(bytes(&rt, 0).is_none(), "the new theme's page kept its bytes");
    gpu.memory_warning(&mut rt);
    gpu.frame(&mut rt, FRAME);
    assert!(gpu.drew(&rt, night) && !gpu.drew(&rt, day), "the old theme came back");
}

/// While a resize waits to lay the book out again, the old page is on screen; it comes back too,
/// and gives way to the new size's.
#[test]
fn a_dropped_page_comes_back_during_a_resize() {
    let old = &pages(Theme::Day)[0];
    let (mut rt, mut gpu) = opened(ios());
    rt.set_viewport((700.0, 600.0), 2.0);
    gpu.frame(&mut rt, FRAME);
    gpu.memory_warning(&mut rt);
    gpu.frame(&mut rt, FRAME);
    assert!(gpu.drew(&rt, old), "blank before the new layout");

    // Past the resize's pause, before the new raster has been a texture: its bytes are still here.
    gpu.frame(&mut rt, 0.2);
    settle(&mut rt);
    let new = &bytes(&rt, 0).expect("not drawn yet");
    assert_ne!(new.len(), old.len(), "the page is the old size");
    for _ in 0..2 {
        gpu.frame(&mut rt, FRAME);
        assert!(gpu.drew(&rt, new) && !gpu.drew(&rt, old), "the old size came back");
        gpu.memory_warning(&mut rt);
    }
}

/// After a typography change the old page stays over the one it lands on (#204) until that one is
/// drawn, into the same `Pixels`: from then on only the new one comes back.
#[test]
fn a_dropped_page_comes_back_at_the_new_text_size() {
    let old = &pages(Theme::Day)[0];
    let (mut rt, mut gpu) = opened_then_held();
    let larger = Typography {
        font_size: 150,
        ..Typography::default()
    };
    testing::choose_typography(&mut rt, larger);
    gpu.memory_warning(&mut rt);
    gpu.frame(&mut rt, FRAME);
    assert!(gpu.drew(&rt, old), "blank before the new page is drawn");

    testing::release_rasters(&mut rt);
    settle(&mut rt);
    let new = &bytes(&rt, 0).expect("not a texture yet");
    for _ in 0..2 {
        gpu.frame(&mut rt, FRAME);
        assert!(gpu.drew(&rt, new) && !gpu.drew(&rt, old), "the old size came back");
        gpu.memory_warning(&mut rt);
    }
}

/// A lost device: every texture is uploaded again in the next frame.
#[test]
fn a_page_comes_back_after_the_device_is_lost() {
    let page = &pages(Theme::Day)[0];
    let (mut rt, mut gpu) = opened(ios());
    gpu.0.clear();
    rt.core_mut().images.invalidate();
    gpu.frame(&mut rt, FRAME);
    assert!(gpu.drew(&rt, page));
}

/// Closing a book lets its pages go: a texture dropped after that asks for nothing.
#[test]
fn a_closed_books_pages_are_not_unpacked() {
    let (mut rt, mut gpu) = opened(ios());
    let held = {
        let book = rt.state.book().unwrap();
        book.pixels(book.spot().unwrap()).unwrap().clone()
    };
    testing::close_book(&mut rt);
    gpu.frame(&mut rt, FRAME);
    assert!(rt.state.book().is_none());
    gpu.memory_warning(&mut rt);
    gpu.frame(&mut rt, FRAME);
    assert!(held.to_rgba().is_none(), "a closed book's page was unpacked");
    assert!(
        gpu.0.values().all(|t| t.len() < 4_000_000),
        "its texture is still there"
    );
}
