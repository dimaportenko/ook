//! PROTOTYPE checks for the Rune-free layout half of the spike.
use std::time::Instant;
use ook_layout_spike::*;

const XHTML: &str = include_str!("../../assets/red-headed-league.xhtml");
const FONTS: &[&[u8]] = &[
    include_bytes!("../../assets/fonts/SourceSerif4-Regular.ttf"),
    include_bytes!("../../assets/fonts/SourceSerif4-It.ttf"),
    include_bytes!("../../assets/fonts/SourceSerif4-Semibold.ttf"),
];

#[test]
fn chapter_parses_paginates_and_rasters() {
    let t0 = Instant::now();
    let mut ts = Typesetter::new(FONTS);
    let t_fonts = t0.elapsed();

    let t1 = Instant::now();
    let blocks = parse_chapter(XHTML).unwrap();
    let pages = ts.paginate(&blocks, &PageStyle::default());
    let t_layout = t1.elapsed();

    assert_eq!(blocks[0].kind, Kind::Heading);
    assert!(blocks[0].text.contains("RED-HEADED LEAGUE"), "{:?}", blocks[0].text);
    assert_eq!(blocks.iter().filter(|b| !b.spans.is_empty()).count() > 3, true);
    let chars: usize = blocks.iter().map(|b| b.text.chars().count()).sum();

    // Every char has a box; every page's text maps back to the source.
    for p in &pages {
        assert_eq!(p.text.chars().count(), p.rects.len());
        for s in &p.segs {
            assert_eq!(&p.text[s.page.clone()], &blocks[s.block].text[s.src.clone()]);
        }
    }

    let mut scx = RasterContext::new();
    let t2 = Instant::now();
    let (w, h, rgba) = raster(&pages[1], 2.0, [20, 20, 20], &mut scx);
    let t_raster = t2.elapsed();
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    assert!(rgba.chunks(4).filter(|p| p[3] > 0).count() > 10_000, "page 2 has ink");

    eprintln!(
        "family={:?} blocks={} chars={} pages={} | fonts {:?}, parse+layout+paginate {:?}, raster page@2x {:?} ({}x{})",
        ts.family(), blocks.len(), chars, pages.len(), t_fonts, t_layout, t_raster, w, h
    );
    eprintln!("page 2 starts: {:?}", &pages[1].text[..120.min(pages[1].text.len())]);
}
