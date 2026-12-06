//! PNG and JSON goldens, re-blessed with `OOK_BLESS=1`.

use std::fmt;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Whether a golden check compares against the golden or rewrites it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Compare,
    /// Write the result as the new golden, and pass.
    Bless,
}

impl Mode {
    /// `Bless` when `OOK_BLESS` is set to anything but empty or `0`.
    pub fn from_env() -> Mode {
        Mode::from_var(std::env::var("OOK_BLESS").ok().as_deref())
    }

    /// [`Mode::from_env`] for a given value of `OOK_BLESS`.
    pub fn from_var(value: Option<&str>) -> Mode {
        match value.map(str::trim) {
            None | Some("") | Some("0") => Mode::Compare,
            Some(_) => Mode::Bless,
        }
    }
}

/// How far a PNG may stray from its golden and still pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    /// A pixel differs when any channel (R, G, B or A) is more than this far from the golden's.
    pub channel: u8,
    /// The check fails when more than this fraction (0.0–1.0) of the pixels differ.
    pub max_fraction: f64,
}

impl Default for Tolerance {
    /// Loose enough for antialiasing noise across machines, tight enough to catch a moved line.
    fn default() -> Self {
        Tolerance {
            channel: 2,
            max_fraction: 0.001,
        }
    }
}

/// An RGBA8 image, rows top to bottom, not premultiplied.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Image({}×{})", self.width, self.height)
    }
}

impl Image {
    /// Panics when `rgba` isn't `width × height × 4` bytes.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Image {
        assert_eq!(
            rgba.len(),
            width as usize * height as usize * 4,
            "RGBA buffer size for {width}×{height}"
        );
        Image { width, height, rgba }
    }

    pub fn from_fn(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            for x in 0..width {
                rgba.extend_from_slice(&f(x, y));
            }
        }
        Image { width, height, rgba }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.rgba[i..i + 4].try_into().unwrap()
    }

    /// Reads any 8-bit PNG (grey, RGB, palette, with or without alpha) as RGBA8.
    pub fn read_png(path: &Path) -> Result<Image, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut decoder = png::Decoder::new(BufReader::new(file));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let mut buf = vec![0; reader.output_buffer_size().ok_or("PNG too large")?];
        let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::Rgb => buf
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[r, g, b]| [r, g, b, 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => buf.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return Err("indexed PNG was not expanded".into()),
        };
        Ok(Image::new(info.width, info.height, rgba))
    }

    pub fn write_png(&self, path: &Path) -> Result<(), String> {
        create_parent(path)?;
        let file = File::create(path).map_err(|e| e.to_string())?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&self.rgba).map_err(|e| e.to_string())
    }
}

/// Why a golden check failed.
#[derive(Debug)]
pub enum GoldenError {
    /// There's no golden yet (and the mode isn't `Bless`).
    Missing {
        golden: PathBuf,
    },
    /// The PNG has another size than its golden. The actual image is written to `actual`.
    Size {
        golden: (u32, u32),
        actual: (u32, u32),
        actual_path: PathBuf,
    },
    /// More pixels than allowed differ beyond the channel tolerance. `diff` marks them red over
    /// a faded copy of the golden, and `actual` holds the image that was checked.
    Pixels {
        golden: PathBuf,
        differing: usize,
        total: usize,
        tolerance: Tolerance,
        diff: PathBuf,
        actual: PathBuf,
    },
    /// The JSON value differs from its golden. `actual` holds it, pretty-printed.
    Json {
        golden: PathBuf,
        expected: String,
        found: String,
        actual: PathBuf,
    },
    Io(String),
}

impl fmt::Display for GoldenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GoldenError::Missing { golden } => {
                write!(
                    f,
                    "no golden at {}; run with OOK_BLESS=1 (`just bless`) to write it",
                    golden.display()
                )
            }
            GoldenError::Size {
                golden,
                actual,
                actual_path,
            } => write!(
                f,
                "image is {}×{}, golden is {}×{}; actual written to {}",
                actual.0,
                actual.1,
                golden.0,
                golden.1,
                actual_path.display()
            ),
            GoldenError::Pixels {
                golden,
                differing,
                total,
                tolerance,
                diff,
                actual,
            } => write!(
                f,
                "{differing} of {total} pixels ({:.3}%) differ from {} by more than {} per channel \
                 (allowed: {:.3}%); diff image: {}; actual: {}; re-bless with OOK_BLESS=1 if the change is intended",
                *differing as f64 * 100.0 / *total as f64,
                golden.display(),
                tolerance.channel,
                tolerance.max_fraction * 100.0,
                diff.display(),
                actual.display()
            ),
            GoldenError::Json {
                golden,
                expected,
                found,
                actual,
            } => write!(
                f,
                "JSON differs from {}; actual written to {}; re-bless with OOK_BLESS=1 if the change is intended\n\
                 --- golden\n{expected}\n+++ actual\n{found}",
                golden.display(),
                actual.display()
            ),
            GoldenError::Io(e) => write!(f, "golden I/O: {e}"),
        }
    }
}

impl std::error::Error for GoldenError {}

/// Golden checks with an explicit [`Mode`] and output directory for failure artefacts.
#[derive(Clone, Debug)]
pub struct Goldens {
    mode: Mode,
    out: PathBuf,
}

impl Goldens {
    /// `mode`, writing diff and actual files under `out`.
    pub fn new(mode: Mode, out: impl Into<PathBuf>) -> Goldens {
        Goldens { mode, out: out.into() }
    }

    /// The mode from `OOK_BLESS`, writing failure artefacts to `target/golden-diffs/`.
    pub fn from_env() -> Goldens {
        Goldens::new(Mode::from_env(), crate::target_dir().join("golden-diffs"))
    }

    /// Compares `actual` with the PNG at `golden`, or writes it there in `Bless` mode.
    pub fn check_png(&self, golden: &Path, actual: &Image, tolerance: Tolerance) -> Result<(), GoldenError> {
        if self.mode == Mode::Bless {
            return actual.write_png(golden).map_err(GoldenError::Io);
        }
        if !golden.exists() {
            return Err(GoldenError::Missing {
                golden: golden.to_owned(),
            });
        }
        let expected = Image::read_png(golden).map_err(|e| GoldenError::Io(format!("{}: {e}", golden.display())))?;
        let actual_path = self.artefact(golden, "actual.png");
        if (expected.width, expected.height) != (actual.width, actual.height) {
            actual.write_png(&actual_path).map_err(GoldenError::Io)?;
            return Err(GoldenError::Size {
                golden: (expected.width, expected.height),
                actual: (actual.width, actual.height),
                actual_path,
            });
        }
        let differs = |i: usize| {
            let (a, b) = (&expected.rgba[i * 4..i * 4 + 4], &actual.rgba[i * 4..i * 4 + 4]);
            a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > tolerance.channel)
        };
        let total = expected.width as usize * expected.height as usize;
        let differing = (0..total).filter(|&i| differs(i)).count();
        if differing as f64 <= tolerance.max_fraction * total as f64 {
            return Ok(());
        }
        let diff = Image::from_fn(expected.width, expected.height, |x, y| {
            let i = y as usize * expected.width as usize + x as usize;
            if differs(i) {
                [255, 0, 0, 255]
            } else {
                let [r, g, b, _] = expected.pixel(x, y);
                let luma = (r as u32 * 3 + g as u32 * 6 + b as u32) / 10;
                let faded = (luma / 3 + 170) as u8;
                [faded, faded, faded, 255]
            }
        });
        let diff_path = self.artefact(golden, "diff.png");
        diff.write_png(&diff_path).map_err(GoldenError::Io)?;
        actual.write_png(&actual_path).map_err(GoldenError::Io)?;
        Err(GoldenError::Pixels {
            golden: golden.to_owned(),
            differing,
            total,
            tolerance,
            diff: diff_path,
            actual: actual_path,
        })
    }

    /// Compares `actual` with the JSON at `golden` as values (so formatting and key order don't
    /// matter), or writes it there pretty-printed in `Bless` mode.
    pub fn check_json(&self, golden: &Path, actual: &Value) -> Result<(), GoldenError> {
        let pretty = pretty_json(actual);
        if self.mode == Mode::Bless {
            create_parent(golden).map_err(GoldenError::Io)?;
            return std::fs::write(golden, pretty).map_err(|e| GoldenError::Io(e.to_string()));
        }
        if !golden.exists() {
            return Err(GoldenError::Missing {
                golden: golden.to_owned(),
            });
        }
        let text = std::fs::read_to_string(golden).map_err(|e| GoldenError::Io(e.to_string()))?;
        let expected: Value =
            serde_json::from_str(&text).map_err(|e| GoldenError::Io(format!("{}: {e}", golden.display())))?;
        if &expected == actual {
            return Ok(());
        }
        let actual_path = self.artefact(golden, "actual.json");
        create_parent(&actual_path).map_err(GoldenError::Io)?;
        std::fs::write(&actual_path, &pretty).map_err(|e| GoldenError::Io(e.to_string()))?;
        Err(GoldenError::Json {
            golden: golden.to_owned(),
            expected: pretty_json(&expected),
            found: pretty,
            actual: actual_path,
        })
    }

    /// `<out>/<golden file stem>.<suffix>`.
    fn artefact(&self, golden: &Path, suffix: &str) -> PathBuf {
        let stem = golden
            .file_stem()
            .map_or_else(|| "golden".into(), |s| s.to_string_lossy());
        self.out.join(format!("{stem}.{suffix}"))
    }
}

/// Panics unless `actual` matches the PNG golden at `golden` within `tolerance`. With
/// `OOK_BLESS=1` it writes `actual` there instead. A relative `golden` is taken from the
/// workspace root, found at run time (see [`in_workspace`]).
pub fn assert_png_golden(golden: impl AsRef<Path>, actual: &Image, tolerance: Tolerance) {
    if let Err(e) = Goldens::from_env().check_png(&in_workspace(golden.as_ref()), actual, tolerance) {
        panic!("{e}");
    }
}

/// Panics unless `actual` equals the JSON golden at `golden`. With `OOK_BLESS=1` it writes
/// `actual` there instead, pretty-printed. A relative `golden` is taken from the workspace root,
/// as in [`assert_png_golden`].
pub fn assert_json_golden(golden: impl AsRef<Path>, actual: &Value) {
    if let Err(e) = Goldens::from_env().check_json(&in_workspace(golden.as_ref()), actual) {
        panic!("{e}");
    }
}

/// `path` under the [`workspace_root`](crate::workspace_root) of the checkout the tests run in
/// (unchanged when absolute). Goldens are named this way, not with `env!("CARGO_MANIFEST_DIR")`:
/// cargo can reuse a test build from another checkout's `target/`, and the compile-time path
/// then names that checkout, maybe a removed worktree (#96).
fn in_workspace(path: &Path) -> PathBuf {
    crate::workspace_root().join(path)
}

fn pretty_json(value: &Value) -> String {
    let mut s = serde_json::to_string_pretty(value).expect("a JSON value serializes");
    s.push('\n');
    s
}

fn create_parent(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => std::fs::create_dir_all(dir).map_err(|e| e.to_string()),
        _ => Ok(()),
    }
}
