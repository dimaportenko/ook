//! Shrinking an image as its rows arrive (#197): a separable Catmull-Rom filter, as `image`'s
//! `resize` computes it (its weights, support and rounding), run across each row as it comes in
//! and down into the few output rows that row touches. It holds one input row and those few
//! output rows in floats, never the whole image, so a decoder that hands over rows (a PNG's) is
//! shrunk without the whole image ever being in memory, and one that hands over a whole, already
//! reduced image (a JPEG's) is shrunk without `image`'s float copy of it.
//!
//! ```text
//! row in ─ crop ─ premultiply (alpha) ─ across: Catmull-Rom to the output width ─┐
//!   ┌─────────────────────────────────────────────────────────────────────────────┘
//!   └ down: added into each open output row it weighs on ─ a row whose last input came ─ round,
//!                                                          unpremultiply ─ the Raster
//! ```

use std::collections::VecDeque;

use crate::Raster;

/// How the pixels of an input row are laid out: 8 bits a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Channels {
    Luma,
    LumaAlpha,
    Rgb,
    Rgba,
}

impl Channels {
    pub(crate) fn count(self) -> usize {
        match self {
            Channels::Luma => 1,
            Channels::LumaAlpha => 2,
            Channels::Rgb => 3,
            Channels::Rgba => 4,
        }
    }

    fn has_alpha(self) -> bool {
        matches!(self, Channels::LumaAlpha | Channels::Rgba)
    }
}

/// A part of an image in its pixels, `[x, y, width, height]`: whole pixels when it's cut from the
/// image at its own size, fractions when it's mapped onto a reduced decode.
pub(crate) type Rect = [f32; 4];

/// Catmull-Rom's reach, in input pixels at 1:1 (`image`'s `FilterType::CatmullRom`). The filter
/// was picked by eye on pg1661's cover at 2× and 3× (#104). Triangle also passes the tests by
/// design: they pin "filtered, not point-sampled", and the sharper pick is the eye's.
const SUPPORT: f32 = 2.0;

/// Catmull-Rom (B = 0, C = ½), as `image` writes it (`bc_cubic_spline`), so a shrink comes out
/// as `image`'s did to within float rounding.
fn catmull_rom(x: f32) -> f32 {
    let (b, c) = (0.0f32, 0.5f32);
    let a = x.abs();
    let k = if a < 1.0 {
        (12.0 - 9.0 * b - 6.0 * c) * a.powi(3) + (-18.0 + 12.0 * b + 6.0 * c) * a.powi(2) + (6.0 - 2.0 * b)
    } else if a < 2.0 {
        (-b - 6.0 * c) * a.powi(3)
            + (6.0 * b + 30.0 * c) * a.powi(2)
            + (-12.0 * b - 48.0 * c) * a
            + (8.0 * b + 24.0 * c)
    } else {
        0.0
    };
    k / 6.0
}

/// The input span `[first, end)` and normalised weights of each of `out` outputs taken from a
/// stretch `len` inputs long starting `start` into `count` inputs (both may be fractions: a crop
/// mapped onto a reduced decode), as `image`'s `horizontal_sample` and `vertical_sample` compute
/// them for a whole image (`start` 0, `len` `count`).
fn weights(start: f32, len: f32, count: u32, out: u32) -> Vec<(u32, Vec<f32>)> {
    let ratio = len / out as f32;
    let sratio = ratio.max(1.0);
    let support = SUPPORT * sratio;
    (0..out)
        .map(|o| {
            let centre = start + (o as f32 + 0.5) * ratio;
            let first = ((centre - support).floor() as i64).clamp(0, i64::from(count) - 1) as u32;
            let end = ((centre + support).ceil() as i64).clamp(i64::from(first) + 1, i64::from(count)) as u32;
            let centre = centre - 0.5;
            let mut ws: Vec<f32> = (first..end)
                .map(|i| catmull_rom((i as f32 - centre) / sratio))
                .collect();
            let sum: f32 = ws.iter().sum();
            for w in &mut ws {
                *w /= sum;
            }
            (first, ws)
        })
        .collect()
}

/// [`weights`] across a row, laid out flat for the inner loop: every output takes `taps` inputs
/// from its `first`, the ones past its own span weighted 0 (the row is padded to be read past its
/// end).
struct Across {
    first: Vec<u32>,
    taps: usize,
    weights: Vec<f32>,
}

impl Across {
    fn new(weights: Vec<(u32, Vec<f32>)>) -> Across {
        let taps = weights.iter().map(|(_, w)| w.len()).max().unwrap_or(1);
        let mut flat = Vec::with_capacity(weights.len() * taps);
        let mut first = Vec::with_capacity(weights.len());
        for (f, w) in weights {
            first.push(f);
            flat.extend_from_slice(&w);
            flat.resize(first.len() * taps, 0.0);
        }
        Across {
            first,
            taps,
            weights: flat,
        }
    }

    /// `row` (`L` channels a pixel, padded by `taps` pixels) filtered into `out`.
    fn filter<const L: usize>(&self, row: &[u8], out: &mut [f32]) {
        let (pixels, _) = row.as_chunks::<L>();
        let (outs, _) = out.as_chunks_mut::<L>();
        let weights = self.weights.chunks_exact(self.taps);
        for ((o, &first), ws) in outs.iter_mut().zip(&self.first).zip(weights) {
            let mut sum = [0f32; L];
            for (p, &w) in pixels[first as usize..][..self.taps].iter().zip(ws) {
                for c in 0..L {
                    sum[c] += f32::from(p[c]) * w;
                }
            }
            *o = sum;
        }
    }
}

/// An output row being summed: its index, its input rows' weights from `first`, the sum so far.
struct Open {
    row: u32,
    first: u32,
    weights: Vec<f32>,
    sum: Vec<f32>,
}

/// Shrinks the `crop` of an image to `out_width × out_height`, fed its rows from the top. Rows
/// above the crop are skipped; [`Shrink::wants`] says when no more are needed.
pub(crate) struct Shrink {
    channels: Channels,
    /// 3 or 4: the colour channels, and alpha if the image has it.
    lanes: usize,
    /// The whole pixels the crop touches, `[x, y, width, height]`.
    span: [u32; 4],
    /// The crop is whole pixels at the output's size: its rows are copied.
    copy: bool,
    out_width: u32,
    out_height: u32,
    across: Across,
    down: Vec<(u32, Vec<f32>)>,
    /// The next input row, counted from the image's top.
    next: u32,
    /// The next output row to open.
    opened: u32,
    open: VecDeque<Open>,
    /// Sums of finished rows, for reuse.
    spare: Vec<Vec<f32>>,
    /// The crop's part of one input row, in `lanes` channels, premultiplied.
    row: Vec<u8>,
    /// That row filtered across.
    filtered: Vec<f32>,
    rgba: Vec<u8>,
}

impl Shrink {
    /// `crop` of a `width × height` image (kept inside it), to an output at least 1×1.
    pub(crate) fn new(
        channels: Channels,
        (width, height): (u32, u32),
        crop: Rect,
        out_width: u32,
        out_height: u32,
    ) -> Shrink {
        let lanes = if channels.has_alpha() { 4 } else { 3 };
        let [x, y, w, h] = crop;
        let x0 = (x.floor().max(0.0) as u32).min(width - 1);
        let y0 = (y.floor().max(0.0) as u32).min(height - 1);
        let x1 = ((x + w).ceil() as u32).clamp(x0 + 1, width);
        let y1 = ((y + h).ceil() as u32).clamp(y0 + 1, height);
        let span = [x0, y0, x1 - x0, y1 - y0];
        let whole = [x, y, w, h].iter().all(|v| v.fract() == 0.0);
        let across = Across::new(weights(x - x0 as f32, w, span[2], out_width));
        // Padded so the last outputs' zero-weighted taps read zeros.
        let row = vec![0; (span[2] as usize + across.taps) * lanes];
        Shrink {
            channels,
            lanes,
            span,
            copy: whole && (span[2], span[3]) == (out_width, out_height),
            out_width,
            out_height,
            across,
            down: weights(y - y0 as f32, h, span[3], out_height),
            next: 0,
            opened: 0,
            open: VecDeque::new(),
            spare: Vec::new(),
            row,
            filtered: vec![0.0; out_width as usize * lanes],
            rgba: Vec::with_capacity(out_width as usize * out_height as usize * 4),
        }
    }

    /// Whether another input row is needed.
    pub(crate) fn wants(&self) -> bool {
        self.next < self.span[1] + self.span[3]
    }

    /// Takes the image's next row, `channels`-laid-out across its whole width.
    pub(crate) fn push(&mut self, pixels: &[u8]) {
        let [x, top, w, _] = self.span;
        let y = self.next;
        if !self.wants() {
            return;
        }
        self.next += 1;
        if y < top {
            return;
        }
        let y = y - top;
        let n = self.channels.count();
        let pixels = &pixels[x as usize * n..][..w as usize * n];
        if self.copy {
            // The crop's own size: copied, not filtered (a premultiply's rounding would lose a
            // faint pixel's colour).
            self.copy_row(pixels);
            return;
        }
        self.take_row(pixels);
        self.filter_across();
        // Open every output row that starts at or before this input row.
        while self.opened < self.out_height && self.down[self.opened as usize].0 <= y {
            let (first, weights) = std::mem::take(&mut self.down[self.opened as usize]);
            let mut sum = self.spare.pop().unwrap_or_default();
            sum.clear();
            sum.resize(self.filtered.len(), 0.0);
            self.open.push_back(Open {
                row: self.opened,
                first,
                weights,
                sum,
            });
            self.opened += 1;
        }
        for open in &mut self.open {
            if let Some(&w) = y.checked_sub(open.first).and_then(|i| open.weights.get(i as usize)) {
                for (s, &v) in open.sum.iter_mut().zip(&self.filtered) {
                    *s += v * w;
                }
            }
        }
        // Close the rows this input row was the last of, in order.
        while let Some(open) = self.open.front() {
            if open.first + open.weights.len() as u32 > y + 1 {
                break;
            }
            let open = self.open.pop_front().expect("just looked");
            debug_assert_eq!(open.row as usize * self.out_width as usize * 4, self.rgba.len());
            self.finish(&open.sum);
            self.spare.push(open.sum);
        }
    }

    /// A row at the crop's own size, straight to RGBA.
    fn copy_row(&mut self, pixels: &[u8]) {
        match self.channels {
            Channels::Luma => self.rgba.extend(pixels.iter().flat_map(|&l| [l, l, l, 255])),
            Channels::LumaAlpha => self
                .rgba
                .extend(pixels.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]])),
            Channels::Rgb => self
                .rgba
                .extend(pixels.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255])),
            Channels::Rgba => self.rgba.extend_from_slice(pixels),
        }
    }

    /// The crop's part of a row in `lanes` channels, premultiplied when it has alpha (rounded,
    /// as the decode before #197 did, so a transparent pixel's colour weighs nothing).
    fn take_row(&mut self, pixels: &[u8]) {
        let premultiply = |c: u8, a: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        let out = self.row.chunks_exact_mut(self.lanes);
        match self.channels {
            Channels::Luma => {
                for (o, &l) in out.zip(pixels) {
                    o.copy_from_slice(&[l, l, l]);
                }
            }
            Channels::LumaAlpha => {
                for (o, p) in out.zip(pixels.as_chunks::<2>().0) {
                    let l = premultiply(p[0], p[1]);
                    o.copy_from_slice(&[l, l, l, p[1]]);
                }
            }
            Channels::Rgb => self.row[..pixels.len()].copy_from_slice(pixels),
            Channels::Rgba => {
                for (o, p) in out.zip(pixels.as_chunks::<4>().0) {
                    o.copy_from_slice(&[
                        premultiply(p[0], p[3]),
                        premultiply(p[1], p[3]),
                        premultiply(p[2], p[3]),
                        p[3],
                    ]);
                }
            }
        }
    }

    fn filter_across(&mut self) {
        match self.lanes {
            3 => self.across.filter::<3>(&self.row, &mut self.filtered),
            _ => self.across.filter::<4>(&self.row, &mut self.filtered),
        }
    }

    /// An output row's sums, rounded to RGBA8 straight alpha.
    fn finish(&mut self, sum: &[f32]) {
        let round = |v: f32| v.clamp(0.0, 255.0).round() as u8;
        for p in sum.chunks_exact(self.lanes) {
            if self.lanes == 3 {
                self.rgba
                    .extend_from_slice(&[round(p[0]), round(p[1]), round(p[2]), 255]);
                continue;
            }
            let a = round(p[3]);
            // Rounded to nearest; a filter's overshoot can leave a colour above its alpha. A
            // fully transparent pixel (a == 0) has no colour: black.
            let unpremultiply = |c: f32| {
                (u16::from(round(c)) * 255 + u16::from(a) / 2)
                    .checked_div(u16::from(a))
                    .map_or(0, |v| v.min(255) as u8)
            };
            self.rgba
                .extend_from_slice(&[unpremultiply(p[0]), unpremultiply(p[1]), unpremultiply(p[2]), a]);
        }
    }

    /// The shrunk image, once every row it wants has been pushed.
    pub(crate) fn finish_raster(self) -> Raster {
        debug_assert!(!self.wants() && self.open.is_empty());
        Raster {
            width: self.out_width,
            height: self.out_height,
            rgba: self.rgba,
        }
    }
}

/// The `crop` of a whole `width × height` image in `channels`, shrunk to `out_width × out_height`;
/// copied as it is when that's the crop's own size.
pub(crate) fn shrink_whole(
    pixels: &[u8],
    (width, height): (u32, u32),
    channels: Channels,
    crop: Rect,
    out_width: u32,
    out_height: u32,
) -> Raster {
    let stride = width as usize * channels.count();
    let mut shrink = Shrink::new(channels, (width, height), crop, out_width, out_height);
    for row in pixels.chunks_exact(stride) {
        if !shrink.wants() {
            break;
        }
        shrink.push(row);
    }
    shrink.finish_raster()
}
