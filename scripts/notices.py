#!/usr/bin/env python3
"""Assembles crates/ook-ui/NOTICES.txt (#170, #206) from cargo-about's JSON and the committed pieces.

    python3 -I scripts/notices.py <out> <cargo-about.json>...

The file has four parts, in this order: the fonts the reader bundles (each face's name-table
copyright line, ID 0, and trademark line, ID 7, beside its licence file, verbatim), hyphenation
(notices/hyphenation.txt), the assets Rune bundles (notices/rune-assets.txt, Inter's licence read
from Rune's checkout), and every Rust crate the apps ship (cargo-about's licence groups, one JSON
per app crate, merged; #260).

The guard, crates/ook-ui/tests/app/notices.rs, reads the output against the apps' crates, the font
files and the hypher features. The line formats it reads ("Files: ...", "hypher language: ...",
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
# (A crate's own file can be the template too, as wayland-protocols-plasma's is.)
# Marks a licence text that is cargo-about's SPDX template (no file of the crate's own).
TEMPLATED = "\0templated\0"
PLACEHOLDERS = ("<year>", "<owner>", "<copyright holders>")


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


# Rune's `THIRD_PARTY_NOTICES.md` (read from its checkout, at the pinned rev) names the assets it
# bundles; notices/rune-assets.txt carries the ones Ook's builds have. RE-READ IT AT EACH RUNE BUMP
# and update rune-assets.txt (a new bundled font or bitmap set needs its notice).
def rune_part(rune):
    inter = read(os.path.join(rune, "crates/rune-text-fonts/assets/Inter-LICENSE.txt"))
    return read(os.path.join(ROOT, "notices/rune-assets.txt")).replace("{inter}", inter)


def holder(crate):
    """The holder line for a crate with no licence file of its own: its Cargo authors and
    repository (a crate with neither says so)."""
    authors = "; ".join(a.split(" <")[0] for a in crate.get("authors") or []) or "no authors in Cargo.toml"
    where = crate.get("repository") or crate.get("homepage") or "no repository in Cargo.toml"
    return f"Copyright holder (Cargo.toml authors): {authors}. Source: {where}"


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
            if lic["source_path"] is None or any(p in text for p in PLACEHOLDERS):
                if crate["source"].startswith("git+https://github.com/anomalyco/rune") and lic["id"] == "MIT":
                    # cargo-about found no file and used the SPDX text, which names no holder: Rune's
                    # own LICENSE does.
                    key = rune_licence
                else:
                    # The same, for any other crate: the SPDX template's placeholder line is dropped
                    # and the crate's own holder (its Cargo authors and repository) is printed under
                    # its entry. A crate with a file of its own belongs in about.toml's `clarify`.
                    key = TEMPLATED + text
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
        templated = body.startswith(TEMPLATED)
        body = body.removeprefix(TEMPLATED)
        lines = [f"Licence: {name} ({ident})", "", "Used by:"]
        for c in crates:
            lines.append(f"* {c['name']} {c['version']}")
            if templated:
                lines.append("  " + holder(c))
        if templated:
            # The template's "Copyright (c) <year> <owner>" line names nobody; the holders are
            # printed under each crate above.
            kept = [l for l in body.split("\n") if not any(p in l for p in PLACEHOLDERS)]
            body = "\n".join(kept).replace("MIT License Copyright (c)", "MIT License").lstrip("\n")
        lines += ["", body]
        out.append("\n".join(lines))
    head = (
        "Rust crates\n\nEvery crate the apps are built from, grouped by the licence text it ships (a "
        "crate that offers a choice of licences is listed under its MIT text where it has one). "
        "Generated by cargo-about; see `just notices`."
    )
    return head + "\n\n" + "\n\n".join(out)


def main():
    out, reports = sys.argv[1], sys.argv[2:]
    assert reports, "no cargo-about JSON given"
    # One report per app crate (#260); a crate both apps ship is in both, under the same text, and
    # crates_part's grouping lists it once.
    about = {"licenses": []}
    for report in reports:
        with open(report, encoding="utf-8") as f:
            about["licenses"] += json.load(f)["licenses"]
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
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write(text.strip("\n") + "\n")


main()
