//! Rasterizing a [`Page`] to RGBA through swash, on the CPU (ADR-0001). The UI only wraps the
//! bytes in `rune::Pixels`, so pages are golden-testable without a GPU or Rune.
//!
//! A page's images are decoded here (#182), on the thread that draws the page (the book view's
//! worker), at the size they're drawn in device pixels, each time the page is drawn: no decoded
//! image is kept. Each decode runs under its own `catch_unwind`, so an image that can't be read,
//! or that panics its decoder, leaves its box empty with a warning and the page draws.

use std::panic::{AssertUnwindSafe, catch_unwind};

use ook_core::Theme;
use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Angle, Format, Transform, Vector};

use crate::ResourceResolver;
use crate::image::{ImageBox, decode_image, media_type_of};
use crate::page::{ImageSource, Page, PageImage};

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

/// `page` at `scale` device pixels per point, its text in `theme`'s colours on its paper, and its
/// images from `resources` over it, each fitted to its box, aspect kept.
pub fn raster(
    page: &Page,
    scale: f32,
    theme: Theme,
    cx: &mut RasterContext,
    resources: &dyn ResourceResolver,
) -> Raster {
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
        let px_size = run.size * scale;
        let mut scaler =
            cx.0.builder(font)
                .size(px_size)
                .hint(false)
                .normalized_coords(run.coords.iter())
                .build();
        // Parley's synthesis (#183): faux bold thickens each stroke by an em/24 in all (as
        // FreeType's `FT_GlyphSlot_Embolden`), faux italic slants the outline by its angle.
        let embolden = if run.embolden { px_size / 48.0 } else { 0.0 };
        let skew = run
            .skew
            .map(|deg| Transform::skew(Angle::from_degrees(deg), Angle::ZERO));
        for glyph in &run.glyphs {
            let (px, py) = (glyph.x * scale, glyph.y * scale);
            let (ix, iy) = (px.floor(), py.floor());
            let Some(img) = Render::new(&[Source::Outline])
                .format(Format::Alpha)
                .embolden(embolden)
                .transform(skew)
                .offset(Vector::new(px - ix, py - iy))
                .render(&mut scaler, glyph.id as u16)
            else {
                continue;
            };
            let p = img.placement;
            let (ox, oy) = (ix as i32 + p.left, iy as i32 - p.top);
            let pw = p.width as i32;
            // The glyph's columns and rows that land on the page, clipped once rather than
            // checked per pixel (#314).
            let (c0, c1) = ((-ox).clamp(0, pw), (w - ox).clamp(0, pw));
            let (r0, r1) = ((-oy).clamp(0, p.height as i32), (h - oy).clamp(0, p.height as i32));
            if c0 >= c1 {
                continue;
            }
            for row in r0..r1 {
                let src = &img.data[(row * pw + c0) as usize..(row * pw + c1) as usize];
                let at = ((oy + row) * w + ox + c0) as usize;
                for (d, &a) in coverage[at..at + src.len()].iter_mut().zip(src) {
                    *d = d.saturating_add(a);
                }
            }
        }
    }
    let (paper, ink) = theme.colors();
    // One colour per coverage value, mixed once, and the page written in place rather than
    // pushed a pixel at a time (#314: the per-pixel loops' speed varied between two dev builds of
    // the same source, by ~9 CPU-s over `ook-ui`'s tests; this halves the function's own time).
    let mix = |a: u32, p: u8, i: u8| ((p as u32 * (255 - a) + i as u32 * a + 127) / 255) as u8;
    let colours: [[u8; 4]; 256] = std::array::from_fn(|a| {
        let a = a as u32;
        [
            mix(a, paper[0], ink[0]),
            mix(a, paper[1], ink[1]),
            mix(a, paper[2], ink[2]),
            255,
        ]
    });
    let mut rgba = vec![0u8; coverage.len() * 4];
    for (px, &a) in rgba.chunks_exact_mut(4).zip(&coverage) {
        px.copy_from_slice(&colours[a as usize]);
    }
    let mut out = Raster {
        width: w as u32,
        height: h as u32,
        rgba,
    };
    for image in &page.images {
        if let Some(decoded) = decode(image, scale, resources) {
            composite(&mut out, &decoded, image.rect.map(|v| v * scale));
        }
    }
    out
}

/// `image` decoded to its box at `scale`, or `None` (with a warning) when it can't be: no file,
/// a decoder error, or a decoder panic, caught here so it costs only this image (#182, story 26).
fn decode(image: &PageImage, scale: f32, resources: &dyn ResourceResolver) -> Option<Raster> {
    let [_, _, w, h] = image.rect.map(|v| v * scale);
    let target = ImageBox::new(w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    let decoded = catch_unwind(AssertUnwindSafe(|| match &image.source {
        ImageSource::Href(href) => resources
            .resource(href)
            .map(|bytes| decode_image(&bytes, media_type_of(href), target)),
        ImageSource::Svg(bytes) => Some(decode_image(bytes, Some("image/svg+xml"), target)),
    }));
    let what = &image.source;
    match decoded {
        Ok(Some(Ok(raster))) => Some(raster),
        Ok(Some(Err(e))) => {
            log::warn!("image {what:?}: {e}: its box is left empty");
            None
        }
        Ok(None) => {
            log::warn!("image {what:?} is missing: its box is left empty");
            None
        }
        Err(_) => {
            log::warn!("image {what:?} panicked its decoder: its box is left empty");
            None
        }
    }
}

/// Draws `image` over `page`, fitted to the box `[x, y, w, h]` (device pixels), aspect kept and
/// centred in it, blended by its alpha, sampled bilinearly: a decoded raster is no larger than its
/// box, so it's only ever grown, when it's smaller than the box.
fn composite(page: &mut Raster, image: &Raster, [x, y, w, h]: [f32; 4]) {
    let (iw, ih) = (image.width as f32, image.height as f32);
    if iw == 0.0 || ih == 0.0 {
        return;
    }
    let s = (w / iw).min(h / ih);
    let (dw, dh) = (iw * s, ih * s);
    // On whole pixels, so an image drawn at its own size is copied pixel for pixel.
    let (x0, y0) = ((x + (w - dw) / 2.0).round(), (y + (h - dh) / 2.0).round());
    let cols = (x0.max(0.0) as u32)..((x0 + dw).round().max(0.0) as u32).min(page.width);
    let rows = (y0.max(0.0) as u32)..((y0 + dh).round().max(0.0) as u32).min(page.height);
    let at = |px: i64, py: i64| {
        let (px, py) = (
            px.clamp(0, image.width as i64 - 1),
            py.clamp(0, image.height as i64 - 1),
        );
        let i = ((py as u32 * image.width + px as u32) * 4) as usize;
        &image.rgba[i..i + 4]
    };
    for py in rows {
        let v = (py as f32 + 0.5 - y0) / s - 0.5;
        let (vy, fy) = (v.floor(), v - v.floor());
        for px in cols.clone() {
            let u = (px as f32 + 0.5 - x0) / s - 0.5;
            let (ux, fx) = (u.floor(), u - u.floor());
            let (ux, vy) = (ux as i64, vy as i64);
            let corners = [
                (at(ux, vy), (1.0 - fx) * (1.0 - fy)),
                (at(ux + 1, vy), fx * (1.0 - fy)),
                (at(ux, vy + 1), (1.0 - fx) * fy),
                (at(ux + 1, vy + 1), fx * fy),
            ];
            // Premultiplied while sampled, so a transparent pixel's colour doesn't bleed.
            let mut sample = [0.0f32; 4];
            for (p, k) in corners {
                let a = p[3] as f32 / 255.0 * k;
                for (s, &c) in sample.iter_mut().zip(&p[..3]) {
                    *s += c as f32 * a;
                }
                sample[3] += a;
            }
            let a = sample[3].clamp(0.0, 1.0);
            let d = ((py * page.width + px) * 4) as usize;
            for (out, colour) in page.rgba[d..d + 3].iter_mut().zip(sample) {
                *out = (colour + *out as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
            }
        }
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
