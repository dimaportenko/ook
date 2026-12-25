//! Decoding an image to the size it's drawn (#104): library covers and book images.
//!
//! ```text
//! bytes ─ sniff ─┬ JPEG ─ zune-jpeg at the fewest eighths that cover the box ─ EXIF turn ─┐
//!                ├ PNG ─ png, a row at a time ───────────────────────────────────────────┤
//!                ├ GIF (first frame), WebP, interlaced PNG ─ image, whole ─────────────────┤
//!                │      crop to the box's shape (a fill) ─ shrink to fit, never grow ─────┘
//!                └ SVG ─ usvg ─ resvg at the size that fits the box
//!       ─ Raster: straight-alpha sRGB RGBA8, no larger than the box, aspect kept
//! ```
//!
//! **Memory (#197).** A decode holds about what it draws, not the image: a JPEG comes out of its
//! reduced IDCT at the fewest eighths of its size that still cover the box, or whole when that's
//! under twice the box a side (at most twice the box a side either way, unless even an eighth is
//! bigger), a PNG's rows are shrunk as they come
//! (`shrink.rs`), and nothing makes a float copy of the image. A cover kept at import is the
//! book's own (up to 1663×2560); each decode of one used to allocate ~26 MB in large blocks on
//! the iPhone (#186), which the allocator kept dirty after they were freed. Still held whole while
//! decoding, bounded by [`MAX_ALLOC`]: a progressive JPEG's coefficients (any decoder keeps them),
//! an interlaced PNG, a GIF and a WebP.

use std::io::Cursor;
use std::sync::Arc;

use image::metadata::Orientation;
use image::{DynamicImage, ImageBuffer, ImageDecoder, ImageFormat, ImageReader};
use resvg::{tiny_skia, usvg};
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::{JpegDecoder, JpegScale};

use crate::Raster;
use crate::shrink::{Channels, Rect, Shrink, shrink_whole};

/// The box an image is drawn in, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageBox {
    pub width: u32,
    pub height: u32,
}

impl ImageBox {
    pub const fn new(width: u32, height: u32) -> ImageBox {
        ImageBox { width, height }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("not a JPEG, PNG, GIF, WebP or SVG image")]
    Unsupported,
    #[error("the image can't be read: {0}")]
    Corrupt(String),
    #[error("the box to draw the image in is empty")]
    EmptyBox,
    #[error("the image is too large to decode")]
    TooLarge,
}

/// The largest side decoded or drawn, in pixels. A cover comes from an untrusted EPUB: the
/// corpus's biggest is 1400×2100, and an 8192² RGBA raster is already [`MAX_ALLOC`].
const MAX_SIDE: u32 = 8192;
/// The most a raster decode may allocate.
const MAX_ALLOC: u64 = 256 << 20;

/// `bytes` decoded to fit `target`, aspect kept: a raster image is shrunk to fit and never
/// grown, an SVG is drawn at the size that fits. The format comes from the bytes; `media_type`
/// is needed only to tell an SVG whose start doesn't say so. Gzipped SVG (`.svgz`) is refused:
/// usvg reads it only with its `svgz` feature, which Rune leaves off, and EPUB doesn't list it. Formats other than JPEG, PNG, GIF,
/// WebP and SVG are refused.
pub fn decode_image(bytes: &[u8], media_type: Option<&str>, target: ImageBox) -> Result<Raster, ImageError> {
    decode(bytes, media_type, target, Fit::Within)
}

/// `bytes` decoded to fill `target`, as a library cover fills its cell (#110): cropped centred to
/// the box's shape and scaled to it, so it's drawn one pixel to one device pixel, when that crop
/// takes at most [`MAX_CROP`] of the image's width or height. A cover of another shape (a
/// landscape plate, a square one) would lose its title to the crop: it's fitted whole inside the
/// box instead, as [`decode_image`] does. A raster image smaller than the box is never grown. The
/// formats and refusals are [`decode_image`]'s.
pub fn decode_image_filling(bytes: &[u8], media_type: Option<&str>, target: ImageBox) -> Result<Raster, ImageError> {
    decode(bytes, media_type, target, Fit::Fill)
}

/// How an image meets its box.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fit {
    /// All of it inside the box.
    Within,
    /// Covering the box, cropped centred to it, if that crop is small enough; else within it.
    Fill,
}

/// The most of a cover's width or height a fill crops (#110, by eye over the corpus): the
/// Standard Ebooks and most Gutenberg covers (1.4 to 1.6 high a wide, against the cell's 1.5) lose
/// a sliver; Gutenberg's 4:3 Oz loses 11 %; Huckleberry Finn (1.11) or a landscape plate would
/// lose a quarter or more, so they're fitted whole instead.
pub const MAX_CROP: f32 = 0.15;

/// The trailer that makes an image panic the decoder, in test builds only (the `testing`
/// feature): a book image's decode runs under its own `catch_unwind` (#182), and this is how a
/// test shows one panicking decode leaves its box empty and the book reading. The image's header
/// still reads, so it has a size and a box.
#[cfg(feature = "testing")]
pub const PANICS_THE_DECODER: &[u8] = b"ook-test: this image panics the decoder";

fn decode(bytes: &[u8], media_type: Option<&str>, target: ImageBox, fit: Fit) -> Result<Raster, ImageError> {
    #[cfg(feature = "testing")]
    if bytes.ends_with(PANICS_THE_DECODER) {
        panic!("a test fault: an image that panics the decoder");
    }
    if target.width == 0 || target.height == 0 {
        return Err(ImageError::EmptyBox);
    }
    // Bounds an SVG, which is drawn to fill the box whatever its own size.
    let target = ImageBox::new(target.width.min(MAX_SIDE), target.height.min(MAX_SIDE));
    match image::guess_format(bytes) {
        Ok(format @ (ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP)) => {
            decode_raster(bytes, format, target, fit)
        }
        _ if media_type.is_some_and(is_svg_type) || looks_like_svg(bytes) => decode_svg(bytes, target, fit),
        _ => Err(ImageError::Unsupported),
    }
}

fn decode_raster(bytes: &[u8], format: ImageFormat, target: ImageBox, fit: Fit) -> Result<Raster, ImageError> {
    match format {
        ImageFormat::Jpeg => decode_jpeg(bytes, target, fit),
        ImageFormat::Png => decode_png(bytes, target, fit),
        _ => decode_whole(bytes, format, target, fit),
    }
}

/// What a decode makes of an upright `width × height` image: the part of it drawn and the size
/// it's drawn at.
struct Plan {
    /// The part drawn, in whole pixels: the crop that fills the box, or all of it.
    part: [u32; 4],
    /// The size it's drawn at: the part's own size when that fits the box (never grown).
    out: (u32, u32),
}

impl Plan {
    fn new(width: u32, height: u32, target: ImageBox, fit: Fit) -> Plan {
        // Cropped to the box's shape first, so the shrink below fills the box.
        let crop = match fit {
            Fit::Fill => centred_crop(width as f32, height as f32, target),
            Fit::Within => None,
        };
        let part = part_of(crop, width, height);
        let [_, _, w, h] = part;
        let scale = fit_scale(w as f32, h as f32, target);
        // Shrunk to fit, never grown: growing a raster only blurs it.
        let out = if scale < 1.0 {
            // A crop has the box's shape to within a unit, so it's shrunk to the box exactly:
            // rounding each side on its own left it a pixel short (#126's review).
            match crop {
                Some(_) => (target.width, target.height),
                None => scaled(w as f32, h as f32, scale),
            }
        } else {
            (w, h)
        };
        Plan { part, out }
    }

    /// The part drawn, in the pixels of the image decoded at `scale` of its size, whose picture
    /// starts `origin` pixels in: the same part of the picture, so a reduced decode is sampled
    /// where the whole one would be.
    fn part_at(&self, scale: f32, (ox, oy): (f32, f32)) -> Rect {
        let [x, y, w, h] = self.part.map(|v| v as f32 * scale);
        [x + ox, y + oy, w, h]
    }

    /// `image`, decoded at `scale` of its size with its picture `origin` pixels in, shrunk to its
    /// drawn size.
    fn shrink(&self, image: DynamicImage, scale: f32, origin: (f32, f32)) -> Raster {
        let image = match image {
            image @ (DynamicImage::ImageLuma8(_)
            | DynamicImage::ImageLumaA8(_)
            | DynamicImage::ImageRgb8(_)
            | DynamicImage::ImageRgba8(_)) => image,
            // 16-bit and float images (a 16-bit PNG): 8 bits a channel first.
            image => DynamicImage::ImageRgba8(image.into_rgba8()),
        };
        let channels = match image {
            DynamicImage::ImageLuma8(_) => Channels::Luma,
            DynamicImage::ImageLumaA8(_) => Channels::LumaAlpha,
            DynamicImage::ImageRgb8(_) => Channels::Rgb,
            _ => Channels::Rgba,
        };
        let (w, h) = self.out;
        let size = (image.width(), image.height());
        shrink_whole(image.as_bytes(), size, channels, self.part_at(scale, origin), w, h)
    }
}

/// `crop` of a `width × height` image (`None` for all of it) in whole pixels, kept inside it, as
/// `crop_imm` cut it before #197.
fn part_of(crop: Option<[f32; 4]>, width: u32, height: u32) -> [u32; 4] {
    let Some([x, y, w, h]) = crop else {
        return [0, 0, width, height];
    };
    let whole = |v: f32| (v.round() as u32).max(1);
    let x = (x.round() as u32).min(width - 1);
    let y = (y.round() as u32).min(height - 1);
    [x, y, whole(w).min(width - x), whole(h).min(height - y)]
}

/// The pixels a decode may hold in all: `width × height` at `bytes` a pixel. A header with no
/// pixels is corrupt (the decoders refuse one too; this keeps the shrink from seeing it).
fn check_alloc(width: u32, height: u32, bytes: u64) -> Result<(), ImageError> {
    if width == 0 || height == 0 {
        return Err(ImageError::Corrupt("the image has no pixels".into()));
    }
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) * bytes > MAX_ALLOC {
        return Err(ImageError::TooLarge);
    }
    Ok(())
}

/// A JPEG decoded at the fewest eighths of its size, up to a half, that still cover its drawn
/// size (zune's reduced IDCT, #197), then shrunk the rest of the way. A cover kept at import is
/// the book's own (up to 1663×2560): at the iPhone's 505×759 it decodes at 3/8, a seventh of its
/// pixels.
/// A progressive JPEG keeps its whole image's coefficients while decoding (its scans refine them
/// all), so only a baseline JPEG's peak is bounded by the drawn size: 233 of the corpus's 234
/// JPEGs are baseline.
fn decode_jpeg(bytes: &[u8], target: ImageBox, fit: Fit) -> Result<Raster, ImageError> {
    let corrupt = |e: zune_jpeg::errors::DecodeErrors| ImageError::Corrupt(e.to_string());
    // As `image` reads a JPEG: lenient, the sides checked here.
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX);
    let mut header = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    header.decode_headers().map_err(corrupt)?;
    let (width, height) = header.dimensions().ok_or(ImageError::Corrupt("no size".into()))?;
    let (width, height) = (width as u32, height as u32);
    // As `image` decodes: grey, grey and alpha, and colour with or without alpha as they are; any
    // other (CMYK, YCCK) to colour.
    let colour = match header.input_colorspace() {
        Some(c @ (ColorSpace::Luma | ColorSpace::LumaA | ColorSpace::RGB | ColorSpace::RGBA)) => c,
        _ => ColorSpace::RGB,
    };
    let orientation = header
        .exif()
        .and_then(|exif| Orientation::from_exif_chunk(exif))
        .unwrap_or(Orientation::NoTransforms);
    let turned = matches!(
        orientation,
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    );
    check_alloc(width, height, colour.num_components() as u64)?;
    // Turned before the fit: a quarter turn swaps width and height.
    let plan = match turned {
        true => Plan::new(height, width, target, fit),
        false => Plan::new(width, height, target, fit),
    };
    // The fewest eighths that still cover the drawn size on both sides, down to an eighth. Past a
    // half the image is decoded whole: it's then under twice the box a side anyway, and zune's
    // 5/8 to 7/8 IDCTs are slower than its whole decode (on pgimg-1342's 1482×2304 cover, 9.6 to
    // 15.3 ms against 5.5; an eighth to a half, 3.7 to 6.1).
    let eighths = |out: u32, part: u32| (8 * out).div_ceil(part.max(1));
    // A lossless JPEG has no DCT to reduce: zune refuses to scale one, so it's decoded whole.
    let lossless = header.info().is_some_and(|info| info.sof.is_lossless());
    let scale = match eighths(plan.out.0, plan.part[2]).max(eighths(plan.out.1, plan.part[3])) {
        _ if lossless => None,
        0 | 1 => Some(JpegScale::Eighth),
        2 => Some(JpegScale::Quarter),
        3 => Some(JpegScale::ThreeEighths),
        4 => Some(JpegScale::Half),
        _ => None,
    };
    let options = options.jpeg_set_out_colorspace(colour).jpeg_set_scale(scale);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = decoder.decode().map_err(corrupt)?;
    let (w, h) = decoder.output_dimensions().unwrap_or_default();
    let (w, h) = (w as u32, h as u32);
    // The decoder keeps its reduced planes for a retry: let them go before the shrink.
    drop(decoder);
    let short = || ImageError::Corrupt("the decoded image is short".into());
    let mut image = match colour {
        ColorSpace::Luma => ImageBuffer::from_raw(w, h, pixels).map(DynamicImage::ImageLuma8),
        ColorSpace::LumaA => ImageBuffer::from_raw(w, h, pixels).map(DynamicImage::ImageLumaA8),
        ColorSpace::RGBA => ImageBuffer::from_raw(w, h, pixels).map(DynamicImage::ImageRgba8),
        _ => ImageBuffer::from_raw(w, h, pixels).map(DynamicImage::ImageRgb8),
    }
    .ok_or_else(short)?;
    let scale = scale.map_or(1.0, |s| s.numerator() as f32 / s.denominator() as f32);
    // A reduced decode is rounded up to whole pixels: its last column and row hold less than a
    // pixel of picture, `ex` and `ey` short. Turned so they come first, the picture starts that
    // far in (#197's review: orientation 3 on a 1801×1203 JPEG sampled up to a pixel off).
    let (ex, ey) = (w as f32 - width as f32 * scale, h as f32 - height as f32 * scale);
    let origin = match orientation {
        Orientation::NoTransforms | Orientation::Rotate90FlipH => (0.0, 0.0),
        Orientation::FlipHorizontal => (ex, 0.0),
        Orientation::Rotate180 => (ex, ey),
        Orientation::FlipVertical => (0.0, ey),
        Orientation::Rotate90 => (ey, 0.0),
        Orientation::Rotate270FlipH => (ey, ex),
        Orientation::Rotate270 => (0.0, ex),
    };
    // A phone or scanner's sideways pixels turned upright (#119), at the reduced size.
    image.apply_orientation(orientation);
    Ok(plan.shrink(image, scale, origin))
}

/// A PNG read a row at a time and shrunk as the rows come (#197), so the whole image is never
/// held. An interlaced PNG's rows come in seven passes, out of order: it's decoded whole.
fn decode_png(bytes: &[u8], target: ImageBox, fit: Fit) -> Result<Raster, ImageError> {
    let corrupt = |e: png::DecodingError| ImageError::Corrupt(e.to_string());
    let limits = png::Limits {
        bytes: MAX_ALLOC as usize,
    };
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(bytes), limits);
    // 8 bits a channel, a palette and a grey's transparency expanded: as `image` reads it.
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(corrupt)?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    let (colour, _) = reader.output_color_type();
    // The limit is on the whole image at its own depth, as `image` would have held it (#117), so
    // what's refused doesn't depend on how it's read.
    let depth = if info.bit_depth == png::BitDepth::Sixteen { 2 } else { 1 };
    check_alloc(width, height, colour.samples() as u64 * depth)?;
    if info.interlaced {
        return decode_whole(bytes, ImageFormat::Png, target, fit);
    }
    let channels = match colour {
        png::ColorType::Grayscale => Channels::Luma,
        png::ColorType::GrayscaleAlpha => Channels::LumaAlpha,
        png::ColorType::Rgb => Channels::Rgb,
        png::ColorType::Rgba => Channels::Rgba,
        // Unreachable: the transformations expand a palette.
        png::ColorType::Indexed => return Err(ImageError::Corrupt("an unexpanded palette".into())),
    };
    let plan = Plan::new(width, height, target, fit);
    let (w, h) = plan.out;
    let mut shrink = Shrink::new(channels, (width, height), plan.part_at(1.0, (0.0, 0.0)), w, h);
    while shrink.wants() {
        match reader.next_row().map_err(corrupt)? {
            Some(row) => shrink.push(row.data()),
            None => return Err(ImageError::Corrupt("the image data ends early".into())),
        }
    }
    Ok(shrink.finish_raster())
}

/// A GIF's first frame, a WebP or an interlaced PNG, decoded whole by `image` and then shrunk.
fn decode_whole(bytes: &[u8], format: ImageFormat, target: ImageBox, fit: Fit) -> Result<Raster, ImageError> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    // `Limits` is non-exhaustive: set its fields on the default. Checked against the header,
    // before any pixel is allocated or inflated.
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let image = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => ImageError::TooLarge,
        e => ImageError::Corrupt(e.to_string()),
    })?;
    Ok(Plan::new(image.width(), image.height(), target, fit).shrink(image, 1.0, (0.0, 0.0)))
}

/// How usvg reads a book's SVG, which is untrusted: an `href` that isn't a `data:` URL names
/// nothing. usvg's default opens it as a path on the device. `data:` images still resolve (only
/// SVG ones are painted: no `raster-images`), and an SVG among them opens nothing either (usvg
/// parses it with these options, one level down).
///
/// `nested` is how many SVGs may still be inside one another as `data:` images (#427): usvg reads
/// one while it converts the one around it, however many there are.
fn svg_options(nested: usize) -> usvg::Options<'static> {
    let other = usvg::ImageHrefResolver::default_data_resolver();
    usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(move |mime, data: Arc<Vec<u8>>, options| {
                // What usvg's own resolver would read as an SVG.
                let svg = mime == "image/svg+xml" || (mime == "text/plain" && image::guess_format(&data).is_err());
                if !svg {
                    return other(mime, data, options);
                }
                let tree = svg_tree(&data, nested.checked_sub(1)?);
                tree.map(usvg::ImageKind::SVG)
                    .inspect_err(|e| log::warn!("an SVG inside an SVG can't be read: {e}"))
                    .ok()
            }),
        },
        ..usvg::Options::default()
    }
}

/// A book's SVG as usvg reads it: every parse of one comes through here. One that nests too deeply
/// is refused (#427, [`svg_depth`](crate::svg_depth)) before usvg, which recurses into it, sees it.
fn svg_tree(bytes: &[u8], nested: usize) -> Result<usvg::Tree, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, options).map_err(|e| e.to_string())?;
    if crate::svg_depth::too_deep(&doc) {
        return Err("its elements or references nest too deeply".into());
    }
    usvg::Tree::from_xmltree(&doc, &svg_options(nested)).map_err(|e| e.to_string())
}

/// The SVGs a book's SVG may hold inside one another as `data:` images: one.
const NESTED_SVGS: usize = 1;

fn decode_svg(bytes: &[u8], target: ImageBox, fit: Fit) -> Result<Raster, ImageError> {
    let tree = svg_tree(bytes, NESTED_SVGS).map_err(ImageError::Corrupt)?;
    let size = tree.size();
    let (width, height, transform) = match fit {
        Fit::Within => {
            let scale = fit_scale(size.width(), size.height(), target);
            let (width, height) = scaled(size.width(), size.height(), scale);
            let transform =
                tiny_skia::Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
            (width, height, transform)
        }
        // The crop's part of the drawing, drawn to the box exactly; or, when the crop would take
        // too much, the whole drawing fitted.
        Fit::Fill => match centred_crop(size.width(), size.height(), target) {
            Some([x, y, w, h]) => {
                let (sx, sy) = (target.width as f32 / w, target.height as f32 / h);
                let transform = tiny_skia::Transform::from_row(sx, 0.0, 0.0, sy, -x * sx, -y * sy);
                (target.width, target.height, transform)
            }
            None => {
                let scale = fit_scale(size.width(), size.height(), target);
                let (width, height) = scaled(size.width(), size.height(), scale);
                let transform =
                    tiny_skia::Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
                (width, height, transform)
            }
        },
    };
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(ImageError::TooLarge)?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // tiny-skia draws premultiplied; a Raster is straight alpha.
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Ok(Raster { width, height, rgba })
}

/// The scale at which `width × height` just fits `target`.
fn fit_scale(width: f32, height: f32, target: ImageBox) -> f32 {
    (target.width as f32 / width).min(target.height as f32 / height)
}

/// The centred part of a `width × height` image with `target`'s shape, `[x, y, width, height]`
/// (unrounded: a raster rounds it to whole pixels, an SVG draws it as is), or `None` when that
/// part would crop more than [`MAX_CROP`] of a side. The test is on the exact crop, before any
/// rounding (#126's review: a 20×25 image, 16.7 % to crop, was cropped after rounding).
fn centred_crop(width: f32, height: f32, target: ImageBox) -> Option<[f32; 4]> {
    let aspect = target.width as f32 / target.height as f32;
    let (w, h) = if width / height > aspect {
        (height * aspect, height)
    } else {
        (width, width / aspect)
    };
    if w < width * (1.0 - MAX_CROP) || h < height * (1.0 - MAX_CROP) {
        return None;
    }
    Some([(width - w) / 2.0, (height - h) / 2.0, w, h])
}

/// `width × height` at `scale`, in whole pixels, at least one: a hairline rule stays visible.
/// At a [`fit_scale`] neither side rounds past the box.
fn scaled(width: f32, height: f32, scale: f32) -> (u32, u32) {
    let side = |len: f32| ((len * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// `image/svg+xml` in any case, with or without parameters (`; charset=utf-8`).
fn is_svg_type(media_type: &str) -> bool {
    let essence = media_type.split(';').next().unwrap_or_default().trim();
    essence.eq_ignore_ascii_case("image/svg+xml")
}

/// An SVG served without its media type: its first kilobyte opens an `<svg` element. A UTF-16
/// SVG, or one whose `<svg` comes later, needs its media type.
fn looks_like_svg(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(1024)].windows(4).any(|w| w == b"<svg")
}

/// The media type to decode a book image with, from its zip path: only an SVG needs one (an SVG
/// whose `<svg` comes past its first kilobyte isn't sniffed).
pub(crate) fn media_type_of(href: &str) -> Option<&'static str> {
    let lower = href.to_ascii_lowercase();
    lower.ends_with(".svg").then_some("image/svg+xml")
}

/// A book image as layout sizes it (#182): its own size, read from its header once per book
/// ([`crate::StylesheetCache`] keeps them), and what to draw in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageInfo {
    /// Its own width and height in CSS pixels (1 px = 1 pt), turned upright (a JPEG's EXIF).
    pub size: [f32; 2],
    /// An SVG file whose only drawn content is one `<image>` (the EPUB cover idiom) draws that
    /// image: its zip path, resolved against the SVG's. `None` draws the file itself.
    pub draws: Option<String>,
}

impl ImageInfo {
    /// Reads the image at zip path `href` from its header; `None` (with a warning) when its size
    /// can't be read: a format the reader doesn't decode, or a header that doesn't parse.
    pub fn read(href: &str, bytes: &[u8]) -> Option<ImageInfo> {
        let info = match image::guess_format(bytes) {
            Ok(format @ (ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP)) => {
                raster_size(bytes, format).map(|size| ImageInfo { size, draws: None })
            }
            _ if media_type_of(href).is_some() || looks_like_svg(bytes) => svg_info(href, bytes),
            _ => None,
        };
        if info.is_none() {
            log::warn!("image {href}: its size can't be read: laid out as nothing");
        }
        info
    }
}

/// A raster image's size from its header, turned as its EXIF turns it (#119).
fn raster_size(bytes: &[u8], format: ImageFormat) -> Option<[f32; 2]> {
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .ok()?;
    let (w, h) = decoder.dimensions();
    let quarter = format == ImageFormat::Jpeg
        && matches!(
            decoder.orientation(),
            Ok(Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH)
        );
    let (w, h) = if quarter { (h, w) } else { (w, h) };
    (w > 0 && h > 0).then_some([w as f32, h as f32])
}

/// An SVG file's size (usvg's: its `width`/`height`, else its `viewBox`), and the image it draws
/// if it's the cover idiom.
fn svg_info(href: &str, bytes: &[u8]) -> Option<ImageInfo> {
    let size = svg_size(bytes)?;
    let text = std::str::from_utf8(bytes).ok();
    let draws = text.and_then(|t| {
        let options = roxmltree::ParsingOptions {
            allow_dtd: true,
            ..roxmltree::ParsingOptions::default()
        };
        let doc = roxmltree::Document::parse_with_options(t, options).ok()?;
        let inner = lone_image(doc.root_element())?;
        crate::sheets::resolve(href, inner)
    });
    Some(ImageInfo { size, draws })
}

/// An SVG's size as usvg reads it.
pub(crate) fn svg_size(bytes: &[u8]) -> Option<[f32; 2]> {
    let tree = svg_tree(bytes, NESTED_SVGS).ok()?;
    let size = tree.size();
    Some([size.width(), size.height()])
}

/// The SVG elements that draw something.
const SVG_DRAWN: [&str; 12] = [
    "image",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "text",
    "use",
    "foreignObject",
    "switch",
];

/// The SVG elements whose content draws nothing by itself.
const SVG_UNDRAWN: [&str; 11] = [
    "defs",
    "title",
    "desc",
    "metadata",
    "style",
    "symbol",
    "clipPath",
    "mask",
    "pattern",
    "marker",
    "linearGradient",
];

/// The `href` of `svg`'s one `<image>`, when that's all it draws (the EPUB cover idiom: an SVG
/// wrapping one raster image, #182). Resvg as Rune builds it draws no raster image inside an SVG,
/// so this one is drawn in the SVG's place; any other raster `image` draws nothing.
pub(crate) fn lone_image<'a>(svg: roxmltree::Node<'a, '_>) -> Option<&'a str> {
    fn drawn<'a, 'i>(node: roxmltree::Node<'a, 'i>, out: &mut Vec<roxmltree::Node<'a, 'i>>) {
        for child in node.children().filter(|c| c.is_element()) {
            let name = child.tag_name().name();
            if SVG_UNDRAWN.contains(&name) {
                continue;
            }
            if SVG_DRAWN.contains(&name) {
                out.push(child);
            } else {
                drawn(child, out);
            }
        }
    }
    let mut out = Vec::new();
    drawn(svg, &mut out);
    match out.as_slice() {
        [image] if image.tag_name().name() == "image" => image
            .attribute((XLINK, "href"))
            .or_else(|| image.attribute("href"))
            .filter(|h| !h.trim().is_empty()),
        _ => None,
    }
}

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";

/// An inline `<svg>` of a content document as a standalone SVG file (#17, #182): its subtree
/// written out again with the SVG and XLink namespaces declared, since the content document may
/// declare them anywhere above it. Elements and attributes in any other namespace (`epub:type`,
/// an XHTML `<span>` in a `foreignObject`) are left out.
pub(crate) fn serialize_svg(svg: roxmltree::Node<'_, '_>) -> Vec<u8> {
    fn escape(text: &str, out: &mut String) {
        for c in text.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                c => out.push(c),
            }
        }
    }
    // An `<svg>` a sloppy book left in the XHTML namespace has its content there too.
    fn element(node: roxmltree::Node<'_, '_>, own: Option<&str>, root: bool, out: &mut String) {
        let ns = node.tag_name().namespace();
        if !root && ns != Some(SVG) && ns != own {
            return;
        }
        let name = node.tag_name().name();
        out.push('<');
        out.push_str(name);
        if root {
            out.push_str(&format!(r#" xmlns="{SVG}" xmlns:xlink="{XLINK}""#));
        }
        for a in node.attributes() {
            let prefix = match a.namespace() {
                None => "",
                Some(XLINK) => "xlink:",
                Some(_) => continue,
            };
            out.push_str(&format!(" {prefix}{}=\"", a.name()));
            escape(a.value(), out);
            out.push('"');
        }
        out.push('>');
        for child in node.children() {
            if child.is_element() {
                element(child, own, false, out);
            } else if let Some(text) = child.text().filter(|_| child.is_text()) {
                escape(text, out);
            }
        }
        out.push_str(&format!("</{name}>"));
    }
    let mut out = String::new();
    element(svg, svg.tag_name().namespace(), true, &mut out);
    out.into_bytes()
}
