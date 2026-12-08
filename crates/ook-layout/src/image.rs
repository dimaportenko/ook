//! Decoding an image to the size it's drawn (#104): library covers now, book images in slice 7.
//!
//! ```text
//! bytes ─ sniff ─┬ JPEG, PNG, GIF (first frame), WebP ─ image ─ JPEG EXIF turn ─ shrink to fit (never grow)
//!                └ SVG ─ usvg ─ resvg at the size that fits the box
//!       ─ Raster: straight-alpha sRGB RGBA8, no larger than the box, aspect kept
//! ```

use std::io::Cursor;

use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use resvg::{tiny_skia, usvg};

use crate::Raster;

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

/// Downsampling filter, picked by eye on pg1661's cover at 2× and 3× (#104). Triangle also passes
/// the tests by design: they pin "filtered, not point-sampled", and the sharper pick is the eye's.
const FILTER: FilterType = FilterType::CatmullRom;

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

fn decode(bytes: &[u8], media_type: Option<&str>, target: ImageBox, fit: Fit) -> Result<Raster, ImageError> {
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
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    // `Limits` is non-exhaustive: set its fields on the default. Checked against the header,
    // before any pixel is allocated or inflated.
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut image = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => ImageError::TooLarge,
        e => ImageError::Corrupt(e.to_string()),
    })?;
    // Turned before the fit: a quarter turn swaps width and height.
    image.apply_orientation(exif_orientation(bytes, format));
    // Cropped to the box's shape first, so the fit below fills the box.
    let crop = match fit {
        Fit::Fill => centred_crop(image.width() as f32, image.height() as f32, target),
        Fit::Within => None,
    };
    if let Some([x, y, w, h]) = crop {
        let whole = |v: f32| (v.round() as u32).max(1);
        image = image.crop_imm(x.round() as u32, y.round() as u32, whole(w), whole(h));
    }
    let scale = fit_scale(image.width() as f32, image.height() as f32, target);
    // Shrunk to fit, never grown: growing a raster only blurs it.
    let image = if scale < 1.0 {
        // A crop has the box's shape to within a unit, so it's shrunk to the box exactly: rounding
        // each side on its own left it a pixel short (#126's review).
        let (width, height) = match crop {
            Some(_) => (target.width, target.height),
            None => scaled(image.width() as f32, image.height() as f32, scale),
        };
        if image.color().has_alpha() {
            DynamicImage::ImageRgba8(shrink_premultiplied(image.into_rgba8(), width, height))
        } else {
            image.resize_exact(width, height, FILTER)
        }
    } else {
        image
    };
    Ok(raster(image))
}

/// How a JPEG says it is stored, from its EXIF (#119): a phone or scanner saves the sensor's
/// pixels and a tag that turns them upright. Anything unreadable, and every other format, is
/// upright. Reads the header only; the pixels were decoded, and limit-checked, by the caller.
fn exif_orientation(bytes: &[u8], format: ImageFormat) -> Orientation {
    if format != ImageFormat::Jpeg {
        return Orientation::NoTransforms;
    }
    ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .and_then(|mut decoder| decoder.orientation())
        // Unreachable in practice: the full decode already read this header, and `image` maps a
        // malformed EXIF to `Ok(NoTransforms)`, so no test reaches this arm.
        .unwrap_or(Orientation::NoTransforms)
}

/// `image` shrunk with its colours weighted by alpha, so a transparent pixel's colour (often
/// black) doesn't bleed a dark halo into the edge beside it. `image` resizes straight alpha.
fn shrink_premultiplied(mut image: image::RgbaImage, width: u32, height: u32) -> image::RgbaImage {
    for p in image.pixels_mut() {
        let a = u16::from(p[3]);
        for c in &mut p.0[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    let mut image = image::imageops::resize(&image, width, height, FILTER);
    for p in image.pixels_mut() {
        let a = u16::from(p[3]);
        for c in &mut p.0[..3] {
            // Rounded to nearest; a filter's overshoot can leave a colour above its alpha.
            // A fully transparent pixel (a == 0) has no colour: black.
            *c = (u16::from(*c) * 255 + a / 2)
                .checked_div(a)
                .map_or(0, |v| v.min(255) as u8);
        }
    }
    image
}

fn raster(image: DynamicImage) -> Raster {
    let rgba = image.into_rgba8();
    Raster {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    }
}

fn decode_svg(bytes: &[u8], target: ImageBox, fit: Fit) -> Result<Raster, ImageError> {
    let tree =
        usvg::Tree::from_data(bytes, &usvg::Options::default()).map_err(|e| ImageError::Corrupt(e.to_string()))?;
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
