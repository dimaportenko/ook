//! Images in the book view (#182): a page's images are decoded on the worker, inside the page's
//! raster, and reach the screen with it; a decode that panics costs only its own box. Outcomes
//! are read where the platform gets them: the page's pixels as drawn.

use ook_ui::testing::{self, settle};
use ook_ui::{Services, Status};
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};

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

/// The RGB of the drawn page at page point `(x, y)` (from its top-left), at scale 2.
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

/// A book (EPUB 2, `content.opf` at the root) whose spine is `chapters`' bodies, `a.xhtml`,
/// `b.xhtml` and on, with `files` beside them (PNGs).
pub(crate) fn epub(id: &str, chapters: &[&str], files: Vec<(&str, Vec<u8>)>) -> &'static [u8] {
    use std::io::Write;
    let name = |k: usize| char::from(b'a' + k as u8);
    let page = |body: &str| {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body>{body}</body></html>"#
        )
    };
    let manifest: String = (0..chapters.len())
        .map(|k| {
            format!(
                r#"<item id="{0}" href="{0}.xhtml" media-type="application/xhtml+xml"/>"#,
                name(k)
            )
        })
        .chain(
            (files.iter().enumerate())
                .map(|(k, (href, _))| format!(r#"<item id="f{k}" href="{href}" media-type="image/png"/>"#)),
        )
        .collect();
    let spine: String = (0..chapters.len())
        .map(|k| format!(r#"<itemref idref="{}"/>"#, name(k)))
        .collect();
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">{id}</dc:identifier><dc:title>{id}</dc:title><dc:language>en</dc:language></metadata><manifest>{manifest}</manifest><spine>{spine}</spine></package>"#
    );
    let container = br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let mut all: Vec<(String, Vec<u8>)> = vec![
        ("META-INF/container.xml".into(), container.to_vec()),
        ("content.opf".into(), opf.into_bytes()),
    ];
    for (k, body) in chapters.iter().enumerate() {
        all.push((format!("{}.xhtml", name(k)), page(body).into_bytes()));
    }
    all.extend(files.into_iter().map(|(href, bytes)| (href.to_owned(), bytes)));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    for (name, body) in all {
        zip.start_file(name, stored).unwrap();
        zip.write_all(&body).unwrap();
    }
    zip.finish().unwrap().into_inner().leak()
}

/// A book of two chapters: the first with a good image and one whose decode panics (a test-only
/// trailer, `ook_layout::PANICS_THE_DECODER`), the second with text.
fn book_with_a_panicking_image() -> &'static [u8] {
    let panics = [image_png(40, 40, [0, 0, 255]), ook_layout::PANICS_THE_DECODER.to_vec()].concat();
    epub(
        "panicking-image",
        &[
            r#"<p>Before.</p><div><img src="good.png"/></div><div><img src="panics.png"/></div><p>After.</p>"#,
            "<p>The next chapter.</p>",
        ],
        vec![("good.png", image_png(40, 40, [200, 0, 200])), ("panics.png", panics)],
    )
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
        ook_core::Theme::Day.colors().0,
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

/// The accessibility shape of a page with images (#184): each image with an `alt` is an `image`
/// node labelled with it, an image in a link is a `link` node labelled with its `alt` (or, with
/// none, by where it goes: #218), an image with an empty `alt` or none has no node, and each sits
/// among the text layers where it is in the text, the last after the last layer: an image in a
/// paragraph's lines after its paragraph, but one on its first line (a drop cap, and the "star"
/// on a one-line paragraph) before it (#186, decision 8 on #216). The next chapter's image, on a
/// mounted neighbour, isn't in the tree.
#[test]
fn a11y_image_page() {
    let book = epub(
        "image-labels",
        &[
            r#"<h1>Plates</h1><p>Before the plate.</p><div><img src="plate.png" alt="A green plate"/></div><p>A line with an ornament<img src="ornament.png" alt=""/> in it, and one with no alt<img src="ornament.png"/>, and a <img src="ornament.png" alt="star"/> in it.</p><p><a href="b.xhtml"><img src="plate.png" alt="To the next chapter"/></a></p><p>After the link.</p><p><img src="ornament.png" alt="W"/>ith a drop cap, a paragraph long enough to run onto a second line of the page, where it goes on and on for a while longer still.</p><p>A link with no words: <a href="https://example.org/plates"><img src="ornament.png"/></a></p><div><img src="ornament.png" alt="A tail-piece"/></div>"#,
            r#"<p>The next chapter.</p><div><img src="plate.png" alt="On the next page"/></div>"#,
        ],
        vec![
            ("plate.png", image_png(120, 60, [0, 160, 0])),
            ("ornament.png", image_png(12, 12, [200, 0, 200])),
        ],
    );
    // The chrome is in the tree (#198): its build stamp pinned, as `testing::services` pins it.
    let services = Services {
        build_stamp: Some(testing::STAMP),
        ..Services::compiled_in(book)
    };
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    let book = rt.state.book().expect("a book");
    assert_eq!(book.pages().len(), 1, "the chapter is one page");
    assert!(!book.pages_of(1).is_empty(), "the next chapter is laid out");
    assert!(
        rt.presented("page-1-0").is_some(),
        "the next chapter's first page is mounted"
    );
    ook_testkit::assert_json_golden(
        "crates/ook-ui/tests/golden/a11y/image_page.json",
        &rt.accessibility_json(),
    );
}

/// Two image links on a page, the first at its top (#184): a tap on each, at its middle and near
/// its bottom, opens its own link. The text layer after an image link starts below it, the
/// page's first layer too, so no layer is over the link.
#[test]
fn image_links_follow_their_own_from_the_page_top() {
    let book = epub(
        "image-links",
        &[
            r#"<p><a href="https://example.com/one"><img src="plate.png" alt="One"/></a></p><p>Between.</p><p><a href="https://example.com/two"><img src="plate.png" alt="Two"/></a></p><p>After.</p>"#,
        ],
        vec![("plate.png", image_png(120, 60, [0, 160, 0]))],
    );
    let mut rt = testing::headless(Services::compiled_in(book), (800.0, 600.0), 2.0);
    settle(&mut rt);
    let book = rt.state.book().expect("a book");
    // In window points: the page sits below the chrome (#198).
    let [ox, oy] = testing::page_origin(&rt);
    let rects: Vec<[f32; 4]> = (book.pages()[0].images.iter())
        .map(|i| [ox + i.rect[0], oy + i.rect[1], i.rect[2], i.rect[3]])
        .collect();
    assert_eq!(rects.len(), 2, "{rects:?}");
    for (&[x, y, w, h], href) in rects.iter().zip(["https://example.com/one", "https://example.com/two"]) {
        for at in [y + h * 0.5, y + h - 2.0] {
            rt.touch(1, TouchPhase::Started, x + w * 0.5, at, 0.0);
            rt.frame(0.05);
            rt.touch(1, TouchPhase::Ended, x + w * 0.5, at, 0.05);
            settle(&mut rt);
            assert_eq!(rt.take_url_requests(), [href], "at {at} on {href}");
            // Past Rune's double-press window: the next tap on this link is a tap of its own, not
            // the second of a double tap (#227).
            rt.frame(1.0);
        }
    }
}

/// Links on different Rune elements tapped one right after the other (#236's review): Rune pairs
/// only presses on the same element (`PressRun`), so the second is no double tap, and opens its
/// own link, though it lands within the multi-tap slop and window of the first. Two paragraphs'
/// links are two elements (an image link is a third kind: its own); a paragraph's links share
/// the paragraph's text, so a quick tap on the second is Rune's double press and opens nothing
/// (a mouse's too). A second tap on the same link is the double tap's (#227).
#[test]
fn links_on_different_elements_tapped_quickly_each_open() {
    let book = epub(
        "adjacent-links",
        &[
            r#"<p><a href="https://example.com/one">one</a></p><p><a href="https://example.com/two">two</a></p><p><a href="https://example.com/three">three</a><a href="https://example.com/four">four</a></p>"#,
        ],
        vec![],
    );
    let fresh = || {
        let mut rt = testing::headless(Services::compiled_in(book), (800.0, 600.0), 2.0);
        settle(&mut rt);
        rt
    };
    let mut rt = fresh();
    let links = rt.state.book().expect("a book").pages()[0].links.clone();
    let [ox, oy] = testing::page_origin(&rt);
    // Just inside a link's left or right edge, mid-line.
    let edge = |name: &str, right: bool| {
        let href = format!("https://example.com/{name}");
        let [x, y, w, h] = links.iter().find(|r| r.href == href).expect("a link").fragments[0].rect;
        (ox + x + if right { w - 1.0 } else { 1.0 }, oy + y + h * 0.5)
    };
    let press = |rt: &mut Rt, mouse: bool, at: (f32, f32)| {
        if mouse {
            rt.pointer_move(at.0, at.1);
            rt.pointer_down(at.0, at.1);
            rt.frame(0.05);
            rt.pointer_up(at.0, at.1);
        } else {
            rt.touch(1, TouchPhase::Started, at.0, at.1, 0.0);
            rt.frame(0.05);
            rt.touch(1, TouchPhase::Ended, at.0, at.1, 0.05);
        }
        rt.frame(0.1);
        rt.take_url_requests()
    };
    let open = |name: &str| vec![format!("https://example.com/{name}")];
    // A finger: its two taps within the slop (40 pt) of each other, one paragraph apart.
    let (one, two) = (edge("one", false), edge("two", false));
    assert!((one.0 - two.0).hypot(one.1 - two.1) <= 40.0, "{one:?} {two:?}");
    assert_eq!(press(&mut rt, false, one), open("one"));
    assert_eq!(press(&mut rt, false, two), open("two"));
    assert_eq!(press(&mut rt, false, two), Vec::<String>::new(), "the same link twice");
    // Within a paragraph: Rune's double press, whichever pointer. Taps 2 pt apart for both.
    for mouse in [false, true] {
        let mut rt = fresh();
        let (three, four) = (edge("three", true), edge("four", false));
        assert!((three.0 - four.0).abs() <= 3.0, "{three:?} {four:?}");
        assert_eq!(press(&mut rt, mouse, three), open("three"), "mouse {mouse}");
        assert_eq!(press(&mut rt, mouse, four), Vec::<String>::new(), "mouse {mouse}");
    }
}

/// Two image links one above the other, 14 pt apart, tapped one right after the other (#236's
/// review): each image is an element of its own, so the second tap is no double press and opens
/// its own link. The same link twice is the double tap's: it opens once.
#[test]
fn adjacent_image_links_tapped_quickly_each_open() {
    let book = epub(
        "image-link-pair",
        &[
            r#"<p><a href="https://example.com/one"><img src="strip.png" alt="One"/></a></p><p><a href="https://example.com/two"><img src="strip.png" alt="Two"/></a></p>"#,
        ],
        vec![("strip.png", image_png(60, 14, [0, 160, 0]))],
    );
    let mut rt = testing::headless(Services::compiled_in(book), (800.0, 600.0), 2.0);
    settle(&mut rt);
    let images = rt.state.book().expect("a book").pages()[0].images.clone();
    assert_eq!(images.len(), 2, "{images:?}");
    let [ox, oy] = testing::page_origin(&rt);
    let centres: Vec<(f32, f32)> = images
        .iter()
        .map(|i| (ox + i.rect[0] + i.rect[2] * 0.5, oy + i.rect[1] + i.rect[3] * 0.5))
        .collect();
    let gap = (centres[1].0 - centres[0].0).hypot(centres[1].1 - centres[0].1);
    assert!(gap <= 40.0, "the taps are within a finger's multi-tap slop: {gap}");
    for (at, want) in [(centres[0], Some("one")), (centres[1], Some("two")), (centres[1], None)] {
        rt.touch(1, TouchPhase::Started, at.0, at.1, 0.0);
        rt.frame(0.05);
        rt.touch(1, TouchPhase::Ended, at.0, at.1, 0.05);
        rt.frame(0.1);
        let want: Vec<String> = want.map(|n| format!("https://example.com/{n}")).into_iter().collect();
        assert_eq!(rt.take_url_requests(), want, "at {at:?}");
    }
}

/// An image link that opens its paragraph, with text after it on that line (#218): a tap on it
/// follows it. It stays after its paragraph's layer in the page's children, which are Rune's
/// hit-testing order as well as the accessibility order, so the layer isn't over it (a drop cap
/// that isn't a link goes before its paragraph: `drop_cap_reads_before_its_paragraph`).
#[test]
fn image_link_opening_its_paragraph_takes_its_taps() {
    let mut rt = testing::headless(
        Services {
            spine: Some(5),
            ..testing::fixture_services("images.epub")
        },
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    let book = rt.state.book().expect("a book");
    let page = &book.pages()[book.current()];
    let [ox, oy] = testing::page_origin(&rt);
    let links: Vec<_> = (page.images.iter())
        .filter_map(|i| Some((i.link?, i.rect, i.opens_block.is_some())))
        .map(|(region, [x, y, w, h], first)| (page.links[region].href.clone(), [ox + x, oy + y, w, h], first))
        .collect();
    assert_eq!(links.len(), 4, "{links:?}");
    // The link into the book last: it leaves the page. (The `ftp` one opens nothing: Rune
    // refuses the scheme, `unsupported_scheme_opens_nothing`.)
    let links = links.into_iter().filter(|(href, ..)| !href.starts_with("ftp:"));
    let (inside, outside): (Vec<_>, Vec<_>) = links.partition(|(href, ..)| href == "figures.xhtml");
    for (href, [x, y, w, h], opens) in outside.into_iter().chain(inside) {
        assert!(opens, "{href} doesn't open its paragraph");
        let (x, y) = (x + w * 0.5, y + h * 0.5);
        rt.touch(1, TouchPhase::Started, x, y, 0.0);
        rt.frame(0.05);
        rt.touch(1, TouchPhase::Ended, x, y, 0.05);
        settle(&mut rt);
        if href == "figures.xhtml" {
            let spine = rt.state.book().and_then(|b| b.spine_index());
            assert_eq!(spine, Some(1), "{href}");
        } else {
            assert_eq!(rt.take_url_requests(), [href.as_str()], "{href}");
        }
        // Past Rune's double-tap window: each tap is a first tap.
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }
}
