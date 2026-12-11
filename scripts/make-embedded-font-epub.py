#!/usr/bin/env python3
"""Builds fixtures/embedded-font.epub (#183): the embedded-fonts fixture. Run from the repo root,
with fontTools and brotli installed (`pip install fonttools brotli`, in a venv):

    python3 scripts/make-embedded-font-epub.py <Pacifico-Regular.ttf>

The face is Pacifico (Copyright 2018 The Pacifico Project Authors), SIL Open Font License 1.1
with no Reserved Font Name, from https://github.com/google/fonts/tree/main/ofl/pacifico
(Pacifico-Regular.ttf, sha256 5b6c0d5334a7bf77dea52b975c5a0c408878c0f7115ed5b6fb151f634b7bf701).
It's a brush script, as unlike Literata as a face gets, so a golden shows at a glance which face
set a line. It's subset to the fixture's text and renamed "Ook Fixture Script", and its licence
goes in the EPUB (`EPUB/fonts/OFL.txt`) and beside the fixture (`fixtures/embedded-font-OFL.txt`).
Pacifico has `Ӄ` (U+04C3), which neither Literata nor IBM Plex Mono has: the character the
fallback-stack test reaches past `serif`.

The files: the face as WOFF2 obfuscated with IDPF's scheme, as WOFF, as TTF obfuscated with
Adobe's, as TTF with an `smcp` feature added (real small caps, renamed "Ook Fixture Caps"), a TTF
cut short (it sniffs as TrueType and doesn't parse), and the TTF listed in encryption.xml under an
algorithm only DRM reads. The text is from Project Gutenberg's Pride and Prejudice (public
domain). Timestamps are fixed, so a rebuild gives the same bytes.
"""

import hashlib
import io
import sys
import zipfile

from fontTools import subset
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.ttLib import TTFont

OUT = "fixtures/embedded-font.epub"
LICENCE_OUT = "fixtures/embedded-font-OFL.txt"
DATE = (2026, 12, 11, 0, 0, 0)
# The package's unique identifier: a UUID, so Adobe's key (its 16 bytes) exists too.
IDENTIFIER = "urn:uuid:5d1c3d7e-8a6b-4f2e-9c1d-0b7a6e5f4c3b"
# As the package writes it: wrapped, a newline and spaces inside it and around it, which both keys
# drop (IDPF's strips all whitespace; Adobe's reads the UUID's hex digits). rbook trims the ends
# only, so the whitespace inside is what reaches the keys.
IDENTIFIER_AS_WRITTEN = "\n    " + IDENTIFIER.replace("-4f2e-", "-\n    4f2e-") + "  \n"
# 2026-12-11 in the `head` table's seconds since 1904.
HEAD_TIME = 3_848_342_400

KHAKAS_KA = "Ӄ"

CSS = """/* Each face once per format (#183). */
@font-face { font-family: "Fixture WOFF2"; src: url(../fonts/script.woff2) format("woff2"); }
@font-face { font-family: "Fixture WOFF"; src: url("../fonts/script.woff") format("woff"); }
@font-face { font-family: 'Fixture Adobe'; font-weight: normal; font-style: normal; src: url(../fonts/script-adobe.ttf); }
@font-face { font-family: "Fixture Caps"; src: url(../fonts/caps.ttf) format("truetype"); }
@font-face { font-family: "Fixture Broken"; src: url(../fonts/broken.ttf); }
@font-face { font-family: "Fixture Second Source"; src: local("Pacifico"), url(../fonts/broken.ttf), url(../fonts/missing.ttf), url(../fonts/script.woff); }
@font-face { font-family: "Fixture DRM"; src: url(../fonts/drm.ttf); }
/* A family's faces by style and by weight: the italic and the bold are the other face. */
@font-face { font-family: "Fixture Styled"; src: url(../fonts/script.woff); }
@font-face { font-family: "Fixture Styled"; font-style: italic; src: url(../fonts/caps.ttf); }
@font-face { font-family: "Fixture Weighted"; src: url(../fonts/script.woff); }
@font-face { font-family: "Fixture Weighted"; font-weight: bold; src: url(../fonts/caps.ttf); }

body { margin: 0; }
p { margin: 0 0 0.6em 0; }
h1 { font-family: "Fixture WOFF2", serif; }
.woff2 { font-family: "Fixture WOFF2", serif; }
.woff { font-family: "Fixture WOFF"; }
.adobe { font-family: "Fixture Adobe"; }
.broken { font-family: "Fixture Broken", serif; }
.second { font-family: "Fixture Second Source"; }
.drm { font-family: "Fixture DRM"; }
.system { font-family: "Times New Roman", Times, "Fixture WOFF", serif; }
.stack { font-family: serif, "Fixture WOFF"; }
.sans { font-family: "Fixture Nowhere", sans-serif, "Fixture WOFF"; }
.mono { font-family: monospace, "Fixture WOFF"; }
.caps { font-family: "Fixture Caps"; font-variant: small-caps; }
.synth { font-family: "Fixture WOFF"; font-variant: small-caps; }
.late { font-family: "Fixture Late", serif; }
.inline { font-family: "Fixture Inline", serif; }
.styled { font-family: "Fixture Styled"; }
.weighted { font-family: "Fixture Weighted"; }
"""

# Only chapter 2 links this sheet: its face still registers at open, from the manifest.
LATE_CSS = """@font-face { font-family: "Fixture Late"; src: url(../fonts/script.woff); }
"""

XHTML = """<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en">
<head><title>{title}</title>{head}</head>
<body>
{body}
</body>
</html>
"""

CHAPTER_1 = f"""<h1>Chapter 1</h1>
<p class="woff2">It is a truth universally acknowledged, that a single man in possession of a good fortune, must be in want of a wife.</p>
<p class="woff">However little known the feelings or views of such a man may be on his first entering a neighbourhood,</p>
<p class="adobe">this truth is so well fixed in the minds of the surrounding families,</p>
<p class="second">that he is considered as the rightful property of some one or other of their daughters.</p>
<p class="broken">My dear Mr. Bennet, said his lady to him one day, have you heard that Netherfield Park is let at last?</p>
<p class="drm">Mr. Bennet replied that he had not.</p>
<p class="system">But it is, returned she; for Mrs. Long has just been here, and she told me all about it.</p>
<p class="stack">Mr. Bennet made no answer {KHAKAS_KA}.</p>
<p class="sans">Do not you want to know who has taken it {KHAKAS_KA}?</p>
<p class="mono">You want to tell me, and I have no objection to hearing it {KHAKAS_KA}.</p>
<p class="caps">This was invitation enough.</p>
<p class="synth">This was invitation enough.</p>
<p class="late">Why, my dear, you must know,</p>
<p class="inline">Mrs. Long says that Netherfield is taken by a young man of large fortune.</p>
<p class="styled">Upright, <i>but slanted</i>.</p>
<p class="weighted">Regular, <b>but heavy</b>.</p>
<p>In the reading font, <span class="woff">a script span</span>, and back.</p>
<ol class="woff"><li>A numbered item.</li></ol>"""

CHAPTER_2_HEAD = """<link rel="stylesheet" type="text/css" href="../css/late.css"/>
<style type="text/css">@font-face { font-family: "Fixture Inline"; src: url(../fonts/script.woff); }</style>"""

CHAPTER_2 = """<h1>Chapter 2</h1>
<p class="inline">Mr. Bennet was among the earliest of those who waited on Mr. Bingley.</p>
<p class="late">He had always intended to visit him.</p>
<p class="woff">One face: <b>made bold</b> and <i>made slanted</i>.</p>"""

LINK = '<link rel="stylesheet" type="text/css" href="../css/book.css"/>'

DOCUMENTS = [
    ("chapter-1", "Chapter 1", LINK, CHAPTER_1),
    ("chapter-2", "Chapter 2", LINK + CHAPTER_2_HEAD, CHAPTER_2),
]

FONTS = ["script.woff2", "script.woff", "script-adobe.ttf", "caps.ttf", "broken.ttf", "drm.ttf"]


def opf():
    items = [
        '<item id="nav" href="text/nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>',
        '<item id="css" href="css/book.css" media-type="text/css"/>',
        '<item id="late" href="css/late.css" media-type="text/css"/>',
        '<item id="ofl" href="fonts/OFL.txt" media-type="text/plain"/>',
    ]
    items += [f'<item id="{name}" href="text/{name}.xhtml" media-type="application/xhtml+xml"/>' for name, *_ in DOCUMENTS]
    for i, font in enumerate(FONTS):
        kind = "font/woff2" if font.endswith("woff2") else "font/woff" if font.endswith("woff") else "font/ttf"
        items.append(f'<item id="font{i}" href="fonts/{font}" media-type="{kind}"/>')
    spine = "".join(f'<itemref idref="{name}"/>' for name, *_ in DOCUMENTS)
    return f"""<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid" xml:lang="en">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="uid">{IDENTIFIER_AS_WRITTEN}</dc:identifier>
<dc:title>Embedded fonts</dc:title>
<dc:language>en</dc:language>
<meta property="dcterms:modified">2026-12-11T00:00:00Z</meta>
</metadata>
<manifest>
{chr(10).join(items)}
</manifest>
<spine>{spine}</spine>
</package>
"""


NAV = """<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head>
<body><nav epub:type="toc"><ol>
<li><a href="chapter-1.xhtml">Chapter 1</a></li>
<li><a href="chapter-2.xhtml">Chapter 2</a></li>
</ol></nav></body>
</html>
"""

CONTAINER = """<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>
"""


def encryption():
    entries = [
        ("EPUB/fonts/script.woff2", "http://www.idpf.org/2008/embedding"),
        ("EPUB/fonts/script-adobe.ttf", "http://ns.adobe.com/pdf/enc#RC"),
        ("EPUB/fonts/drm.ttf", "http://www.w3.org/2001/04/xmlenc#aes128-cbc"),
    ]
    data = "".join(
        f'<enc:EncryptedData><enc:EncryptionMethod Algorithm="{alg}"/>'
        f'<enc:CipherData><enc:CipherReference URI="{uri}"/></enc:CipherData></enc:EncryptedData>\n'
        for uri, alg in entries
    )
    return (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        '<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" '
        'xmlns:enc="http://www.w3.org/2001/04/xmlenc#">\n' + data + "</encryption>\n"
    )


def save(font, flavor=None):
    font.flavor = flavor
    out = io.BytesIO()
    font.save(out)
    return out.getvalue()


def renamed(font, family):
    for record in font["name"].names:
        if record.nameID in (1, 16):
            record.string = family
        elif record.nameID in (3, 4):
            record.string = f"{family} Regular"
        elif record.nameID == 6:
            record.string = family.replace(" ", "") + "-Regular"
    font["head"].created = HEAD_TIME
    font["head"].modified = HEAD_TIME
    font.recalcTimestamp = False
    return font


def subset_face(path, text):
    font = TTFont(path, recalcTimestamp=False)
    options = subset.Options()
    options.layout_features = ["kern", "liga", "calt"]
    options.name_IDs = ["*"]
    options.drop_tables += ["DSIG"]
    subsetter = subset.Subsetter(options)
    subsetter.populate(text=text)
    subsetter.subset(font)
    return renamed(font, "Ook Fixture Script")


def with_small_caps(font_bytes):
    """The face with an `smcp` feature: each lowercase letter by its capital."""
    font = TTFont(io.BytesIO(font_bytes), recalcTimestamp=False)
    cmap = font.getBestCmap()
    pairs = [(cmap[ord(c)], cmap[ord(c.upper())]) for c in "abcdefghijklmnopqrstuvwxyz" if ord(c) in cmap and ord(c.upper()) in cmap]
    rules = "\n".join(f"sub {lower} by {upper};" for lower, upper in pairs)
    addOpenTypeFeaturesFromString(font, f"languagesystem DFLT dflt;\nlanguagesystem latn dflt;\nfeature smcp {{\n{rules}\n}} smcp;\n", tables=["GSUB"])
    return save(renamed(font, "Ook Fixture Caps"))


def xor(data, key, length):
    head = bytes(b ^ key[i % len(key)] for i, b in enumerate(data[:length]))
    return head + data[length:]


def idpf(data):
    key = hashlib.sha1("".join(IDENTIFIER_AS_WRITTEN.split()).encode("utf-8")).digest()
    return xor(data, key, 1040)


def adobe(data):
    key = bytes.fromhex("".join(IDENTIFIER_AS_WRITTEN.split()).removeprefix("urn:uuid:").replace("-", ""))
    return xor(data, key, 1024)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    text = "".join(body for *_, body in DOCUMENTS) + "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ-\u2010"
    ttf = save(subset_face(sys.argv[1], text))
    woff = save(TTFont(io.BytesIO(ttf), recalcTimestamp=False), "woff")
    woff2 = save(TTFont(io.BytesIO(ttf), recalcTimestamp=False), "woff2")
    with open(LICENCE_OUT, "rb") as f:
        licence = f.read()
    files = [
        ("META-INF/container.xml", CONTAINER),
        ("META-INF/encryption.xml", encryption()),
        ("EPUB/package.opf", opf()),
        ("EPUB/text/nav.xhtml", NAV),
        ("EPUB/css/book.css", CSS),
        ("EPUB/css/late.css", LATE_CSS),
        ("EPUB/fonts/OFL.txt", licence),
        ("EPUB/fonts/script.woff2", idpf(woff2)),
        ("EPUB/fonts/script.woff", woff),
        ("EPUB/fonts/script-adobe.ttf", adobe(ttf)),
        ("EPUB/fonts/caps.ttf", with_small_caps(ttf)),
        ("EPUB/fonts/broken.ttf", ttf[:600]),
        ("EPUB/fonts/drm.ttf", ttf),
    ]
    files += [
        (f"EPUB/text/{name}.xhtml", XHTML.format(title=title, head=head, body=body))
        for name, title, head, body in DOCUMENTS
    ]
    with zipfile.ZipFile(OUT, "w") as z:
        z.writestr(zipfile.ZipInfo("mimetype", DATE), "application/epub+zip", zipfile.ZIP_STORED)
        for name, data in files:
            info = zipfile.ZipInfo(name, DATE)
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, data.encode("utf-8") if isinstance(data, str) else data)
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
