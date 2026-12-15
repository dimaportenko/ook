//! The third-party notices guard (#170, #206): `NOTICES.txt` is generated (`just notices`, with
//! cargo-about, which needs the network), so this is the fast check that it's still whole. It
//! reads the crates the apps ship (`cargo tree`, offline), the font files and `ook-layout`'s
//! hypher features, and the notices the app embeds ([`ook_ui::NOTICES`]), with no network. A
//! shipped crate, a bundled font or a hyphenation pattern with no entry fails it, so none ships
//! without its notice. It's not legal advice (#170): it checks that every notice is there, not
//! that the notices are enough.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use ook_ui::NOTICES;

/// What ships (#260): each app crate, built for these targets. `scripts/notices.sh` gives
/// cargo-about the same crates and targets; keep the two in step (a difference fails the guard
/// as a missing or a stale entry). macOS is the host build `scripts/bundle-macos.sh` makes; iOS is
/// `apps/ios/build-rust.sh`'s device and simulator targets.
const APPS: &[(&str, &[&str])] = &[
    ("ook-macos", &["aarch64-apple-darwin"]),
    ("ook-ios", &["aarch64-apple-ios", "aarch64-apple-ios-sim"]),
];

fn root() -> PathBuf {
    ook_testkit::workspace_root()
}

/// The crates the apps ship: `(name, version)` for every registry or git package in each app's
/// normal dependencies, on its targets, with the features its build turns on (`cargo tree -e
/// normal`: no dev or build dependencies, and no features only those turn on). Our own crates
/// (path packages) aren't third-party and are left out. Offline and `--locked`: the sources are
/// the ones the build already fetched (a fresh checkout that never built for iOS needs one
/// `cargo fetch`).
fn shipped_crates() -> BTreeSet<(String, String)> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    // Both apps at once: each `cargo tree` takes ~0.2 s warm.
    let trees: Vec<_> = APPS
        .iter()
        .map(|(app, targets)| {
            let mut tree = Command::new(&cargo);
            tree.current_dir(root())
                .args(["tree", "--offline", "--locked", "-e", "normal", "--prefix", "none"])
                .args(["--format", "{p}", "-p", app]);
            for target in *targets {
                tree.args(["--target", target]);
            }
            let child = tree
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("cargo runs");
            (app, child)
        })
        .collect();
    let mut shipped = BTreeSet::new();
    for (app, child) in trees {
        let out = child.wait_with_output().expect("cargo tree finishes");
        assert!(
            out.status.success(),
            "`cargo tree -p {app}` failed (on a fresh checkout, run `cargo fetch` once): {}",
            String::from_utf8_lossy(&out.stderr)
        );
        // "name vX.Y.Z", then "(source)" for a git or path package, "(proc-macro)", "(*)".
        for line in String::from_utf8(out.stdout).unwrap().lines() {
            let mut words = line.split(' ');
            let (Some(name), Some(version)) = (words.next(), words.next().and_then(|v| v.strip_prefix('v'))) else {
                continue;
            };
            if words.next().is_some_and(|source| source.starts_with("(/")) {
                continue; // our own crates
            }
            shipped.insert((name.to_owned(), version.to_owned()));
        }
    }
    shipped
}

/// The crates the notices list: the `* name version` lines of its Rust crates part.
fn listed_crates() -> BTreeSet<(String, String)> {
    NOTICES
        .lines()
        .filter_map(|l| l.strip_prefix("* ")?.split_once(' '))
        // A licence's own text has lines that start with "* " (a box of asterisks); a crate's
        // version starts with a digit and ends the line.
        .filter(|(name, version)| {
            !name.is_empty() && version.starts_with(|c: char| c.is_ascii_digit()) && !version.contains(' ')
        })
        .map(|(name, version)| (name.to_owned(), version.to_owned()))
        .collect()
}

/// The notices list exactly the crates the apps ship (#260): every one has an entry, and nothing
/// else does (a dev-only, build-only or other-platform crate isn't shipped, so it isn't listed).
#[test]
fn notices_cover_every_shipped_crate() {
    let shipped = shipped_crates();
    assert!(
        shipped.len() > 200,
        "the apps' crates were read: {} crates",
        shipped.len()
    );
    let listed = listed_crates();
    let missing: Vec<_> = shipped.difference(&listed).collect();
    assert!(
        missing.is_empty(),
        "shipped crates with no notice (run `just notices`): {missing:?}"
    );
    // No entry prints a licence template's placeholder in a holder's place (an Apache text's own
    // "[yyyy]" appendix is fine): a crate whose file is the template, or has none, gets its Cargo
    // authors and repository (`scripts/notices.py`), and one with a real file is `clarify`d in
    // `notices/about.toml`.
    let crates_part = &NOTICES[NOTICES.find("\nRust crates\n").expect("the Rust crates part")..];
    for placeholder in ["<year>", "<owner>", "<copyright holders>"] {
        let at = crates_part.find(placeholder);
        assert!(
            at.is_none(),
            "a crate's notice prints the template's {placeholder}: {:?}",
            at.map(|i| &crates_part[i.saturating_sub(80)..i + 40])
        );
    }
    // A notice for a crate the apps no longer ship is stale, and the file is regenerated: the
    // notices are compiled into the apps, so an extra entry costs every binary its text (#274).
    let stale: Vec<_> = listed.difference(&shipped).collect();
    assert!(
        stale.is_empty(),
        "notices for crates the apps don't ship (run `just notices`): {stale:?}"
    );
}

/// The font files in the tree: `(file name, bytes)`.
pub(crate) fn font_files() -> Vec<(String, Vec<u8>)> {
    let dir = root().join("crates/ook-layout/fonts");
    let mut fonts = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("the fonts folder") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "ttf") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            fonts.push((name, std::fs::read(&path).unwrap()));
        }
    }
    fonts.sort();
    fonts
}

/// A string of the font's name table, `id`'s English record: Windows' if it has one, else
/// Macintosh Roman's. Read here from the bytes, apart from `scripts/notices.py`'s reader, so a
/// mistake in one shows as a mismatch with the other.
fn name_record(font: &[u8], id: u16) -> Option<String> {
    let u16_at = |at: usize| u16::from_be_bytes([font[at], font[at + 1]]);
    let u32_at = |at: usize| u32::from_be_bytes([font[at], font[at + 1], font[at + 2], font[at + 3]]) as usize;
    let tables = u16_at(4) as usize;
    let table = (0..tables).map(|i| 12 + 16 * i).find(|&r| &font[r..r + 4] == b"name")?;
    let name = u32_at(table + 8);
    let (count, storage) = (u16_at(name + 2) as usize, name + u16_at(name + 4) as usize);
    let (mut windows, mut mac) = (None, None);
    for i in 0..count {
        let r = name + 6 + 12 * i;
        let (platform, language, name_id, length, offset) = (
            u16_at(r),
            u16_at(r + 4),
            u16_at(r + 6),
            u16_at(r + 8) as usize,
            u16_at(r + 10) as usize,
        );
        if name_id != id {
            continue;
        }
        let raw = &font[storage + offset..storage + offset + length];
        if platform == 3 && language == 0x409 {
            let units: Vec<u16> = raw.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            windows = Some(String::from_utf16(&units).unwrap());
        } else if platform == 1 && language == 0 {
            // Macintosh Roman: ASCII, and the few high bytes the fonts' lines use are for the
            // Windows record to carry; a line with one is left to it.
            mac = raw.is_ascii().then(|| String::from_utf8(raw.to_vec()).unwrap());
        }
    }
    windows.or(mac)
}

/// Text as the notices keep it: a line's trailing space is not kept (`scripts/notices.py`), and
/// the outer blank lines are not part of a licence.
fn normal(text: &str) -> String {
    text.replace("\r\n", "\n")
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// Every bundled font file is listed, its name-table copyright line (ID 0) and trademark line
/// (ID 7) are there (Fira reserves "Fira" and Source Sans "Source" only in the former, #206), and
/// so is the text of every licence file beside the fonts.
#[test]
fn notices_carry_every_bundled_font() {
    let fonts = font_files();
    assert!(fonts.len() >= 20, "the fonts were read: {}", fonts.len());
    let listed: String = NOTICES
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("Files: "))
        .collect::<Vec<_>>()
        .join(", ");
    for (file, bytes) in &fonts {
        assert!(
            listed.split(", ").any(|f| f == file),
            "{file} is bundled and has no notice (run `just notices`)"
        );
        for (id, what) in [(0, "copyright"), (7, "trademark")] {
            if let Some(line) = name_record(bytes, id) {
                assert!(
                    NOTICES.contains(&line),
                    "{file}'s {what} line (name ID {id}) isn't in the notices: {line:?}"
                );
            } else {
                assert_ne!(id, 0, "{file} has no copyright line in its name table");
            }
        }
    }
    let dir = root().join("crates/ook-layout/fonts");
    let mut licences = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "txt") {
            let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            assert!(
                normal(NOTICES).contains(&normal(&text)),
                "{} isn't in the notices verbatim (run `just notices`)",
                path.display()
            );
            licences += 1;
        }
    }
    assert!(licences >= 5, "the licence files were read: {licences}");
}

/// The hyphenation languages `ook-layout` builds hypher with: its language features.
pub(crate) fn hypher_languages() -> Vec<String> {
    let manifest = std::fs::read_to_string(root().join("crates/ook-layout/Cargo.toml")).unwrap();
    let start = manifest.find("hypher = {").expect("the hypher dependency");
    let block = &manifest[start..];
    let features = &block[block.find("features = [").unwrap() + "features = [".len()..];
    let features = &features[..features.find(']').unwrap()];
    features
        .split(',')
        .filter_map(|f| f.trim().strip_prefix('"')?.strip_suffix('"'))
        .filter(|f| *f != "alloc")
        .map(str::to_owned)
        .collect()
}

/// Each hyphenation language hypher is built with (seven, #155) has its pattern file's entry, with a copyright
/// line and a licence, and hypher's own MIT notice is there (#170).
#[test]
fn notices_carry_every_hyphenation_pattern() {
    let languages = hypher_languages();
    assert!(!languages.is_empty(), "the hypher languages were read");
    for language in &languages {
        let head = format!("hypher language: {language}\n");
        let start = NOTICES
            .find(&head)
            .unwrap_or_else(|| panic!("{language}'s patterns have no entry (run `just notices`)"));
        // To the next pattern entry, or the end of the part.
        let rest = &NOTICES[start + head.len()..];
        let end = ["\nhypher language: ", "\n\n====="]
            .iter()
            .filter_map(|m| rest.find(m))
            .min()
            .unwrap_or(rest.len());
        let entry = &rest[..end];
        assert!(
            entry.contains("Pattern file: hyph-"),
            "{language}: no pattern file named"
        );
        assert!(entry.contains("Copyright"), "{language}: no copyright line");
        assert!(entry.contains("Licence"), "{language}: no licence");
        // Russian and Ukrainian: LPPL, and the line that these are the unmodified patterns (#170).
        if language == "russian" || language == "ukrainian" {
            assert!(entry.contains("(LPPL)"), "{language}: no LPPL line");
            assert!(
                entry.contains("unmodified hyph-utf8 patterns, compiled by hypher"),
                "{language}: no line saying they're the unmodified patterns"
            );
        }
    }
    assert!(
        NOTICES.contains("hypher (the crate): MIT licence"),
        "hypher's own notice is missing"
    );
}
