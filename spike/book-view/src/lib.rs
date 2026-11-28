//! PROTOTYPE (ook #7). Throwaway Rune view over `ook-layout-spike` pages.
//!
//! Each page is two layers: a `rune::Pixels` image of glyphs our own code rasterized, and a
//! glyph-less `rune::positioned_text` layer (one box per char) for selection, copy and
//! hit-testing. Rune never shapes or lays out book text.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ook_layout_spike::{Page, PageStyle, RasterContext, Typesetter, parse_chapter, raster};
use rune::Spring;
use rune::{
    AppSpec, Cx, El, Key, KeyEvent, Pixels, PositionedText, Tx, el, oklch, positioned_text, text,
};

pub const XHTML: &str = include_str!("../../assets/red-headed-league.xhtml");
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../../assets/fonts/SourceSerif4-Regular.ttf"),
    include_bytes!("../../assets/fonts/SourceSerif4-It.ttf"),
    include_bytes!("../../assets/fonts/SourceSerif4-Semibold.ttf"),
];

const INK: [u8; 3] = [28, 26, 22];
/// Page turn: 0.32 s, no bounce.
pub const TURN: Spring = Spring::new(0.32, 0.0);

pub struct Book {
    pub style: PageStyle,
    pub pages: Arc<Vec<Page>>,
    pub texts: Vec<PositionedText>,
    pub pixels: Vec<Pixels>,
    want: Mutex<Sender<(usize, f32)>>,
    /// Timings, for the spike report.
    pub t_fonts_ms: f64,
    pub t_layout_ms: f64,
    pub raster_ms: Arc<Mutex<Vec<f64>>>,
}

impl Book {
    pub fn load(style: PageStyle) -> Book {
        let t0 = Instant::now();
        let mut ts = Typesetter::new(FONTS);
        let t_fonts_ms = t0.elapsed().as_secs_f64() * 1e3;
        let t1 = Instant::now();
        let blocks = parse_chapter(XHTML).expect("chapter parses");
        let pages = Arc::new(ts.paginate(&blocks, &style));
        let t_layout_ms = t1.elapsed().as_secs_f64() * 1e3;

        let texts = pages
            .iter()
            .map(|p| PositionedText::new(p.text.as_str(), p.rects.clone()).view_box(p.width, p.height))
            .collect();
        let pixels: Vec<Pixels> = pages.iter().map(|_| Pixels::new()).collect();

        let (tx, rx) = channel();
        let raster_ms = Arc::new(Mutex::new(Vec::new()));
        spawn_rasterizer(rx, pages.clone(), pixels.clone(), raster_ms.clone());
        if let Ok(v) = std::env::var("OOK_PRERASTER") {
            let scale: f32 = v.parse().unwrap_or(2.0);
            for i in 0..pages.len() {
                let _ = tx.send((i, scale));
            }
        }
        Book { style, pages, texts, pixels, want: Mutex::new(tx), t_fonts_ms, t_layout_ms, raster_ms }
    }

    /// Ask the raster thread for pages around `page` at `scale` (idempotent).
    fn want(&self, page: usize, scale: f32) {
        let tx = self.want.lock().unwrap();
        // Current page first, then forward neighbour, then the rest of the window.
        for d in [0isize, 1, -1, 2, -2] {
            let i = page as isize + d;
            if i >= 0 && (i as usize) < self.pages.len() {
                let _ = tx.send((i as usize, scale));
            }
        }
    }
}

/// One worker owns the swash context; it fills `Pixels` from its thread (Rune wakes the window).
fn spawn_rasterizer(rx: Receiver<(usize, f32)>, pages: Arc<Vec<Page>>, px: Vec<Pixels>, log: Arc<Mutex<Vec<f64>>>) {
    std::thread::Builder::new()
        .name("ook-raster".into())
        .spawn(move || {
            let mut scx = RasterContext::new();
            let mut done: HashSet<(usize, u32)> = HashSet::new();
            while let Ok((i, scale)) = rx.recv() {
                if !done.insert((i, scale.to_bits())) {
                    continue;
                }
                let t = Instant::now();
                let (w, h, rgba) = raster(&pages[i], scale, INK, &mut scx);
                log.lock().unwrap().push(t.elapsed().as_secs_f64() * 1e3);
                px[i].set(w, h, rgba);
            }
        })
        .expect("spawn rasterizer");
}

pub struct State {
    pub book: Arc<Book>,
    pub page: usize,
    /// The current selection as the reader means it, plus its layout-independent anchor.
    pub selected: Option<String>,
    pub anchor: Option<(usize, usize)>,
    /// Page turns queued by the autoturn thread (`OOK_AUTOTURN`), applied in `poll`.
    pub queued_turns: Arc<std::sync::atomic::AtomicUsize>,
}

impl State {
    pub fn new(style: PageStyle) -> State {
        State { book: Arc::new(Book::load(style)), page: 0, selected: None, anchor: None, queued_turns: Default::default() }
    }
    pub fn turn(&mut self, d: isize) {
        let n = self.book.pages.len() as isize;
        self.page = (self.page as isize + d).clamp(0, n - 1) as usize;
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let book = &s.book;
    let st = &book.style;
    let (w, h) = (st.width, st.height);
    book.want(s.page, cx.env().scale);

    let paper = oklch(0.97, 0.012, 85.0);
    let lo = s.page.saturating_sub(2);
    let hi = (s.page + 2).min(book.pages.len() - 1);

    let mut stage = el().key("stage").size(w, h).fill(paper).clip_soft(0.0);
    for i in lo..=hi {
        let dx = (i as f32 - s.page as f32) * w;
        let mut layer = positioned_text(&book.texts[i]);
        for &b in &book.pages[i].soft_breaks {
            layer = layer.uncopied(b..b + 1);
        }
        let page = el()
            .key(format!("page-{i}"))
            .absolute(0.0, 0.0)
            .size(w, h)
            .fill(paper)
            .offset(dx, 0.0)
            .offset_motion(TURN)
            .child(el().pixels(&book.pixels[i]).absolute(0.0, 0.0).size(w, h))
            .child(
                layer
                    .key(format!("text-{i}"))
                    .absolute(0.0, 0.0)
                    .size(w, h)
                    .selection_color(oklch(0.70, 0.14, 250.0).alpha(0.35))
                    .on_selection_change(move |s: &mut State, change, _tx: &mut Tx| {
                        let sel = change.selection().and_then(|sel| {
                            sel.texts().iter().find(|t| t.key() == Some(&format!("text-{i}")) && t.is_selected()).cloned()
                        });
                        match sel {
                            Some(t) => {
                                let p = &s.book.pages[i];
                                s.selected = Some(p.readable(t.range()));
                                s.anchor = p.anchor(t.range().start);
                            }
                            None => {
                                s.selected = None;
                                s.anchor = None;
                            }
                        }
                    }),
            );
        stage = stage.child(page);
    }

    // Turn zones in the side margins (tap / click), above the page layers.
    let zone = |key: &str, x: f32, d: isize| {
        el().key(key).absolute(x, st.margin_top).size(st.margin_x, h - st.margin_top - st.margin_bottom)
            .on_press(move |s: &mut State| s.turn(d))
    };
    stage = stage.child(zone("prev", 0.0, -1)).child(zone("next", w - st.margin_x, 1));

    let small = rune::TextStyle::new(12.0, 400.0);
    let footer = format!("{} / {}", s.page + 1, book.pages.len());
    stage = stage.child(
        text(footer).key("folio").font(small).color(oklch(0.55, 0.01, 85.0))
            .absolute(0.0, h - st.margin_bottom * 0.6).w(w).align(rune::Align::Center),
    );
    if let Some(sel) = &s.selected {
        let mut preview: String = sel.chars().take(90).collect();
        if sel.chars().count() > 90 {
            preview.push('…');
        }
        let anchor = s.anchor.map(|(b, o)| format!(" @ block {b}+{o}")).unwrap_or_default();
        stage = stage.child(
            text(format!("“{}”{} ({} chars)", preview.replace('\n', " ¶ "), anchor, sel.chars().count()))
                .key("selection").font(small).color(oklch(0.45, 0.10, 250.0))
                .absolute(st.margin_x, st.margin_top * 0.3).w(w - 2.0 * st.margin_x).nowrap().truncate(),
        );
    }
    stage
}

pub fn on_key(s: &mut State, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    match ev.key {
        Key::Right | Key::PageDown => s.turn(1),
        Key::Left | Key::PageUp => s.turn(-1),
        Key::Text(ref t) if t == " " => s.turn(1),
        _ => return false,
    }
    true
}

pub fn poll(s: &mut State, _clock: f64, tx: &mut Tx) -> bool {
    let n = s.queued_turns.swap(0, std::sync::atomic::Ordering::SeqCst);
    if n > 0 {
        // No input caused this commit, so Rune would land it at once; ask for the spring.
        tx.animated();
    }
    for _ in 0..n {
        s.turn(1);
    }
    n > 0
}

pub fn spec(style_init: fn() -> State) -> AppSpec<State> {
    let st = PageStyle::default();
    AppSpec { on_key: Some(on_key), poll: Some(poll), ..AppSpec::new("Ook spike: The Red-Headed League", (st.width, st.height), style_init, view) }
}

pub fn desktop_state() -> State {
    State::new(PageStyle::default())
}
