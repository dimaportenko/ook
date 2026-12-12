#!/usr/bin/env python3
"""Assembles crates/ook-ui/NOTICES.txt (#170, #206) from cargo-about's JSON and the committed pieces.

    python3 -I scripts/notices.py <cargo-about.json> <out>

The file has four parts, in this order: the fonts the reader bundles (each face's name-table
copyright line, ID 0, and trademark line, ID 7, beside its licence file, verbatim), hyphenation
(notices/hyphenation.txt), the assets Rune bundles (notices/rune-assets.txt, Inter's licence read
from Rune's checkout), and every Rust crate in Cargo.lock (cargo-about's licence groups).

The guard, crates/ook-ui/tests/app/notices.rs, reads the output against Cargo.lock, the font files
and the hypher features. The line formats it reads ("Files: ...", "hypher language: ...",
"* name version") are written here.
"""
import glob
import json
import os
import struct
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FONTS = os.path.join(ROOT, "crates/ook-layout/fonts")

# family, the faces' file stem, its licence file in FONTS.
FAMILIES = [
    ("Literata", "Literata", "OFL.txt"),
    ("IBM Plex Mono", "IBMPlexMono", "IBMPlexMono-OFL.txt"),
    ("Source Sans 3", "SourceSans3", "SourceSans3-OFL.txt"),
    ("Fira Sans", "FiraSans", "FiraSans-OFL.txt"),
    ("Charter", "Charter", "Charter-License.txt"),
]

RULE = "=" * 72


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read().replace("\r\n", "\n").strip("\n")


def name_records(path):
    """The font's name table as {name ID: string}, from its English Windows record when it has one,
    else its Macintosh Roman one."""
    with open(path, "rb") as f:
        data = f.read()
    (tables,) = struct.unpack(">H", data[4:6])
    table = None
    for i in range(tables):
        tag, _, offset, length = struct.unpack(">4sIII", data[12 + 16 * i : 28 + 16 * i])
        if tag == b"name":
            table = data[offset : offset + length]
    assert table is not None, f"{path}: no name table"
    _, count, storage = struct.unpack(">HHH", table[:6])
    windows, mac = {}, {}
    for i in range(count):
        platform, _, language, name_id, length, offset = struct.unpack(">6H", table[6 + 12 * i : 18 + 12 * i])
        raw = table[storage + offset : storage + offset + length]
        if platform == 3 and language == 0x409:
            windows[name_id] = raw.decode("utf-16-be")
        elif platform == 1 and language == 0:
            mac[name_id] = raw.decode("mac_roman")
    return {**mac, **windows}


def fonts_part():
    used = set()
    blocks = []
    for family, stem, licence in FAMILIES:
        files = sorted(
            os.path.basename(p) for p in glob.glob(os.path.join(FONTS, stem + "-*.ttf"))
        )
        assert files, f"no faces for {family}"
        used.add(licence)
        lines = [f"Font: {family}", f"  Files: {', '.join(files)}"]
        for label, name_id in (("Copyright", 0), ("Trademark", 7)):
            seen = []
            for file in files:
                text = name_records(os.path.join(FONTS, file)).get(name_id)
                if text and text not in seen:
                    seen.append(text)
            for text in seen:
                lines.append(f"  {label} (name table, ID {name_id}): {text}")
        lines += [f"  Licence ({licence}, verbatim):", "", read(os.path.join(FONTS, licence))]
        blocks.append("\n".join(lines))
    on_disk = {os.path.basename(p) for p in glob.glob(os.path.join(FONTS, "*.txt"))}
    assert on_disk == used, f"licence files not in FAMILIES: {sorted(on_disk - used)}"
    every_ttf = {os.path.basename(p) for p in glob.glob(os.path.join(FONTS, "*.ttf"))}
    listed = {f for _, stem, _ in FAMILIES for f in (os.path.basename(p) for p in glob.glob(os.path.join(FONTS, stem + "-*.ttf")))}
    assert every_ttf == listed, f"fonts not in FAMILIES: {sorted(every_ttf - listed)}"
    head = (
        "Fonts\n\nThe reader bundles these faces (crates/ook-layout/fonts). Each is unmodified: "
        "the copyright and trademark lines are the ones in the font file's own name table, and its "
        "licence file follows, verbatim."
    )
    return head + "\n\n" + "\n\n".join(blocks)


def rune_root():
    meta = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--offline", "--locked"],
            cwd=ROOT, check=True, capture_output=True, text=True,
        ).stdout
    )
    manifest = next(p["manifest_path"] for p in meta["packages"] if p["name"] == "rune")
    return os.path.dirname(os.path.dirname(os.path.dirname(manifest)))


def rune_part(rune):
    inter = read(os.path.join(rune, "crates/rune/assets/Inter-LICENSE.txt"))
    return read(os.path.join(ROOT, "notices/rune-assets.txt")).replace("{inter}", inter)


def crates_part(about, rune):
    rune_licence = read(os.path.join(rune, "LICENSE"))
    groups = []
    for lic in about["licenses"]:
        text = lic["text"].replace("\r\n", "\n").strip("\n")
        buckets = {}
        for use in lic["used_by"]:
            crate = use["crate"]
            if crate["source"] is None:
                continue  # our own crates
            key = text
            if lic["source_path"] is None and crate["source"].startswith("git+https://github.com/anomalyco/rune"):
                # cargo-about found no file and used the SPDX text, which names no holder: Rune's
                # own LICENSE does.
                key = rune_licence if lic["id"] == "MIT" else text
            buckets.setdefault(key, []).append(crate)
        for body, crates in buckets.items():
            groups.append((lic["name"], lic["id"], body, crates))
    # The same text under the same licence is one group, however cargo-about split it.
    merged = {}
    for name, ident, body, crates in groups:
        merged.setdefault((ident, body), (name, []))[1].extend(crates)
    out = []
    for (ident, body), (name, crates) in sorted(
        merged.items(), key=lambda kv: (kv[0][0], sorted((c["name"], c["version"]) for c in kv[1][1])[0])
    ):
        crates = sorted({(c["name"], c["version"]): c for c in crates}.values(), key=lambda c: (c["name"], c["version"]))
        lines = [f"Licence: {name} ({ident})", "", "Used by:"]
        lines += [f"* {c['name']} {c['version']}" for c in crates]
        lines += ["", body]
        out.append("\n".join(lines))
    head = (
        "Rust crates\n\nEvery crate in Cargo.lock, grouped by the licence text it ships (a crate "
        "that offers a choice of licences is listed under its MIT text where it has one). Generated "
        "by cargo-about; see `just notices`."
    )
    return head + "\n\n" + "\n\n".join(out)


def main():
    about = json.load(open(sys.argv[1], encoding="utf-8"))
    rune = rune_root()
    parts = [
        "Ook: third-party notices\n\nOok is built from the software, fonts and data below. Each "
        "part keeps the copyright and licence text its author asked to be kept with it.",
        fonts_part(),
        read(os.path.join(ROOT, "notices/hyphenation.txt")),
        rune_part(rune),
        crates_part(about, rune),
    ]
    text = ("\n\n" + RULE + "\n\n").join(parts)
    text = "\n".join(line.rstrip() for line in text.split("\n"))
    with open(sys.argv[2], "w", encoding="utf-8", newline="\n") as f:
        f.write(text.strip("\n") + "\n")


main()
