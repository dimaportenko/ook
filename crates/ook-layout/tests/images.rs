//! The image decoder (#104): bytes in, an RGBA raster no larger than the box it will be drawn in.
//! The fixtures are 20×30 px, red over blue, one per format (`fixtures/images/`).

mod support;

use ook_core::Publication;
use ook_layout::{ImageBox, decode_image};
use support::fixture;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// The RGB at `(x, y)` is within 24 of `want` per channel (JPEG and resampling blur), and the
/// pixel is opaque.
fn assert_pixel(raster: &ook_layout::Raster, x: u32, y: u32, want: [u8; 3], what: &str) {
    let i = ((y * raster.width + x) * 4) as usize;
    let got = &raster.rgba[i..i + 4];
    let close = got[..3].iter().zip(want).all(|(&g, w)| g.abs_diff(w) <= 24);
    assert!(
        close && got[3] == 255,
        "{what}: pixel ({x}, {y}) is {got:?}, want {want:?} opaque"
    );
}

#[test]
fn decodes_each_format_to_the_box() {
    let svg = fixture("images/two-tone.svg");
    // An SVG whose `<svg` sits past the first kilobyte (a long licence comment, a DOCTYPE) is
    // found by its media type, not by sniffing.
    let commented_svg = [format!("<!--{}-->", " ".repeat(1100)).as_bytes(), &svg].concat();
    for (name, bytes, media_type) in [
        ("two-tone.jpg", fixture("images/two-tone.jpg"), "image/jpeg"),
        ("two-tone.png", fixture("images/two-tone.png"), "image/png"),
        ("two-tone.gif", fixture("images/two-tone.gif"), "image/gif"),
        ("two-tone.webp", fixture("images/two-tone.webp"), "image/webp"),
        ("two-tone.svg", svg.clone(), "image/svg+xml"),
        ("an SVG behind a long comment", commented_svg, "image/svg+xml"),
    ] {
        // 20×30 into 10×10: a third the size, 6.7 px wide rounds to 7.
        let raster =
            decode_image(&bytes, Some(media_type), ImageBox::new(10, 10)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!((raster.width, raster.height), (7, 10), "{name}");
        assert_eq!(raster.rgba.len(), 7 * 10 * 4, "{name}");
        assert_pixel(&raster, 3, 1, RED, name);
        assert_pixel(&raster, 3, 8, BLUE, name);
    }
}

#[test]
fn pg1661_cover_decodes() {
    let book = Publication::open(ook_testkit::fixture("pg1661.epub")).unwrap();
    let cover = book.metadata().cover.expect("pg1661 declares a cover");
    // 668×1000 into a 120×180 pt cover cell at 2×.
    let raster = decode_image(&cover.bytes, Some(&cover.media_type), ImageBox::new(240, 360)).unwrap();
    assert_eq!((raster.width, raster.height), (240, 359));
    assert!(raster.rgba.chunks(4).all(|p| p[3] == 255), "a JPEG is opaque");
}

#[test]
fn aspect_kept_and_never_upscaled() {
    let size = |name: &str, width, height| {
        let r = decode_image(&fixture(&format!("images/{name}")), None, ImageBox::new(width, height)).unwrap();
        (r.width, r.height)
    };
    // The narrow side of the box decides, either way round.
    assert_eq!(size("two-tone.png", 100, 15), (10, 15), "a short box");
    assert_eq!(size("two-tone.png", 4, 100), (4, 6), "a narrow box");
    // A raster image bigger than it is stays its own size: growing it only blurs it.
    assert_eq!(size("two-tone.png", 200, 200), (20, 30), "a raster never grows");
    assert_eq!(size("two-tone.jpg", 200, 200), (20, 30), "a raster never grows");
    // An SVG has no size of its own to blur: it's drawn to fill the box.
    assert_eq!(size("two-tone.svg", 200, 200), (133, 200), "an SVG fills the box");
    // A hairline rule a tenth the size would be 0.2 px tall: it keeps one row.
    let rule = png(image::RgbaImage::from_pixel(300, 2, image::Rgba([0, 0, 0, 255])));
    let r = decode_image(&rule, None, ImageBox::new(30, 30)).unwrap();
    assert_eq!((r.width, r.height), (30, 1), "a hairline stays visible");
}

/// The raster is straight alpha, as Rune's `Pixels` takes it: a half-transparent red stays red
/// rather than darkening to the premultiplied dark red resvg draws.
#[test]
fn rasters_are_straight_alpha() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="#f00" fill-opacity="0.5"/></svg>"##;
    let half_red = png(image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 128])));
    for (what, bytes) in [("SVG", &svg[..]), ("PNG", &half_red[..])] {
        let r = decode_image(bytes, None, ImageBox::new(2, 2)).unwrap();
        let p = &r.rgba[..4];
        assert!(
            p[0] >= 250 && p[1] == 0 && p[2] == 0 && p[3].abs_diff(128) <= 1,
            "{what}: {p:?}"
        );
    }
}

/// A cover shrunk to its cell is filtered, not point-sampled (the filter was picked by eye on
/// pg1661's cover, #104): one-pixel black and white stripes shrunk 8× come out an even grey,
/// where point sampling would keep pure black or white and alias every fine line of the art.
#[test]
fn shrinking_filters_fine_detail_to_grey() {
    let stripes = png(image::RgbaImage::from_fn(64, 64, |x, _| {
        let v = if x % 2 == 0 { 0 } else { 255 };
        image::Rgba([v, v, v, 255])
    }));
    let r = decode_image(&stripes, None, ImageBox::new(8, 8)).unwrap();
    assert_eq!((r.width, r.height), (8, 8));
    for p in r.rgba.chunks(4) {
        assert!((100..=155).contains(&p[0]), "a stripe survived: {p:?}");
    }
}

/// A valid 1×1 24-bit BMP, written out by hand: `image` here may lack the bmp encoder.
fn bmp_1x1() -> Vec<u8> {
    let u32le = |v: u32| v.to_le_bytes();
    [
        &b"BM"[..],
        &u32le(58),      // file size
        &[0; 4],         // reserved
        &u32le(54),      // pixel data offset
        &u32le(40),      // info header size
        &u32le(1),       // width
        &u32le(1),       // height
        &[1, 0, 24, 0],  // planes, bits per pixel
        &u32le(0),       // no compression
        &u32le(4),       // pixel data size
        &u32le(2835),    // x pixels per metre
        &u32le(2835),    // y pixels per metre
        &[0; 8],         // palette sizes
        &[0, 0, 255, 0], // one red pixel (BGR), padded to 4 bytes
    ]
    .concat()
}

fn png(image: image::RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn corrupt_image_is_an_error() {
    let target = ImageBox::new(10, 10);
    let png = fixture("images/two-tone.png");
    let svg = fixture("images/two-tone.svg");
    let mut garbled = png.clone();
    garbled[40..60].fill(0xA5);
    let bmp = bmp_1x1();
    for (what, bytes, media_type) in [
        ("empty", &[][..], Some("image/png")),
        ("a PNG cut short", &png[..png.len() / 2], None),
        ("a PNG with garbled data", &garbled[..], None),
        ("an SVG cut short", &svg[..svg.len() / 2], Some("image/svg+xml")),
        (
            "text called a JPEG",
            b"not an image at all".as_slice(),
            Some("image/jpeg"),
        ),
        (
            "a BMP (Rune builds image with bmp on; the reader doesn't read it)",
            &bmp[..],
            Some("image/bmp"),
        ),
    ] {
        let result = decode_image(bytes, media_type, target);
        assert!(result.is_err(), "{what}: decoded to {result:?}");
    }
    // Every prefix of every fixture decodes or errors, and never panics.
    for name in [
        "two-tone.jpg",
        "two-tone.png",
        "two-tone.gif",
        "two-tone.webp",
        "two-tone.svg",
    ] {
        let bytes = fixture(&format!("images/{name}"));
        for len in 0..bytes.len() {
            let _ = decode_image(&bytes[..len], None, target);
        }
    }
    assert!(decode_image(&png, None, ImageBox::new(0, 10)).is_err(), "an empty box");
}
