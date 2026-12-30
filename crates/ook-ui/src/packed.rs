//! A page's raster, packed (#233). On iOS Rune keeps a mounted page only as a texture
//! (`Pixels::set_gpu_only`), and drops the texture on a memory warning and when the app goes to
//! the background. The page's packed raster is what fills it again, inside the frame that draws
//! it: a page is mostly runs of its paper, so it packs to about a tenth, and unpacks in a
//! fraction of the time the worker takes to draw it.

use ook_layout::Raster;
use rune::Pixels;

/// Set on a chunk's count when the chunk is a run: that many pixels of the one colour after it.
/// Without it, the count's pixels follow, each its own colour.
const RUN: u16 = 0x8000;
/// The most pixels a chunk holds.
const LONGEST: usize = 0x7fff;
/// The fewest equal pixels worth a run of their own.
const SHORTEST_RUN: usize = 4;

/// An opaque raster, lossless: chunks of a little-endian count and RGB colours ([`RUN`]).
pub(crate) struct PackedPage {
    chunks: Box<[u8]>,
    /// The raster's length in bytes.
    len: usize,
}

impl PackedPage {
    /// `raster`, which is opaque, as every page is ([`Raster`]).
    pub(crate) fn of(raster: &Raster) -> PackedPage {
        let (pixels, _) = raster.rgba.as_chunks::<4>();
        debug_assert!(pixels.iter().all(|p| p[3] == 255), "a page is opaque");
        let mut chunks = Vec::with_capacity(raster.rgba.len() / 8);
        // The pixels from `loose` to `at` are in no run.
        let (mut loose, mut at) = (0, 0);
        while let Some(next) = pixels[at..].first_chunk::<SHORTEST_RUN>() {
            if !all_are(next, next[0]) {
                at += 1;
                continue;
            }
            let run = run_at(&pixels[at..]);
            push_loose(&mut chunks, &pixels[loose..at]);
            chunks.extend_from_slice(&(RUN | run as u16).to_le_bytes());
            chunks.extend_from_slice(&next[0][..3]);
            at += run;
            loose = at;
        }
        push_loose(&mut chunks, &pixels[loose..]);
        PackedPage {
            chunks: chunks.into_boxed_slice(),
            len: raster.rgba.len(),
        }
    }

    /// The raster's bytes, as they were.
    pub(crate) fn unpack(&self) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(self.len);
        let mut rest = &self.chunks[..];
        while let Some((&count, after)) = rest.split_first_chunk::<2>() {
            let count = u16::from_le_bytes(count);
            let pixels = usize::from(count & !RUN);
            let from = rgba.len();
            let colours = if count & RUN != 0 { 1 } else { pixels };
            let (colours, after) = after.split_at(colours * 3);
            rgba.resize(from + pixels * 4, 255);
            let (into, _) = rgba[from..].as_chunks_mut::<4>();
            if let &[r, g, b] = colours {
                into.fill([r, g, b, 255]);
            } else {
                for (into, colour) in into.iter_mut().zip(colours.as_chunks::<3>().0) {
                    into[..3].copy_from_slice(colour);
                }
            }
            rest = after;
        }
        rgba
    }
}

/// Whether every pixel is `colour`, without a branch per pixel: packing is on the way of every page.
fn all_are(pixels: &[[u8; 4]], colour: [u8; 4]) -> bool {
    let colour = u32::from_ne_bytes(colour);
    pixels.iter().fold(0, |d, &p| d | (u32::from_ne_bytes(p) ^ colour)) == 0
}

/// How many of the first pixels are the first one's colour, up to [`LONGEST`].
fn run_at(pixels: &[[u8; 4]]) -> usize {
    let pixels = &pixels[..pixels.len().min(LONGEST)];
    let colour = pixels[0];
    let (wides, _) = pixels.as_chunks::<32>();
    let same = wides.iter().take_while(|w| all_are(&w[..], colour)).count() * 32;
    same + pixels[same..].iter().take_while(|&&p| p == colour).count()
}

fn push_loose(chunks: &mut Vec<u8>, pixels: &[[u8; 4]]) {
    for pixels in pixels.chunks(LONGEST) {
        chunks.extend_from_slice(&(pixels.len() as u16).to_le_bytes());
        let from = chunks.len();
        chunks.resize(from + pixels.len() * 3, 0);
        for (into, p) in chunks[from..].as_chunks_mut::<3>().0.iter_mut().zip(pixels) {
            into.copy_from_slice(&p[..3]);
        }
    }
}

/// Shows `raster` in `pixels`. With its `packed` copy, `pixels` give their bytes up once they're a
/// texture, and whenever Rune wants them again (it drops the textures on a memory warning and in
/// the background) they're unpacked at once, on the UI thread: the frame that asks draws the page,
/// where a raster from the worker would leave it blank until it came.
pub(crate) fn show(pixels: &Pixels, raster: Raster, packed: Option<PackedPage>) {
    let Raster { width, height, rgba } = raster;
    let Some(packed) = packed else {
        return pixels.set(width, height, rgba);
    };
    // Replaces the callback of the raster shown before (another theme's), which goes with it.
    pixels.on_reload(move |pixels| pixels.set_gpu_only(width, height, packed.unpack()));
    pixels.set_gpu_only(width, height, rgba);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs and loose pixels of every length around the format's limits come back as they were.
    #[test]
    fn unpacks_to_the_same_raster() {
        let lengths = [
            1,
            2,
            3,
            4,
            15,
            16,
            17,
            33,
            LONGEST - 1,
            LONGEST,
            LONGEST + 1,
            2 * LONGEST + 5,
        ];
        let mut rgba = Vec::new();
        for (k, &len) in lengths.iter().enumerate() {
            rgba.extend([k as u8, 7, 9, 255].repeat(len));
            // No two neighbours alike.
            rgba.extend((0..len).flat_map(|i| [i as u8, (i >> 8) as u8, 200, 255]));
        }
        let raster = Raster {
            width: rgba.len() as u32 / 4,
            height: 1,
            rgba,
        };
        assert!(PackedPage::of(&raster).unpack() == raster.rgba);
        let empty = Raster {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        assert!(PackedPage::of(&empty).unpack().is_empty());
    }
}
