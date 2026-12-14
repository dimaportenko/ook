//! The third-party notices guard (#170, #206): `NOTICES.txt` is generated (`just notices`, with
//! cargo-about, which needs the network), so this is the fast check that it's still whole. It
//! reads `Cargo.lock`, the font files and `ook-layout`'s hypher features, and the notices the app
//! embeds ([`ook_ui::NOTICES`]), with no network and no tool. A crate, a bundled font or a
//! hyphenation pattern with no entry fails it, so none ships without its notice. It's not legal
//! advice (#170): it checks that every notice is there, not that the notices are enough.

use std::collections::BTreeSet;
use std::path::PathBuf;

use ook_ui::NOTICES;

/// The packages `Cargo.lock` lists but that no feature of any target builds: optional dependencies
/// of dependencies, locked by Cargo, found by no `cargo tree --workspace --all-features --target
/// all -i <name>` (each prints "nothing to print") and by cargo-about for the same reason. They
/// have no entry, and the guard says when one gets one (it must leave this list then).
const LOCKED_BUT_NEVER_BUILT: &[(&str, &str)] = &[
    ("euclid", "0.22.14"),
    ("lru-slab", "0.1.3"),
    ("objc2-cloud-kit", "0.2.2"),
    ("objc2-contacts", "0.2.2"),
    ("objc2-core-audio", "0.3.2"),
    ("objc2-core-audio-types", "0.3.2"),
    ("objc2-core-data", "0.2.2"),
    ("objc2-core-image", "0.2.2"),
    ("objc2-core-location", "0.2.2"),
    ("objc2-link-presentation", "0.2.2"),
    ("objc2-metal", "0.2.2"),
    ("objc2-quartz-core", "0.2.2"),
    ("objc2-symbols", "0.2.2"),
    ("objc2-uniform-type-identifiers", "0.2.2"),
    ("objc2-user-notifications", "0.2.2"),
    // quinn, its two crates, rand_pcg, lru-slab and tinyvec: reqwest's optional HTTP/3 and what it
    // alone pulls in (#247: ook-ai leaves it off).
    ("quinn", "0.11.12"),
    ("quinn-proto", "0.11.19"),
    ("quinn-udp", "0.5.16"),
    ("rand_pcg", "0.10.3"),
    ("termcolor", "1.4.1"),
    ("tinyvec", "1.13.3"),
];

fn root() -> PathBuf {
    ook_testkit::workspace_root()
}

/// The `[[package]]`s of `Cargo.lock` that come from a registry or git: `(name, version)`. The
/// workspace's own crates have no `source`.
fn locked_packages() -> BTreeSet<(String, String)> {
    let lock = std::fs::read_to_string(root().join("Cargo.lock")).expect("Cargo.lock");
    let mut packages = BTreeSet::new();
    for block in lock.split("[[package]]").skip(1) {
        let field = |name: &str| {
            block
                .lines()
                .find_map(|l| l.strip_prefix(name)?.strip_prefix(" = \"")?.strip_suffix('"'))
                .map(str::to_owned)
        };
        if let (Some(name), Some(version), Some(_source)) = (field("name"), field("version"), field("source")) {
            packages.insert((name, version));
        }
    }
    packages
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

/// Every package in `Cargo.lock` has an entry, but for the ones no build reaches (named above).
#[test]
fn notices_cover_every_locked_crate() {
    let locked = locked_packages();
    assert!(locked.len() > 400, "Cargo.lock was read: {} packages", locked.len());
    let listed = listed_crates();
    let exempt: BTreeSet<_> = LOCKED_BUT_NEVER_BUILT
        .iter()
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect();
    let missing: Vec<_> = locked.difference(&listed).filter(|p| !exempt.contains(*p)).collect();
    assert!(
        missing.is_empty(),
        "locked crates with no notice (run `just notices`): {missing:?}"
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
    // The exemptions stay honest: still locked, and still unlisted (a built crate has a notice).
    for p in &exempt {
        assert!(
            locked.contains(p),
            "{p:?} is no longer locked: drop it from the exemptions"
        );
        assert!(
            !listed.contains(p),
            "{p:?} has a notice now: drop it from the exemptions"
        );
    }
    // A notice for a crate the lock no longer has is stale, and the file is regenerated.
    let stale: Vec<_> = listed.difference(&locked).collect();
    assert!(
        stale.is_empty(),
        "notices for crates no longer locked (run `just notices`): {stale:?}"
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
