# Ook

The native rewrite of the Ook EPUB reader. The EPUB vocabulary (**publication**, **spine**, **content document**, **ToC**, **fragment**, override layer) is inherited unchanged from `ook-reader`'s `docs/glossary.md`. This file holds the terms the native reader adds or sharpens.

## Language

**Book engine**:
Whatever turns a **content document**, under the current reading settings, into a sequence of **pages**. The reader-owned engine is the only one for now. A full-fidelity engine is a possible future alternative.
_Avoid_: Renderer, layout engine, webview

**Page**:
One laid-out screenful of a **content document**, produced by a **book engine**, holding the text it shows and where each character sits. It is distinct from a *page number*, which is always derived and never stored.
_Avoid_: Screen, view, column
