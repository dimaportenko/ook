use std::path::{Path, PathBuf};

use ook_testkit::{GoldenError, Goldens, Image, Mode, Tolerance};
use serde_json::json;
use tempfile::TempDir;

/// A 4×4 opaque image, every pixel `rgb`.
fn solid(rgb: [u8; 3]) -> Image {
    Image::from_fn(4, 4, |_, _| [rgb[0], rgb[1], rgb[2], 255])
}

/// `base` with pixel (1, 2) replaced by `rgba`.
fn with_pixel(base: &Image, rgba: [u8; 4]) -> Image {
    Image::from_fn(base.width, base.height, |x, y| {
        if (x, y) == (1, 2) { rgba } else { base.pixel(x, y) }
    })
}

struct Setup {
    _dir: TempDir,
    golden: PathBuf,
    out: PathBuf,
}

impl Setup {
    fn new(file: &str) -> Setup {
        let dir = TempDir::new().unwrap();
        let golden = dir.path().join("golden").join(file);
        let out = dir.path().join("target");
        Setup { _dir: dir, golden, out }
    }
    fn compare(&self) -> Goldens {
        Goldens::new(Mode::Compare, &self.out)
    }
    fn bless(&self) -> Goldens {
        Goldens::new(Mode::Bless, &self.out)
    }
}

const EXACT: Tolerance = Tolerance {
    channel: 0,
    max_fraction: 0.0,
};

fn read_png(path: &Path) -> Image {
    Image::read_png(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn png_matching_the_golden_passes() {
    let s = Setup::new("page.png");
    let img = solid([250, 247, 240]);
    s.bless().check_png(&s.golden, &img, EXACT).unwrap();
    s.compare().check_png(&s.golden, &img, EXACT).unwrap();
}

#[test]
fn png_within_the_channel_tolerance_passes() {
    let s = Setup::new("page.png");
    let golden = solid([100, 100, 100]);
    s.bless().check_png(&s.golden, &golden, EXACT).unwrap();
    let close = with_pixel(&golden, [102, 98, 100, 255]);
    let tol = Tolerance {
        channel: 2,
        max_fraction: 0.0,
    };
    s.compare().check_png(&s.golden, &close, tol).unwrap();
}

#[test]
fn png_within_the_differing_fraction_passes() {
    let s = Setup::new("page.png");
    let golden = solid([100, 100, 100]);
    s.bless().check_png(&s.golden, &golden, EXACT).unwrap();
    // One pixel of sixteen (6.25%) is far off.
    let one_off = with_pixel(&golden, [0, 0, 0, 255]);
    let tol = Tolerance {
        channel: 0,
        max_fraction: 0.07,
    };
    s.compare().check_png(&s.golden, &one_off, tol).unwrap();
}

#[test]
fn png_beyond_tolerance_fails_and_writes_a_diff_image() {
    let s = Setup::new("page.png");
    let golden = solid([100, 100, 100]);
    s.bless().check_png(&s.golden, &golden, EXACT).unwrap();
    let one_off = with_pixel(&golden, [100, 160, 100, 255]);
    let tol = Tolerance {
        channel: 2,
        max_fraction: 0.05,
    };

    let err = s.compare().check_png(&s.golden, &one_off, tol).unwrap_err();
    let GoldenError::Pixels {
        differing,
        total,
        diff,
        actual,
        ..
    } = &err
    else {
        panic!("expected a pixel mismatch, got {err}");
    };
    assert_eq!((*differing, *total), (1, 16));
    assert!(diff.starts_with(&s.out) && actual.starts_with(&s.out), "{err}");
    assert!(
        err.to_string().contains(&diff.display().to_string()),
        "the message names the diff: {err}"
    );

    // The diff marks the differing pixel red and no other.
    let diff = read_png(diff);
    assert_eq!((diff.width, diff.height), (4, 4));
    assert_eq!(diff.pixel(1, 2), [255, 0, 0, 255]);
    assert_ne!(diff.pixel(0, 0), [255, 0, 0, 255]);
    // The actual image is kept beside it, for blessing by hand.
    assert_eq!(read_png(actual), one_off);
    // And the golden is untouched.
    assert_eq!(read_png(&s.golden), golden);
}

#[test]
fn png_of_another_size_fails() {
    let s = Setup::new("page.png");
    s.bless().check_png(&s.golden, &solid([1, 2, 3]), EXACT).unwrap();
    let wide = Image::from_fn(5, 4, |_, _| [1, 2, 3, 255]);
    let loose = Tolerance {
        channel: 255,
        max_fraction: 1.0,
    };
    let err = s.compare().check_png(&s.golden, &wide, loose).unwrap_err();
    assert!(
        matches!(
            err,
            GoldenError::Size {
                golden: (4, 4),
                actual: (5, 4),
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn a_missing_golden_fails_and_says_how_to_bless() {
    let s = Setup::new("page.png");
    let err = s.compare().check_png(&s.golden, &solid([0, 0, 0]), EXACT).unwrap_err();
    assert!(matches!(err, GoldenError::Missing { .. }), "{err}");
    assert!(err.to_string().contains("OOK_BLESS=1"), "{err}");
    assert!(!s.golden.exists());
}

#[test]
fn bless_writes_a_missing_png_golden() {
    let s = Setup::new("nested/page.png");
    let img = solid([9, 8, 7]);
    s.bless().check_png(&s.golden, &img, EXACT).unwrap();
    assert_eq!(read_png(&s.golden), img);
}

#[test]
fn bless_rewrites_a_mismatched_png_golden() {
    let s = Setup::new("page.png");
    s.bless().check_png(&s.golden, &solid([0, 0, 0]), EXACT).unwrap();
    let new = solid([200, 0, 0]);
    s.compare().check_png(&s.golden, &new, EXACT).unwrap_err();

    s.bless().check_png(&s.golden, &new, EXACT).unwrap();
    assert_eq!(read_png(&s.golden), new);
    s.compare().check_png(&s.golden, &new, EXACT).unwrap();
}

#[test]
fn json_equal_to_the_golden_passes_whatever_its_formatting() {
    let s = Setup::new("tree.json");
    std::fs::create_dir_all(s.golden.parent().unwrap()).unwrap();
    std::fs::write(
        &s.golden,
        r#"{"role":"document","children":[{"role":"heading","level":1}]}"#,
    )
    .unwrap();
    let actual = json!({ "children": [{ "level": 1, "role": "heading" }], "role": "document" });
    s.compare().check_json(&s.golden, &actual).unwrap();
}

#[test]
fn json_that_differs_fails_and_writes_the_actual_value() {
    let s = Setup::new("tree.json");
    s.bless()
        .check_json(&s.golden, &json!({ "label": "Page 1 of 9" }))
        .unwrap();
    let actual = json!({ "label": "Page 2 of 9" });

    let err = s.compare().check_json(&s.golden, &actual).unwrap_err();
    let GoldenError::Json { actual: written, .. } = &err else {
        panic!("expected a JSON mismatch, got {err}");
    };
    assert!(written.starts_with(&s.out));
    let back: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(written).unwrap()).unwrap();
    assert_eq!(back, actual);
    assert!(
        err.to_string().contains("Page 2 of 9"),
        "the message shows the difference: {err}"
    );
}

#[test]
fn bless_rewrites_a_json_golden_pretty_printed() {
    let s = Setup::new("tree.json");
    s.bless().check_json(&s.golden, &json!({ "a": 1 })).unwrap();
    s.bless().check_json(&s.golden, &json!({ "a": 2 })).unwrap();
    assert_eq!(std::fs::read_to_string(&s.golden).unwrap(), "{\n  \"a\": 2\n}\n");
    s.compare().check_json(&s.golden, &json!({ "a": 2 })).unwrap();
}

#[test]
fn bless_mode_comes_from_ook_bless() {
    assert_eq!(Mode::from_var(Some("1")), Mode::Bless);
    assert_eq!(Mode::from_var(Some("true")), Mode::Bless);
    assert_eq!(Mode::from_var(None), Mode::Compare);
    assert_eq!(Mode::from_var(Some("")), Mode::Compare);
    assert_eq!(Mode::from_var(Some("0")), Mode::Compare);
}
