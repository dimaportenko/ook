//! Decoding an image to the size it's drawn (#104): library covers now, book images in slice 7.
//!
//! ```text
//! bytes ─ sniff ─┬ JPEG, PNG, GIF (first frame), WebP ─ image ─ shrink to fit (never grow)
//!                └ SVG ─ usvg ─ resvg at the size that fits the box
//!       ─ Raster: straight-alpha sRGB RGBA8, no larger than the box, aspect kept
//! ```

use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader};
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
}

/// Downsampling filter, picked by eye on pg1661's cover at 2× and 3× (#104).
const FILTER: FilterType = FilterType::CatmullRom;

/// `bytes` decoded to fit `target`, aspect kept: a raster image is shrunk to fit and never
/// grown, an SVG is drawn at the size that fits. The format comes from the bytes; `media_type`
/// is needed only to tell an SVG whose start doesn't say so. Formats other than JPEG, PNG, GIF,
/// WebP and SVG are refused.
pub fn decode_image(bytes: &[u8], media_type: Option<&str>, target: ImageBox) -> Result<Raster, ImageError> {
    if target.width == 0 || target.height == 0 {
        return Err(ImageError::EmptyBox);
    }
    match image::guess_format(bytes) {
        Ok(format @ (ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP)) => {
            decode_raster(bytes, format, target)
        }
        _ if media_type == Some("image/svg+xml") || looks_like_svg(bytes) => decode_svg(bytes, target),
        _ => Err(ImageError::Unsupported),
    }
}

fn decode_raster(bytes: &[u8], format: ImageFormat, target: ImageBox) -> Result<Raster, ImageError> {
    let image = ImageReader::with_format(Cursor::new(bytes), format)
        .decode()
        .map_err(|e| ImageError::Corrupt(e.to_string()))?;
    let scale = fit_scale(image.width() as f32, image.height() as f32, target);
    // Shrunk to fit, never grown: growing a raster only blurs it.
    let image = if scale < 1.0 {
        let (width, height) = scaled(image.width() as f32, image.height() as f32, scale);
        image.resize_exact(width, height, FILTER)
    } else {
        image
    };
    Ok(raster(image))
}

fn raster(image: DynamicImage) -> Raster {
    let rgba = image.into_rgba8();
    Raster {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    }
}

fn decode_svg(bytes: &[u8], target: ImageBox) -> Result<Raster, ImageError> {
    let tree =
        usvg::Tree::from_data(bytes, &usvg::Options::default()).map_err(|e| ImageError::Corrupt(e.to_string()))?;
    let size = tree.size();
    let scale = fit_scale(size.width(), size.height(), target);
    let (width, height) = scaled(size.width(), size.height(), scale);
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(ImageError::EmptyBox)?;
    let transform = tiny_skia::Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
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

/// `width × height` at `scale`, in whole pixels, at least one: a hairline rule stays visible.
/// At a [`fit_scale`] neither side rounds past the box.
fn scaled(width: f32, height: f32, scale: f32) -> (u32, u32) {
    let side = |len: f32| ((len * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// An SVG served without its media type: its first kilobyte opens an `<svg` element.
fn looks_like_svg(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(1024)].windows(4).any(|w| w == b"<svg")
}
