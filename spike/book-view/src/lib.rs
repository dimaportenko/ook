//! PROTOTYPE (ook #7, reworked for the VoiceOver spike ook #23). Throwaway Rune view over
//! `ook-layout-spike` pages.
//!
//! ook #23: each page's text layer is split into one `positioned_text` per block (heading or
//! paragraph) inside a `selection_group`, so the AccessKit tree has heading/paragraph nodes with
//! per-line TextRuns, the raster and off-screen pages are hidden from accessibility, the page is a
//! `document` labelled "Page n of m" with Next/Previous page custom actions, and turns announce.
//!
//! Each page is two layers: a `rune::Pixels` image of glyphs our own code rasterized, and a
//! glyph-less `rune::positioned_text` layer (one box per char) for selection, copy and
//! hit-testing. Rune never shapes or lays out book text.

#[cfg(target_os = "macos")]
pub mod axprobe;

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

/// ook #23: one block's slice of a page, as its own positioned text layer.
pub struct BlockLayer {
    pub heading: bool,
    /// Page byte range this layer covers (including its trailing '\n').
    pub range: std::ops::Range<usize>,
    /// Layer box in page points.
    pub bbox: [f32; 4],
    pub text: PositionedText,
}

pub struct Book {
    pub style: PageStyle,
    pub pages: Arc<Vec<Page>>,
    pub texts: Vec<PositionedText>,
    pub layers: Vec<Vec<BlockLayer>>,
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
        let layers = pages.iter().map(|p| block_layers(p, &blocks)).collect();

        let (tx, rx) = channel();
        let raster_ms = Arc::new(Mutex::new(Vec::new()));
        spawn_rasterizer(rx, pages.clone(), pixels.clone(), raster_ms.clone());
        if let Ok(v) = std::env::var("OOK_PRERASTER") {
            let scale: f32 = v.parse().unwrap_or(2.0);
            for i in 0..pages.len() {
                let _ = tx.send((i, scale));
            }
        }
        Book { style, pages, texts, layers, pixels, want: Mutex::new(tx), t_fonts_ms, t_layout_ms, raster_ms }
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

/// ook #23: split a page into per-block layers (consecutive segs of one block form a layer).
fn block_layers(p: &Page, blocks: &[ook_layout_spike::Block]) -> Vec<BlockLayer> {
    let mut spans: Vec<(usize, usize, usize)> = Vec::new(); // block, start, end
    for s in &p.segs {
        match spans.last_mut() {
            Some(l) if l.0 == s.block => l.2 = s.page.end,
            _ => spans.push((s.block, s.page.start, s.page.end)),
        }
    }
    // Extend each span to the next one's start (takes the line-ending '\n's along).
    let n = spans.len();
    for k in 0..n {
        spans[k].2 = if k + 1 < n { spans[k + 1].1 } else { p.text.len() };
    }
    if let Some(f) = spans.first_mut() { f.1 = 0; }
    spans
        .into_iter()
        .map(|(b, a, e)| {
            let c0 = p.text[..a].chars().count();
            let c1 = c0 + p.text[a..e].chars().count();
            let rs = &p.rects[c0..c1];
            let live = rs.iter().filter(|r| r[2] > 0.0 || r[3] > 0.0);
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for r in live {
                x0 = x0.min(r[0]); y0 = y0.min(r[1]); x1 = x1.max(r[0] + r[2]); y1 = y1.max(r[1] + r[3]);
            }
            let bbox = [x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)];
            let shifted: Vec<[f32; 4]> = rs
                .iter()
                .map(|r| if r[2] > 0.0 || r[3] > 0.0 { [r[0] - x0, r[1] - y0, r[2], r[3]] } else { *r })
                .collect();
            let text = PositionedText::new(&p.text[a..e], shifted).view_box(bbox[2], bbox[3]);
            BlockLayer { heading: blocks[b].kind == ook_layout_spike::Kind::Heading, range: a..e, bbox, text }
        })
        .collect()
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
    /// ook #23: a turn that also tells a screen reader where it landed.
    pub fn turn_a11y(&mut self, d: isize, tx: &mut Tx) {
        self.turn(d);
        tx.announce(format!("Page {} of {}", self.page + 1, self.book.pages.len()), rune::LiveRegion::Polite);
        tx.focus(format!("page-{}", self.page), false);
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
        let n = book.pages.len();
        let mut page = el()
            .key(format!("page-{i}"))
            .absolute(0.0, 0.0)
            .size(w, h)
            .fill(paper)
            .offset(dx, 0.0)
            .offset_motion(TURN)
            .selection_group(true)
            .caret_browsing(std::env::var("OOK_NO_CARET").is_err())
            .child(el().pixels(&book.pixels[i]).absolute(0.0, 0.0).size(w, h).a11y_hidden());
        page = if i == s.page {
            page.role("document")
                .label(format!("Page {} of {}", i + 1, n))
                .a11y_action("next-page", "Next page", |s: &mut State, tx| s.turn_a11y(1, tx))
                .a11y_action("prev-page", "Previous page", |s: &mut State, tx| s.turn_a11y(-1, tx))
        } else {
            page.a11y_hidden()
        };
        for (k, bl) in book.layers[i].iter().enumerate() {
            let mut layer = positioned_text(&bl.text);
            for &b in &book.pages[i].soft_breaks {
                if bl.range.contains(&b) {
                    let r = b - bl.range.start;
                    layer = layer.uncopied(r..r + 1);
                }
            }
            layer = if bl.heading { layer.role("heading").level(1) } else { layer.role("paragraph") };
            let base = bl.range.start;
            page = page.child(
                layer
                    .key(format!("text-{i}-{k}"))
                    .absolute(bl.bbox[0], bl.bbox[1])
                    .size(bl.bbox[2], bl.bbox[3])
                    .selection_color(oklch(0.70, 0.14, 250.0).alpha(0.35))
                    .on_selection_change(move |s: &mut State, change, _tx: &mut Tx| {
                        let prefix = format!("text-{i}-");
                        let mut lo = usize::MAX;
                        let mut hi = 0;
                        if let Some(sel) = change.selection() {
                            for t in sel.texts().iter().filter(|t| t.is_selected()) {
                                let Some(key) = t.key() else { continue };
                                let Some(kk) = key.strip_prefix(&prefix).and_then(|x| x.parse::<usize>().ok()) else { continue };
                                let b = s.book.layers[i][kk].range.start;
                                lo = lo.min(b + t.range().start);
                                hi = hi.max(b + t.range().end);
                            }
                        }
                        let _ = base;
                        if lo < hi {
                            let p = &s.book.pages[i];
                            s.selected = Some(p.readable(lo..hi));
                            s.anchor = p.anchor(lo);
                        } else {
                            s.selected = None;
                            s.anchor = None;
                        }
                    }),
            );
        }
        stage = stage.child(page);
    }

    // Turn zones in the side margins (tap / click), above the page layers.
    let zone = |key: &str, x: f32, d: isize| {
        el().key(key).absolute(x, st.margin_top).size(st.margin_x, h - st.margin_top - st.margin_bottom)
            .label(if d > 0 { "Next page" } else { "Previous page" })
            .on_press_tx(move |s: &mut State, tx: &mut Tx| s.turn_a11y(d, tx))
    };
    stage = stage.child(zone("prev", 0.0, -1)).child(zone("next", w - st.margin_x, 1));

    let small = rune::TextStyle::new(12.0, 400.0);
    let footer = format!("{} / {}", s.page + 1, book.pages.len());
    stage = stage.child(
        text(footer).key("folio").a11y_hidden().font(small).color(oklch(0.55, 0.01, 85.0))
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
        Key::Right | Key::PageDown => s.turn_a11y(1, _tx),
        Key::Left | Key::PageUp => s.turn_a11y(-1, _tx),
        Key::Text(ref t) if t == " " => s.turn_a11y(1, _tx),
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
