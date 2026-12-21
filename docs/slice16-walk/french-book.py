#!/usr/bin/env python3
"""Writes the slice-16 walk's French book (#390, for #391): `french-book.py OUT.epub`.

Abridged from the first chapter of Voltaire's *Candide* (1759, public domain), in modern spelling, as a small
reflowable EPUB 3. Its language is only in the OPF's `dc:language`: no `xml:lang` anywhere, so a French voice here means the last step of the voice's ladder works
(spec #385, decision 7). It replaces *Sous le vent*, whose text is inside SVG pages, where Ook doesn't draw it (#402).

The same bytes every run. A re-import is matched by source path, so importing it again from the same path adds nothing.
"""

import sys
import zipfile

TITLE = "Candide, chapitre premier"

PARAGRAPHS = [
    "Il y avait en Westphalie, dans le château de monsieur le baron de Thunder-ten-tronckh, un jeune garçon à qui la "
    "nature avait donné les mœurs les plus douces. Sa physionomie annonçait son âme. Il avait le jugement assez "
    "droit, avec l’esprit le plus simple ; c’est, je crois, pour cette raison qu’on le nommait Candide.",
    "Les anciens domestiques de la maison soupçonnaient qu’il était fils de la sœur de monsieur le baron et d’un bon "
    "et honnête gentilhomme du voisinage, que cette demoiselle ne voulut jamais épouser parce qu’il n’avait pu prouver "
    "que soixante et onze quartiers, et que le reste de son arbre généalogique avait été perdu par l’injure du temps.",
    "Monsieur le baron était un des plus puissants seigneurs de la Westphalie, car son château avait une porte et des "
    "fenêtres. Sa grande salle même était ornée d’une tapisserie. Tous les chiens de ses basses-cours composaient une "
    "meute dans le besoin ; ses palefreniers étaient ses piqueurs ; le vicaire du village était son grand aumônier. "
    "Ils l’appelaient tous monseigneur, et ils riaient quand il faisait des contes.",
    "Le précepteur Pangloss était l’oracle de la maison, et le petit Candide écoutait ses leçons avec toute la bonne "
    "foi de son âge et de son caractère.",
]

XML = '<?xml version="1.0" encoding="UTF-8"?>\n'
HTML = XML + '<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">'

CONTAINER = XML + (
    '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles>'
    '<rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>'
)
OPF = XML + (
    '<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">'
    '<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">'
    '<dc:identifier id="id">ook-slice16-walk-candide</dc:identifier>'
    f"<dc:title>{TITLE}</dc:title><dc:creator>Voltaire</dc:creator><dc:language>fr</dc:language>"
    "<dc:rights>Public domain</dc:rights>"
    '<meta property="dcterms:modified">2026-12-22T00:00:00Z</meta></metadata>'
    '<manifest><item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/>'
    '<item id="c1" href="chapitre-1.xhtml" media-type="application/xhtml+xml"/></manifest>'
    '<spine><itemref idref="c1"/></spine></package>'
)
NAV = (
    f"{HTML}<head><title>{TITLE}</title></head><body>"
    f'<nav epub:type="toc"><ol><li><a href="chapitre-1.xhtml">{TITLE}</a></li></ol></nav></body></html>'
)
CHAPTER = (
    f"{HTML}<head><title>{TITLE}</title></head><body><h1>{TITLE}</h1>"
    + "".join(f"<p>{p}</p>" for p in PARAGRAPHS)
    + "</body></html>"
)


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit("usage: french-book.py OUT.epub")
    files = [
        ("mimetype", "application/epub+zip"),
        ("META-INF/container.xml", CONTAINER),
        ("EPUB/package.opf", OPF),
        ("EPUB/nav.xhtml", NAV),
        ("EPUB/chapitre-1.xhtml", CHAPTER),
    ]
    with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_STORED) as z:
        for name, text in files:
            # A fixed date (ZipInfo's default, 1980), so the bytes don't change between runs.
            z.writestr(zipfile.ZipInfo(name), text.encode("utf-8"))


if __name__ == "__main__":
    main()
