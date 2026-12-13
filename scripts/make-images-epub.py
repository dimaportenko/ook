#!/usr/bin/env python3
"""Builds fixtures/images.epub (#182, #218): the images fixture. Run from the repo root:

    python3 scripts/make-images-epub.py

The text is from Project Gutenberg's Pride and Prejudice (public domain). The images are made here,
each one solid colour so a pixel test knows what it should see: PNGs written by hand (zlib), and
JPEGs converted from them with macOS's `sips`. The zip's dates are fixed, so a rebuild gives the
same bytes.
"""

import os
import struct
import subprocess
import tempfile
import zipfile
import zlib

OUT = "fixtures/images.epub"
DATE = (2026, 12, 11, 0, 0, 0)


def png(width, height, rgb):
    """A solid `rgb` PNG, `width` × `height`."""
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    row = b"\x00" + bytes(rgb) * width
    raw = row * height
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def jpeg(width, height, rgb):
    """A solid `rgb` JPEG, through `sips`."""
    with tempfile.TemporaryDirectory() as d:
        src, dst = os.path.join(d, "in.png"), os.path.join(d, "out.jpg")
        with open(src, "wb") as f:
            f.write(png(width, height, rgb))
        subprocess.run(
            ["sips", "-s", "format", "jpeg", "-s", "formatOptions", "high", src, "--out", dst],
            check=True,
            capture_output=True,
        )
        with open(dst, "rb") as f:
            return f.read()


def broken_png():
    """A PNG whose header reads (120 × 80) but whose pixels don't: the IDAT is cut short."""
    whole = png(120, 80, (90, 90, 90))
    idat = whole.index(b"IDAT")
    return whole[: idat + 20]


XHTML = """<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en">
<head><title>{title}</title><link rel="stylesheet" type="text/css" href="../css/book.css"/></head>
<body>
{body}
</body>
</html>
"""

P1 = (
    "It is a truth universally acknowledged, that a single man in possession of a good fortune, "
    "must be in want of a wife."
)
P2 = (
    "However little known the feelings or views of such a man may be on his first entering a "
    "neighbourhood, this truth is so well fixed in the minds of the surrounding families, that he "
    "is considered as the rightful property of some one or other of their daughters."
)
P3 = (
    "“My dear Mr. Bennet,” said his lady to him one day, “have you heard that "
    "Netherfield Park is let at last?” Mr. Bennet replied that he had not."
)
P4 = (
    "“But it is,” returned she; “for Mrs. Long has just been here, and she told me "
    "all about it.” Mr. Bennet made no answer. “Do not you want to know who has taken "
    "it?” cried his wife impatiently. “You want to tell me, and I have no objection to "
    "hearing it.” This was invitation enough."
)

COVER = """<div class="cover">
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" version="1.1" width="100%" height="100%" viewBox="0 0 400 600" preserveAspectRatio="xMidYMid meet">
<image width="400" height="600" xlink:href="../images/cover.jpg"/>
</svg>
</div>"""

FIGURES = f"""<h1>Chapter I.</h1>
<p>{P1}</p>
<p class="centre"><img src="../images/figure.png" alt="A green figure"/></p>
<p>Mr. Bennet<img src="../images/ornament.png" alt=""/> was so odd a mixture of quick parts, sarcastic humour, reserve, and caprice.</p>
<p>{P2}<img class="floated" src="../images/float.png" alt="A floated plate"/>The experience of three-and-twenty years had been insufficient to make his wife understand his character.</p>
<div><img class="half" src="../images/figure.png" alt="Half the column"/></div>
<div class="right"><img src="../images/figure.png" width="150" height="50" alt="Sized by its attributes"/></div>
<div><img src="../images/drawing.svg" alt="A drawing"/></div>
<div><svg xmlns="http://www.w3.org/2000/svg" width="80" height="40" viewBox="0 0 80 40"><rect x="0" y="0" width="80" height="40" fill="#ff8000"/></svg></div>
<p>{P3}</p>
<div><img src="../images/broken.png" alt="A broken image"/></div>
<div><img src="../images/missing.png" alt="An image that isn't there"/></div>
<video src="../media/clip.mp4" controls="controls"><p>Your reader can’t play this video.</p></video>
<audio src="../media/clip.mp3" controls="controls">Your reader can’t play this sound.</audio>
<p>{P4}</p>"""

TALL = f"""<p>{P1}</p>
<div><img src="../images/tall.png" alt="A plate taller than the page"/></div>
<p>{P3}</p>"""

BOTTOM = "\n".join(f"<p>{p}</p>" for p in [P2, P4, P2, P4, P2, P4, P2, P3]) + """
<div><img src="../images/figure.png" alt="A figure at the foot of the page"/></div>
<p>""" + P1 + "</p>"

PLATE = """<div class="plate"><img src="../images/plate.svg" alt="A plate"/></div>"""

# #218: a drop cap (a small image that opens its paragraph, read before the paragraph), an image
# later in a paragraph's lines and one mid-line in a one-line paragraph (read after their
# paragraphs), an image alone on its paragraph's first line before a `<br/>` (read before the
# paragraph: #230's review), and an image link with no `alt` to each kind of target, each opening
# its paragraph (labelled by where it goes: the web site's host, the address, the chapter's title,
# and anything else as written; a link stays after its paragraph, which would otherwise take its
# taps).
LINKS = (
    """<p><img class="initial" src="../images/initial.png" alt="I"/>t is a truth universally """
    """acknowledged, that a single man in possession of a good fortune, must be in want of a wife.</p>
<p>"""
    + P2
    + """ <img src="../images/ornament.png" alt="A star"/> The end of the paragraph.</p>
<p>A short line with an <img src="../images/ornament.png" alt="MID"/> icon.</p>
<p><img src="../images/ornament.png" alt="LINEONLY"/><br/>A caption under the image.</p>
<p><a href="https://Example.org/longbourn"><img src="../images/link.png"/></a> a web site.</p>
<p><a href="mailto:name%40example.org"><img src="../images/link.png" alt=""/></a> an address.</p>
<p><a href="figures.xhtml"><img src="../images/link.png"/></a> a chapter.</p>
<p><a href="ftp://example.org/netherfield.txt"><img src="../images/link.png"/></a> anything else.</p>"""
)

CSS = """p { margin: 0 0 0.5em 0; }
.centre { text-align: center; }
.right { text-align: right; }
.floated { float: right; }
.half { width: 50%; }
.initial { height: 2em; }
"""

PLATE_SVG = """<?xml version="1.0" encoding="utf-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" version="1.1" width="400" height="300" viewBox="0 0 400 300">
<title>A plate</title>
<image width="400" height="300" xlink:href="plate.jpg"/>
</svg>
"""

DRAWING_SVG = """<?xml version="1.0" encoding="utf-8"?>
<svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="120" height="60" viewBox="0 0 120 60">
<rect x="0" y="0" width="120" height="60" fill="#0050c8"/>
</svg>
"""

DOCUMENTS = [
    ("cover", "Cover", COVER),
    ("figures", "Chapter I", FIGURES),
    ("tall", "A tall plate", TALL),
    ("bottom", "At the foot of a page", BOTTOM),
    ("plate", "A plate", PLATE),
    ("links", "Image links", LINKS),
]


def opf():
    items = "\n".join(
        f'<item id="{name}" href="text/{name}.xhtml" media-type="application/xhtml+xml"'
        + (' properties="svg"' if name == "cover" else "")
        + "/>"
        for name, _, _ in DOCUMENTS
    )
    spine = "\n".join(f'<itemref idref="{name}"/>' for name, _, _ in DOCUMENTS)
    return f"""<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid" xml:lang="en">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="uid">urn:uuid:5e1f3c62-182a-4d3e-9b1e-0f7a3c1d1820</dc:identifier>
<dc:title>Images</dc:title>
<dc:language>en</dc:language>
<dc:creator>Jane Austen</dc:creator>
<meta property="dcterms:modified">2026-12-11T00:00:00Z</meta>
<meta name="cover" content="cover-image"/>
</metadata>
<manifest>
<item id="nav" href="text/nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
{items}
<item id="css" href="css/book.css" media-type="text/css"/>
<item id="cover-image" href="images/cover.jpg" media-type="image/jpeg" properties="cover-image"/>
<item id="figure-png" href="images/figure.png" media-type="image/png"/>
<item id="ornament-png" href="images/ornament.png" media-type="image/png"/>
<item id="float-png" href="images/float.png" media-type="image/png"/>
<item id="tall-png" href="images/tall.png" media-type="image/png"/>
<item id="broken-png" href="images/broken.png" media-type="image/png"/>
<item id="plate-svg" href="images/plate.svg" media-type="image/svg+xml"/>
<item id="plate-jpg" href="images/plate.jpg" media-type="image/jpeg"/>
<item id="drawing-svg" href="images/drawing.svg" media-type="image/svg+xml"/>
<item id="initial-png" href="images/initial.png" media-type="image/png"/>
<item id="link-png" href="images/link.png" media-type="image/png"/>
</manifest>
<spine>
{spine}
</spine>
</package>
"""


NAV = """<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en">
<head><title>Contents</title></head>
<body><nav epub:type="toc"><ol>
<li><a href="cover.xhtml">Cover</a></li>
<li><a href="figures.xhtml">Chapter I</a></li>
<li><a href="tall.xhtml">A tall plate</a></li>
<li><a href="bottom.xhtml">At the foot of a page</a></li>
<li><a href="plate.xhtml">A plate</a></li>
<li><a href="links.xhtml">Image links</a></li>
</ol></nav></body>
</html>
"""

CONTAINER = """<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="epub/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>
"""


def main():
    files = [
        ("META-INF/container.xml", CONTAINER),
        ("epub/content.opf", opf()),
        ("epub/text/nav.xhtml", NAV),
        ("epub/css/book.css", CSS),
    ]
    files += [(f"epub/text/{name}.xhtml", XHTML.format(title=title, body=body)) for name, title, body in DOCUMENTS]
    files += [
        ("epub/images/cover.jpg", jpeg(400, 600, (230, 120, 20))),
        ("epub/images/figure.png", png(300, 100, (0, 160, 0))),
        ("epub/images/ornament.png", png(12, 12, (200, 0, 200))),
        ("epub/images/float.png", png(200, 100, (220, 200, 0))),
        ("epub/images/tall.png", png(100, 2000, (0, 0, 255))),
        ("epub/images/broken.png", broken_png()),
        ("epub/images/plate.svg", PLATE_SVG),
        ("epub/images/plate.jpg", jpeg(400, 300, (0, 128, 128))),
        ("epub/images/drawing.svg", DRAWING_SVG),
        ("epub/images/initial.png", png(32, 32, (160, 0, 0))),
        ("epub/images/link.png", png(40, 20, (0, 90, 200))),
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
