//! Rasterizing a [`Page`] to RGBA through swash, on the CPU (ADR-0001). The UI only wraps the
//! bytes in `rune::Pixels`, so pages are golden-testable without a GPU or Rune.

use ook_core::Theme;
use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Format, Vector};

use crate::page::Page;

/// Swash's glyph cache. Keep one per thread and reuse it across pages.
#[derive(Default)]
pub struct RasterContext(ScaleContext);

impl RasterContext {
    pub fn new() -> RasterContext {
        RasterContext::default()
    }
}

/// An RGBA8 image, rows top to bottom, straight (not premultiplied) alpha in sRGB, as Rune's
/// `Pixels` takes it. A page is opaque; a decoded image ([`crate::decode_image`]) may not be.
#[derive(Clone, PartialEq, Eq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Raster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Raster({}×{})", self.width, self.height)
    }
}

/// `page` at `scale` device pixels per point, its text in `theme`'s colours on its paper.
pub fn raster(page: &Page, scale: f32, theme: Theme, cx: &mut RasterContext) -> Raster {
    let w = (page.width * scale).round().max(1.0) as i32;
    let h = (page.height * scale).round().max(1.0) as i32;
    let mut coverage = vec![0u8; (w * h) as usize];
    for &fill in &page.fills {
        fill_rect(&mut coverage, w, h, fill, scale);
    }
    for run in &page.runs {
        let Some(font) = FontRef::from_index(run.font.data.data(), run.font.index as usize) else {
            continue;
        };
        let mut scaler =
            cx.0.builder(font)
                .size(run.size * scale)
                .hint(false)
                .normalized_coords(run.coords.iter())
                .build();
        for glyph in &run.glyphs {
            let (px, py) = (glyph.x * scale, glyph.y * scale);
            let (ix, iy) = (px.floor(), py.floor());
            let Some(img) = Render::new(&[Source::Outline])
                .format(Format::Alpha)
                .offset(Vector::new(px - ix, py - iy))
                .render(&mut scaler, glyph.id as u16)
            else {
                continue;
            };
            let p = img.placement;
            let (ox, oy) = (ix as i32 + p.left, iy as i32 - p.top);
            for row in 0..p.height as i32 {
                let ty = oy + row;
                if !(0..h).contains(&ty) {
                    continue;
                }
                for col in 0..p.width as i32 {
                    let tx = ox + col;
                    if !(0..w).contains(&tx) {
                        continue;
                    }
                    let a = img.data[(row * p.width as i32 + col) as usize];
                    let d = &mut coverage[(ty * w + tx) as usize];
                    *d = d.saturating_add(a);
                }
            }
        }
    }
    let (paper, ink) = theme.colors();
    let mut rgba = Vec::with_capacity(coverage.len() * 4);
    for a in coverage {
        let a = a as u32;
        let mix = |p: u8, i: u8| ((p as u32 * (255 - a) + i as u32 * a + 127) / 255) as u8;
        rgba.extend_from_slice(&[mix(paper[0], ink[0]), mix(paper[1], ink[1]), mix(paper[2], ink[2]), 255]);
    }
    Raster {
        width: w as u32,
        height: h as u32,
        rgba,
    }
}

/// Adds `[x, y, w, h]` (page points) to the `w`×`h` coverage mask at `scale`: full inside, and
/// the covered fraction on a pixel an edge cuts through.
fn fill_rect(coverage: &mut [u8], w: i32, h: i32, [x, y, width, height]: [f32; 4], scale: f32) {
    let (x0, y0) = (x * scale, y * scale);
    let (x1, y1) = ((x + width) * scale, (y + height) * scale);
    // How much of pixel `p` (its span p..p+1) lies inside `lo..hi`.
    let overlap = |p: i32, lo: f32, hi: f32| (hi.min(p as f32 + 1.0) - lo.max(p as f32)).clamp(0.0, 1.0);
    let rows = (y0.floor() as i32).max(0)..(y1.ceil() as i32).min(h);
    let cols = (x0.floor() as i32).max(0)..(x1.ceil() as i32).min(w);
    for py in rows {
        let cy = overlap(py, y0, y1);
        for px in cols.clone() {
            let a = (cy * overlap(px, x0, x1) * 255.0).round() as u8;
            let d = &mut coverage[(py * w + px) as usize];
            *d = d.saturating_add(a);
        }
    }
}
