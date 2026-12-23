//! The image decoder (#104): bytes in, an RGBA raster no larger than the box it will be drawn in.
//! The fixtures are 20×30 px, red over blue, one per format (`fixtures/images/`).

use crate::support;

use ook_core::Publication;
use ook_layout::{ImageBox, ImageError, ImageInfo, decode_image, decode_image_filling};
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
    // found by its media type, not by sniffing; the type's case and parameters don't matter.
    let commented_svg = [format!("<!--{}-->", " ".repeat(1100)).as_bytes(), &svg].concat();
    for (name, bytes, media_type) in [
        ("two-tone.jpg", fixture("images/two-tone.jpg"), "image/jpeg"),
        ("two-tone.png", fixture("images/two-tone.png"), "image/png"),
        // CMYK: decoded to colour, as `image` did (#197).
        ("two-tone-cmyk.jpg", fixture("images/two-tone-cmyk.jpg"), "image/jpeg"),
        // A lossless JPEG has no DCT to decode at a reduced scale: it's decoded whole (#197).
        (
            "two-tone-lossless.jpg",
            fixture("images/two-tone-lossless.jpg"),
            "image/jpeg",
        ),
        // Its rows come in seven passes, so it isn't read a row at a time (#197).
        (
            "two-tone-interlaced.png",
            fixture("images/two-tone-interlaced.png"),
            "image/png",
        ),
        ("two-tone.gif", fixture("images/two-tone.gif"), "image/gif"),
        ("two-tone.webp", fixture("images/two-tone.webp"), "image/webp"),
        ("two-tone.svg", svg.clone(), "image/svg+xml"),
        (
            "an SVG behind a long comment",
            commented_svg,
            "Image/SVG+XML ; charset=utf-8",
        ),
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

/// A grey image comes out grey, with or without alpha, as a JPEG or a PNG (a scanned plate is
/// often a grey JPEG): each is shrunk from its own one or two channels (#197). The JPEG is the
/// two-tone fixture in grey (54 over 18).
#[test]
fn grey_images_stay_grey() {
    let grey_png = png_of(image::DynamicImage::ImageLuma8(image::GrayImage::from_fn(
        20,
        30,
        |_, y| image::Luma([if y < 15 { 200 } else { 40 }]),
    )));
    for (what, bytes, top, bottom) in [
        ("a grey JPEG", fixture("images/two-tone-grey.jpg"), 54, 18),
        ("a grey PNG", grey_png, 200, 40),
    ] {
        let r = decode_image(&bytes, None, ImageBox::new(10, 10)).unwrap();
        assert_eq!((r.width, r.height), (7, 10), "{what}");
        assert_pixel(&r, 3, 1, [top; 3], what);
        assert_pixel(&r, 3, 8, [bottom; 3], what);
    }
    // Half-transparent grey keeps its grey and its alpha.
    let grey_alpha = png_of(image::DynamicImage::ImageLumaA8(image::GrayAlphaImage::from_pixel(
        20,
        30,
        image::LumaA([200, 128]),
    )));
    let r = decode_image(&grey_alpha, None, ImageBox::new(10, 10)).unwrap();
    let p = &r.rgba[(r.width as usize + 3) * 4..][..4];
    assert!(
        p[..3].iter().all(|c| c.abs_diff(200) <= 2) && p[3].abs_diff(128) <= 1,
        "a grey PNG with alpha: {p:?}"
    );
}

/// `jpeg` with an EXIF APP1 segment (right after SOI) that says `orientation`: the minimal
/// big-endian TIFF, one IFD with one entry, tag 0x0112.
fn with_exif_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
    let tiff = [
        &b"MM\0*"[..],
        &[0, 0, 0, 8],                   // the IFD starts at byte 8
        &[0, 1],                         // one entry
        &[0x01, 0x12, 0, 3, 0, 0, 0, 1], // Orientation, SHORT, count 1
        &orientation.to_be_bytes(),
        &[0, 0],       // value padding
        &[0, 0, 0, 0], // no next IFD
    ]
    .concat();
    let body = [&b"Exif\0\0"[..], &tiff].concat();
    let len = (body.len() as u16 + 2).to_be_bytes();
    [&jpeg[..2], &[0xFF, 0xE1], &len[..], &body, &jpeg[2..]].concat()
}

/// A phone or scanner stores a JPEG sideways and says how to turn it (#119). The fixture is 20×30,
/// red over blue as stored; orientation 6 turns it 90° clockwise, so it shows 30×20 with red on
/// the right and blue on the left. The box fit sees the turned size: 30×20 into 30×10 halves it,
/// where the stored 20×30 would be thirded.
#[test]
fn exif_orientation_is_applied() {
    let stored = fixture("images/two-tone.jpg");
    let turned = with_exif_orientation(&stored, 6);

    let r = decode_image(&turned, None, ImageBox::new(200, 200)).unwrap();
    assert_eq!(
        (r.width, r.height),
        (30, 20),
        "orientation 6 turns a portrait into a landscape"
    );
    assert_pixel(&r, 26, 10, RED, "right side");
    assert_pixel(&r, 3, 10, BLUE, "left side");

    let r = decode_image(&turned, None, ImageBox::new(30, 10)).unwrap();
    assert_eq!((r.width, r.height), (15, 10), "the box fit comes after the turn");
    // Layout sizes it turned too (#182): its header's size, read once per book.
    let info = ook_layout::ImageInfo::read("turned.jpg", &turned).unwrap();
    assert_eq!(info.size, [30.0, 20.0], "layout's size is the turned one");

    // Orientation 8 turns it the other way, and the same pixels without the tag are as before.
    let r = decode_image(&with_exif_orientation(&stored, 8), None, ImageBox::new(200, 200)).unwrap();
    assert_eq!((r.width, r.height), (30, 20));
    assert_pixel(&r, 3, 10, RED, "orientation 8, left side");
    // The mirrored two: 5 is a turn and a flip, 7 the other way. They differ from 6 and 8 only by
    // the flip, which moves red to the other side.
    let r = decode_image(&with_exif_orientation(&stored, 5), None, ImageBox::new(200, 200)).unwrap();
    assert_eq!((r.width, r.height), (30, 20));
    assert_pixel(&r, 3, 10, RED, "orientation 5, left side");
    let r = decode_image(&with_exif_orientation(&stored, 7), None, ImageBox::new(200, 200)).unwrap();
    assert_eq!((r.width, r.height), (30, 20));
    assert_pixel(&r, 26, 10, RED, "orientation 7, right side");
    let r = decode_image(&stored, None, ImageBox::new(200, 200)).unwrap();
    assert_eq!((r.width, r.height), (20, 30), "no tag, no turn");
    assert_pixel(&r, 10, 3, RED, "no tag, top");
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

/// A library cover fills its 2:3 cell (#110): cropped centred to the box's shape and scaled to
/// it, so it's drawn one image pixel to one device pixel, when the crop takes at most
/// `MAX_CROP` (15 %) of a side; a cover of another shape is fitted whole instead, so it keeps its
/// title. A raster is never grown. The fixtures are 20×30, red over blue.
#[test]
fn filling_covers_the_box_cropped_centred() {
    // Either side of `MAX_CROP` (15 %), on the exact crop: 100×130 needs 13.3 % off its width and
    // fills the box; 100×125 needs 16.7 % and is shown whole.
    let plain = |w, h| png(image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 255, 255])));
    let r = decode_image_filling(&plain(100, 130), None, ImageBox::new(20, 30)).unwrap();
    assert_eq!((r.width, r.height), (20, 30), "13 % to crop: filled");
    let r = decode_image_filling(&plain(100, 125), None, ImageBox::new(20, 30)).unwrap();
    assert_eq!((r.width, r.height), (20, 25), "17 % to crop: whole");
    let r = decode_image_filling(&plain(20, 25), None, ImageBox::new(200, 300)).unwrap();
    assert_eq!(
        (r.width, r.height),
        (20, 25),
        "17 % to crop, a raster smaller than the box: whole"
    );
    // A crop is shrunk to the box exactly, not a pixel short (#126's review: 459×689 into 422×634
    // came out 422×633), and an SVG's crop is drawn to the box exactly too.
    let r = decode_image_filling(&plain(459, 689), None, ImageBox::new(422, 634)).unwrap();
    assert_eq!((r.width, r.height), (422, 634), "a raster's crop");
    let r = decode_image_filling(&fixture("images/two-tone.svg"), None, ImageBox::new(422, 634)).unwrap();
    assert_eq!((r.width, r.height), (422, 634), "an SVG's crop");
    let fill = |name: &str, width, height| {
        decode_image_filling(&fixture(&format!("images/{name}")), None, ImageBox::new(width, height)).unwrap()
    };
    for name in ["two-tone.png", "two-tone.jpg"] {
        // A box a little wider: 20×28 from the middle, halved.
        let r = fill(name, 10, 14);
        assert_eq!((r.width, r.height), (10, 14), "{name}: a wider box");
        assert_pixel(&r, 5, 0, RED, name);
        assert_pixel(&r, 5, 13, BLUE, name);
        // A box a little narrower: 18×30 from the middle, halved.
        let r = fill(name, 9, 15);
        assert_eq!((r.width, r.height), (9, 15), "{name}: a narrower box");
        assert_pixel(&r, 0, 1, RED, name);
        assert_pixel(&r, 8, 13, BLUE, name);
        // A square box would crop a third: the whole image, fitted, instead.
        let r = fill(name, 30, 30);
        assert_eq!(
            (r.width, r.height),
            (20, 30),
            "{name}: a square box keeps the whole image"
        );
        assert_pixel(&r, 10, 1, RED, name);
        assert_pixel(&r, 10, 28, BLUE, name);
    }
    // The crop is centred: a 2-pixel red edge and a 2-pixel blue edge around green, cropped by 4
    // to the box, keep only green, across and down.
    let edges = |x: u32, len: u32| match x {
        0 | 1 => image::Rgba([255, 0, 0, 255]),
        x if x + 2 >= len => image::Rgba([0, 0, 255, 255]),
        _ => image::Rgba([0, 255, 0, 255]),
    };
    let across = png(image::RgbaImage::from_fn(30, 10, |x, _| edges(x, 30)));
    let r = decode_image_filling(&across, None, ImageBox::new(26, 10)).unwrap();
    assert_eq!((r.width, r.height), (26, 10));
    assert_pixel(&r, 0, 5, [0, 255, 0], "left edge, across");
    assert_pixel(&r, 25, 5, [0, 255, 0], "right edge, across");
    let down = png(image::RgbaImage::from_fn(10, 30, |_, y| edges(y, 30)));
    let r = decode_image_filling(&down, None, ImageBox::new(10, 26)).unwrap();
    assert_eq!((r.width, r.height), (10, 26));
    assert_pixel(&r, 5, 0, [0, 255, 0], "top edge, down");
    assert_pixel(&r, 5, 25, [0, 255, 0], "bottom edge, down");
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="30"><rect width="10" height="30" fill="#00ff00"/><rect width="10" height="2" fill="#ff0000"/><rect y="28" width="10" height="2" fill="#0000ff"/></svg>"##;
    let r = decode_image_filling(svg, None, ImageBox::new(10, 26)).unwrap();
    assert_eq!((r.width, r.height), (10, 26));
    assert_pixel(&r, 5, 0, [0, 255, 0], "top edge, an SVG");
    assert_pixel(&r, 5, 25, [0, 255, 0], "bottom edge, an SVG");
    // A raster smaller than the box keeps its pixels: 20×28 from the middle.
    let r = fill("two-tone.png", 200, 280);
    assert_eq!((r.width, r.height), (20, 28), "a raster never grows");
    // An SVG is drawn to the box: its middle 20×28 at 1.5, or the whole of it fitted.
    let r = fill("two-tone.svg", 30, 42);
    assert_eq!((r.width, r.height), (30, 42), "an SVG fills the box");
    assert_pixel(&r, 15, 1, RED, "SVG");
    assert_pixel(&r, 15, 40, BLUE, "SVG");
    let r = fill("two-tone.svg", 60, 60);
    assert_eq!((r.width, r.height), (40, 60), "a square box keeps the whole SVG");
    // The same refusals as `decode_image`.
    assert!(matches!(
        decode_image_filling(&png_header(9000, 1, 8), None, ImageBox::new(240, 360)),
        Err(ImageError::TooLarge)
    ));
    assert!(matches!(
        decode_image_filling(b"not an image", Some("image/jpeg"), ImageBox::new(240, 360)),
        Err(ImageError::Unsupported)
    ));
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
    // A raster drawn at its own size keeps its pixels exactly: a nearly clear pixel's colour
    // survives, where premultiplying and back would round it (200 at alpha 3 comes back 170).
    let faint = png(image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 100, 50, 3])));
    let r = decode_image(&faint, None, ImageBox::new(4, 4)).unwrap();
    assert_eq!(&r.rgba[..4], &[200, 100, 50, 3], "a faint pixel at its own size");
}

/// Shrinking blends colours weighted by their alpha: a transparent pixel's colour counts for
/// nothing. A transparent half beside an opaque half, shrunk 8×, gives an edge of the opaque
/// colour at partial alpha, not the halo that filtering straight alpha leaves on every
/// translucent edge of a logo or diagram (review of #117: `[20, 20, 20, 20]` where
/// `[255, 255, 255, 20]` belongs). Both ways round: transparent black beside white, and
/// transparent white beside black.
#[test]
fn shrinking_keeps_translucent_edges_their_colour() {
    for (clear, opaque) in [
        ([0, 0, 0, 0], [255, 255, 255, 255]),
        ([255, 255, 255, 0], [0, 0, 0, 255]),
    ] {
        let half = png(image::RgbaImage::from_fn(64, 64, |x, _| {
            image::Rgba(if x < 32 { clear } else { opaque })
        }));
        let r = decode_image(&half, None, ImageBox::new(8, 8)).unwrap();
        assert_eq!((r.width, r.height), (8, 8));
        let row: Vec<&[u8]> = r.rgba.chunks(4).take(8).collect();
        assert!(
            row.iter().any(|p| p[3] > 0 && p[3] < 255),
            "no translucent edge: {row:?}"
        );
        for p in &row {
            if p[3] == 0 {
                assert_eq!(p[..3], [0, 0, 0], "a fully transparent pixel: {row:?}");
            } else {
                let halo = p[..3].iter().zip(&opaque[..3]).any(|(&c, &o)| c.abs_diff(o) > 1);
                assert!(!halo, "a halo beside {opaque:?}: {row:?}");
            }
        }
    }
    // A sharp filter's negative lobes can leave a colour above its alpha (translucent white
    // beside opaque black comes out brighter than white). It saturates, never wraps to dark: the
    // edge over the white stays brighter than the one over the black.
    let strip = png(image::RgbaImage::from_fn(32, 4, |x, _| {
        image::Rgba(match x / 4 {
            0 => [255, 255, 255, 128],
            1 => [0, 0, 0, 255],
            _ => [0, 0, 0, 0],
        })
    }));
    let r = decode_image(&strip, None, ImageBox::new(10, 10)).unwrap();
    assert_eq!((r.width, r.height), (10, 1));
    assert!(r.rgba[0] > r.rgba[4], "translucent white went dark: {:?}", &r.rgba[..8]);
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

/// One decode holds memory for the size the image is drawn at, not for the image's own size
/// (#197): a 1600×2400 JPEG or PNG (11.5 MB as RGB) drawn at 160×240 (150 KB as RGBA) peaks at a
/// few times the drawn raster, where decoding it whole took the whole image and `image`'s float
/// buffers besides. A JPEG decodes at a reduced scale (an n/8 IDCT) and a PNG a row at a time,
/// each shrunk as it comes. Progressive JPEGs, interlaced PNGs, GIFs and WebPs still decode whole.
#[test]
fn one_decode_holds_memory_for_its_drawn_size_not_the_image_s() {
    let target = ImageBox::new(160, 240);
    for name in ["two-tone-large.jpg", "two-tone-large.png"] {
        let bytes = fixture(&format!("images/{name}"));
        for (how, decode) in [
            ("fitted", decode_image as fn(&[u8], Option<&str>, ImageBox) -> _),
            ("filling", decode_image_filling),
        ] {
            let (r, used) = support::alloc::measure(|| decode(&bytes, None, target).unwrap());
            let what = format!("{name}, {how}");
            assert_eq!((r.width, r.height), (160, 240), "{what}");
            assert_pixel(&r, 80, 5, RED, &what);
            assert_pixel(&r, 80, 234, BLUE, &what);
            let drawn = r.rgba.len();
            // At #197 the JPEG peaks at 5.7× the raster (with zune's reduced planes still held
            // through the shrink, 6.9×) and the PNG at 3.4×; decoded whole, 113×.
            assert!(
                used.peak <= drawn * 25 / 4,
                "{what}: peaked at {} KB for a {} KB raster",
                used.peak / 1024,
                drawn / 1024
            );
        }
    }
}

/// A JPEG decoded at a reduced scale is sampled where the whole decode would be (#197): the crop
/// that fills the box is carried onto the reduced image in fractions of its pixels, not rounded
/// there. The 1600×2400 red-over-blue JPEG filling 172×240 is cropped 83.7 px from the top, 10.46
/// px at the eighth it's decoded at; rounded, the red-blue edge would move by 0.4 of an output row.
/// Compared with the same JPEG decoded whole (handed over as a lossless PNG, so shrunk from its
/// full size), no channel differs by more than JPEG's and the filter's own noise.
#[test]
fn a_reduced_jpeg_decode_samples_where_the_whole_one_does() {
    let jpeg = fixture("images/two-tone-large.jpg");
    let whole = image::load_from_memory(&jpeg).unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    whole.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let target = ImageBox::new(172, 240);
    let reduced = decode_image_filling(&jpeg, None, target).unwrap();
    let reference = decode_image_filling(png.get_ref(), None, target).unwrap();
    assert_eq!((reduced.width, reduced.height), (172, 240));
    let worst = reduced
        .rgba
        .iter()
        .zip(&reference.rgba)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    // 16 at #197; with the crop rounded on the reduced image, 77.
    assert!(worst <= 32, "the reduced decode is off the whole one by up to {worst}");
}

/// `jpeg` decoded whole and turned upright, handed over as a lossless PNG: decoding that shrinks
/// it from its full size, so it's the reference a reduced decode is held to (#197).
fn whole_as_png(jpeg: &[u8]) -> Vec<u8> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::with_format(std::io::Cursor::new(jpeg), image::ImageFormat::Jpeg)
        .into_decoder()
        .unwrap();
    let orientation = decoder.orientation().unwrap();
    let mut whole = image::DynamicImage::from_decoder(decoder).unwrap();
    whole.apply_orientation(orientation);
    png_of(whole)
}

/// The largest and the mean channel difference between two rasters of the same size.
fn difference(a: &ook_layout::Raster, b: &ook_layout::Raster) -> (u8, f64) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let d: Vec<u8> = a.rgba.iter().zip(&b.rgba).map(|(x, y)| x.abs_diff(*y)).collect();
    let mean = d.iter().map(|&v| f64::from(v)).sum::<f64>() / d.len() as f64;
    (d.iter().copied().max().unwrap(), mean)
}

/// A JPEG whose sides aren't multiples of 8 decodes at a reduced scale to whole pixels rounded up:
/// its last column and row hold less than a pixel of picture. Turned by its EXIF so they come
/// first, the picture starts that much in, and the crop is moved with it (#197's review: a
/// 1801×1203 JPEG turned 180° was sampled up to a pixel off). The fixture is 401×603 in four
/// coloured quarters; each of the eight orientations, filling its box at a quarter (100.25 ×
/// 150.75 px decoded as 101 × 151: 0.75 and 0.25 short, so a turn that mixes them up shows),
/// matches the whole decode.
#[test]
fn turned_odd_sized_jpegs_sample_where_the_whole_decode_does() {
    let stored = fixture("images/quadrants-401x603.jpg");
    for orientation in 1..=8 {
        let jpeg = with_exif_orientation(&stored, orientation);
        let target = if orientation >= 5 {
            ImageBox::new(150, 100)
        } else {
            ImageBox::new(100, 150)
        };
        let reduced = decode_image_filling(&jpeg, None, target).unwrap();
        let whole = decode_image_filling(&whole_as_png(&jpeg), None, target).unwrap();
        // 37 to 39 in each at #197 (JPEG's chroma at the colours' edges). With the picture taken
        // from the decode's corner, 72 to 200 in all but 1 and 5; with 0.75 and 0.25 swapped in
        // the quarter turns, 86.
        let (worst, _) = difference(&reduced, &whole);
        assert!(
            worst <= 64,
            "orientation {orientation}: off the whole decode by up to {worst}"
        );
    }
}

/// A JPEG is never decoded smaller than it's drawn: the eighths are the fewest that cover the
/// box on both sides. 100×240 stripes fitted in 61×61 are drawn 25×61; a quarter would cover the
/// width (25) but not the height (60 rows), so it's decoded at three eighths (38×90). At a
/// quarter, or with the sides' eighths taken by the smaller, the stripes would be stretched a
/// row and drift off the whole decode's.
#[test]
fn a_jpeg_is_never_decoded_smaller_than_it_is_drawn() {
    let jpeg = fixture("images/stripes-100x240.jpg");
    let target = ImageBox::new(61, 61);
    let reduced = decode_image(&jpeg, None, target).unwrap();
    assert_eq!((reduced.width, reduced.height), (25, 61));
    let whole = decode_image(&whole_as_png(&jpeg), None, target).unwrap();
    // A mean of 1.51 at #197; decoded at a quarter, 4.59.
    let (_, mean) = difference(&reduced, &whole);
    assert!(mean <= 3.0, "off the whole decode by {mean:.2} on average");
}

/// A cover comes from an untrusted EPUB, and decoding runs on the library worker, on the iPhone
/// too: an image too big to be a cover is refused from its header, before any pixel is
/// allocated or inflated (review of #117: an 11000×11000 all-zero PNG is a 2.3 MB file that took
/// 2.8 s and ~550 MB to decode). The limits are 8192 px a side and 256 MiB.
#[test]
fn oversized_images_are_refused_from_the_header() {
    let target = ImageBox::new(240, 360);
    for (what, bytes) in [
        ("9000 px wide", png_header(9000, 1, 0)),
        ("9000 px tall", png_header(1, 9000, 0)),
        // 8000×6000 RGBA at 16 bits is 384 MB: inside the sides, over the allocation cap.
        ("384 MB of pixels", png_header(8000, 6000, 16)),
        ("a JPEG 9000 px wide", jpeg_sized(9000, 30)),
    ] {
        let t = std::time::Instant::now();
        let result = decode_image(&bytes, None, target);
        assert!(matches!(result, Err(ImageError::TooLarge)), "{what}: {result:?}");
        assert!(t.elapsed().as_secs_f64() < 1.0, "{what}: took {:?}", t.elapsed());
    }
    // An SVG's own size is no limit (it's drawn to fit), but the box is: a 1×1000 SVG asked
    // for a 20000 px box comes out 8192 px tall, not 20000, and a 1000×1 one 8192 px wide.
    let tall = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1000"/>"#;
    let r = decode_image(tall, None, ImageBox::new(20000, 20000)).unwrap();
    assert_eq!((r.width, r.height), (8, 8192));
    let wide = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="1"/>"#;
    let r = decode_image(wide, None, ImageBox::new(20000, 20000)).unwrap();
    assert_eq!((r.width, r.height), (8192, 8));
}

/// An SVG with one `<image>` naming `href`, with `size` as its root's attributes.
fn svg_naming(size: &str, href: &str) -> Vec<u8> {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}><image {size} href="{href}"/></svg>"#).into_bytes()
}

/// A book's SVG can't open a file on the device. Its `<image>` names an SVG file by absolute
/// path (the one kind resvg, as built here, would paint): nothing of it is drawn.
#[test]
fn svg_draws_nothing_from_a_file_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("on-device.svg");
    let red = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#f00"/></svg>"##;
    std::fs::write(&path, red).unwrap();
    let svg = svg_naming(r#"width="10" height="10""#, path.to_str().unwrap());
    let r = decode_image(&svg, None, ImageBox::new(10, 10)).unwrap();
    assert!(r.rgba.iter().all(|&b| b == 0), "drew the file");
}

/// Nor when layout reads its size: an SVG that states none takes its content's, so a file it
/// opened would show as that file's size instead of usvg's 100×100.
#[test]
fn svg_size_comes_from_no_file_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("on-device.png");
    std::fs::write(&path, fixture("images/two-tone.png")).unwrap();
    let svg = svg_naming("", path.to_str().unwrap());
    let info = ImageInfo::read("a.svg", &svg).unwrap();
    assert_eq!(info.size, [100.0, 100.0]);
}

/// An image embedded as a `data:` URL is the book's own bytes: it still draws.
#[test]
fn svg_draws_an_embedded_data_image() {
    let inner = "data:image/svg+xml,&lt;svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'&gt;\
                 &lt;rect width='10' height='10' fill='%23f00'/&gt;&lt;/svg&gt;";
    let svg = svg_naming(r#"width="10" height="10""#, inner);
    let r = decode_image(&svg, None, ImageBox::new(10, 10)).unwrap();
    assert_pixel(&r, 5, 5, RED, "the embedded image");
}

/// The two-tone JPEG fixture with its frame header (SOF0) claiming `width × height`: its pixels
/// don't match, so only a header check can refuse it before decoding.
fn jpeg_sized(width: u16, height: u16) -> Vec<u8> {
    let mut jpeg = fixture("images/two-tone.jpg");
    let sof = jpeg
        .windows(2)
        .position(|w| w == [0xFF, 0xC0])
        .expect("a baseline JPEG");
    // FF C0, length (2), precision (1), then height and width.
    jpeg[sof + 5..sof + 7].copy_from_slice(&height.to_be_bytes());
    jpeg[sof + 7..sof + 9].copy_from_slice(&width.to_be_bytes());
    jpeg
}

/// A PNG's signature and header claiming `width × height` (8-bit grey, or 16-bit RGBA when
/// `depth` is 16), and no pixels: only a header check can refuse it before allocating.
fn png_header(width: u32, height: u32, depth: u8) -> Vec<u8> {
    let (bit_depth, colour) = if depth == 16 { (16, 6) } else { (8, 0) };
    let ihdr = [
        &b"IHDR"[..],
        &width.to_be_bytes(),
        &height.to_be_bytes(),
        &[bit_depth, colour, 0, 0, 0],
    ]
    .concat();
    // The reader reads on to the first image data before checking: an empty zlib stream.
    let idat = [&b"IDAT"[..], &[0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01]].concat();
    let chunk = |body: &[u8]| {
        let len = (body.len() as u32 - 4).to_be_bytes();
        [&len[..], body, &crc32(body).to_be_bytes()].concat()
    };
    [&b"\x89PNG\r\n\x1a\n"[..], &chunk(&ihdr), &chunk(&idat)].concat()
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A valid 1×1 24-bit BMP, written out by hand.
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
    png_of(image::DynamicImage::ImageRgba8(image))
}

fn png_of(image: image::DynamicImage) -> Vec<u8> {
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
    let svgz = fixture("images/two-tone.svgz");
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
        // `image`'s bmp decoder is on here (Rune turns it on in the apps; ook-layout's
        // dev-dependency turns it on for `cargo test -p ook-layout`), so only the format check
        // can refuse it.
        ("a BMP", &bmp[..], Some("image/bmp")),
        // Not read: usvg needs its `svgz` feature, which Rune leaves off, and EPUB's core
        // media types have no gzipped SVG.
        ("a gzipped SVG (.svgz)", &svgz[..], Some("image/svg+xml")),
        ("a gzipped SVG (.svgz), untyped", &svgz[..], None),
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
