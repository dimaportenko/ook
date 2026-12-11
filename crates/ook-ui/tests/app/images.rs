//! Images in the book view (#182): a page's images are decoded on the worker, inside the page's
//! raster, and reach the screen with it; a decode that panics costs only its own box. Outcomes
//! are read where the platform gets them: the page's pixels as drawn.

use ook_ui::testing::{self, settle};
use ook_ui::{Services, Status};
use rune::{Key, KeyEvent, Mods, Runtime};

type Rt = Runtime<ook_ui::State>;

/// The page on screen as drawn, `(width, rgba)` at the window's scale.
fn drawn(rt: &mut Rt) -> (u32, Vec<u8>) {
    let current = rt.state.book().expect("a book").current();
    let pixels = rt
        .capture_subtree_pixels(&format!("page-{current}"))
        .expect("the page draws");
    let (w, _, rgba) = pixels.to_rgba().expect("CPU pixels");
    (w, rgba)
}

/// The RGB of the drawn page at window point `(x, y)`, at scale 2.
fn at((w, rgba): &(u32, Vec<u8>), x: f32, y: f32) -> [u8; 3] {
    let i = (((y * 2.0) as u32 * w + (x * 2.0) as u32) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

/// Within 12 a channel: a JPEG's or a resampled edge's colour moves a little.
fn near(got: [u8; 3], want: [u8; 3]) -> bool {
    got.iter().zip(want).all(|(&g, w)| g.abs_diff(w) <= 12)
}

/// The middle of each image on the page on screen, with what it draws.
fn middles(rt: &Rt) -> Vec<(String, f32, f32)> {
    let book = rt.state.book().expect("a book");
    book.pages()[book.current()]
        .images
        .iter()
        .map(|i| {
            let [x, y, w, h] = i.rect;
            (format!("{:?}", i.source), x + w / 2.0, y + h / 2.0)
        })
        .collect()
}

/// `images.epub`'s first page of figures, in the 800 × 600 window at 2×: every image on it is on
/// screen in its own colour, decoded on the worker into the page's raster.
#[test]
fn image_page_draws_its_pixels() {
    let services = Services {
        spine: Some(1),
        ..testing::fixture_services("images.epub")
    };
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    let page = drawn(&mut rt);
    let colours = [
        ("epub/images/figure.png", [0, 160, 0]),
        ("epub/images/ornament.png", [200, 0, 200]),
        ("epub/images/float.png", [220, 200, 0]),
    ];
    let images = middles(&rt);
    assert_eq!(images.len(), 3, "the first page's images: {images:?}");
    for (source, x, y) in &images {
        let want = colours
            .iter()
            .find(|(name, _)| source == name)
            .map(|(_, rgb)| *rgb)
            .unwrap_or_else(|| panic!("an image this test doesn't know: {source}"));
        let got = at(&page, *x, *y);
        assert!(near(got, want), "{source} at ({x}, {y}): {got:?}, want {want:?}");
    }
}

/// A `width` × `height` solid PNG, written out by hand (`ook-ui` has no image encoder).
fn image_png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    use std::io::Write;
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [&kind[..], data].concat();
        out.extend(&body);
        out.extend(crc32(&body).to_be_bytes());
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
    // Each row: filter type 0, then its pixels.
    let row: Vec<u8> = std::iter::once(0).chain(rgb.repeat(width as usize)).collect();
    let raw = row.repeat(height as usize);
    // A stored (uncompressed) zlib stream: one block per 65 535 bytes.
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (k, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(k + 1 == blocks.len()));
        let len = block.len() as u16;
        zlib.extend(len.to_le_bytes());
        zlib.extend((!len).to_le_bytes());
        zlib.write_all(block).unwrap();
    }
    let adler = raw.iter().fold((1u32, 0u32), |(a, b), &x| {
        let a = (a + u32::from(x)) % 65_521;
        (a, (b + a) % 65_521)
    });
    zlib.extend(((adler.1 << 16) | adler.0).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend(width.to_be_bytes());
    ihdr.extend(height.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A book of two chapters: the first with a good image and one whose decode panics (a test-only
/// trailer, `ook_layout::PANICS_THE_DECODER`), the second with text.
fn book_with_a_panicking_image() -> &'static [u8] {
    use std::io::Write;
    let page = |body: &str| {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body>{body}</body></html>"#
        )
    };
    let panics = [image_png(40, 40, [0, 0, 255]), ook_layout::PANICS_THE_DECODER.to_vec()].concat();
    let files: [(&str, Vec<u8>); 6] = [
        (
            "META-INF/container.xml",
            br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_vec(),
        ),
        (
            "content.opf",
            br#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">panicking-image</dc:identifier><dc:title>Panicking Image</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" media-type="application/xhtml+xml"/><item id="g" href="good.png" media-type="image/png"/><item id="p" href="panics.png" media-type="image/png"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#.to_vec(),
        ),
        (
            "a.xhtml",
            page(r#"<p>Before.</p><div><img src="good.png"/></div><div><img src="panics.png"/></div><p>After.</p>"#)
                .into_bytes(),
        ),
        ("b.xhtml", page("<p>The next chapter.</p>").into_bytes()),
        ("good.png", image_png(40, 40, [200, 0, 200])),
        ("panics.png", panics),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    for (name, body) in files {
        zip.start_file(name, stored).unwrap();
        zip.write_all(&body).unwrap();
    }
    zip.finish().unwrap().into_inner().leak()
}

/// One image's decoder panicking (#182, story 26) leaves that image's box empty: the page draws
/// with its other image, the book stays Ready, and the worker, which drew the page, lives on to
/// lay out the next chapter. Each decode runs under its own `catch_unwind` in `raster`.
#[test]
fn panicking_image_decode_leaves_its_box_empty() {
    let mut rt = testing::headless(
        Services::compiled_in(book_with_a_panicking_image()),
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    let book = rt.state.book().expect("a book");
    assert!(matches!(book.status(), Status::Ready), "{:?}", book.status());
    let page = drawn(&mut rt);
    let images = middles(&rt);
    let [good, panicked] = &images[..] else {
        panic!("two images: {images:?}");
    };
    assert_eq!(at(&page, good.1, good.2), [200, 0, 200], "the good image is drawn");
    assert_eq!(
        at(&page, panicked.1, panicked.2),
        [255, 255, 255],
        "the panicking one's box is paper"
    );

    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    settle(&mut rt);
    let book = rt.state.book().expect("a book");
    assert!(matches!(book.status(), Status::Ready), "{:?}", book.status());
    assert_eq!(book.spine_index(), Some(1), "the worker laid out the next chapter");
    assert!(book.pixels(book.spot().unwrap()).is_some(), "and drew it");
}
