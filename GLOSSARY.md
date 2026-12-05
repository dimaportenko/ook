# Ook

The native rewrite of the Ook EPUB reader. The EPUB vocabulary (**publication**, **spine**, **content document**, **ToC**, **fragment**, override layer) is inherited unchanged from `ook-reader`'s `docs/glossary.md`. This file holds the terms the native reader adds or sharpens.

## Language

**Book engine**:
Whatever turns a **content document**, under the current reading settings, into a sequence of **pages**. The reader-owned engine is the only one for now. A full-fidelity engine is a possible future alternative.
_Avoid_: Renderer, layout engine, webview

**Page**:
One laid-out screenful of a **content document**, produced by a **book engine**, holding the text it shows and where each character sits. It is distinct from a *page number*, which is always derived and never stored.
_Avoid_: Screen, view, column

## Reading position

**Text anchor**:
A place in a **content document** that doesn't depend on layout: an element and a character offset into that element's source text. It survives any change of window size, font or **reading settings**.
_Avoid_: Selector, locator, CFI, bookmark

**Reading position**:
Where the reader is in a **publication**: a spine item plus the **text anchor** of the first character of the **page** they're on. Only navigation moves it; re-pagination never does. The page number is always derived from it, never stored. A **landing** that waited for its chapter commits the place it aimed at instead: the chapter's start for a turn onto its first page, or the target's own anchor for a jump.
_Avoid_: Progress, location, current page

**Page strip**:
The pages of the whole **publication** in spine order, one after another, as the reader turns through them. Only the current chapter and its two neighbours are laid out at any time; the rest of the strip is laid out as the reader nears it.
_Avoid_: Scroller, carousel, book-wide pagination

**Spot**:
A **page** in the **page strip**: a spine item and the page's index in that **content document**'s pages. It's what's on screen, derived from layout, unlike the **reading position**.
_Avoid_: Page number, location

**Landing**:
Where a **page turn** or a jump ends up. When its chapter isn't laid out yet the landing is *awaited*: the old page stays on screen (a page newly mounted while a resize's re-layout is in flight may be blank for that moment, #76), turns made meanwhile add to it, and it lands once the chapter is laid out.
_Avoid_: Pending navigation, seek

**Page turn**:
Moving the **reading position** one **page** forward or back. A turn that crosses into the next or previous **content document** is the same kind of turn as one inside a chapter; there is no separate chapter transition.
_Avoid_: Chapter transition, swipe (a swipe is one way to ask for a turn)

**Link region**:
The part of a **page** a link covers, with the link's target as the book wrote it. A link split across lines or pages has one region on each. Tapping a link region follows the link, and that wins over a **page turn** tap.
_Avoid_: Hotspot, hit area

## Styling a content document

**Style layer**:
One of three tiers that decide how a **content document** looks, from weakest to strongest: **RS defaults**, **author styles**, **reading settings**.
_Avoid_: Stylesheet origin, override layer (ook-reader's name for the top tier)

**RS defaults**:
The reader's own baseline styles for every element (what a heading, a blockquote or a list looks like before the book says anything). They lose to **author styles**.
_Avoid_: UA stylesheet, normalize

**Author styles**:
The styles the publication ships, in its stylesheets and `style` attributes, reduced to the properties the reader honours.
_Avoid_: Publisher CSS, book CSS

**Reading settings**:
The reader's choices (theme, font, size, line height, margins), which always win on every **reader-owned property**.
_Avoid_: User CSS, preferences

**Theme**:
The **reading setting** that picks the colours (Day, Sepia or Night). It paints the whole app, not just the book: library, settings and reader chrome all follow it, and the system's light or dark mode does not.
_Avoid_: Appearance, colour scheme, dark mode

**Reader-owned property**:
A style property only **reading settings** control. Font family, line height, text and background colour, page margins and body font size are reader-owned, and **author styles** for them are ignored.
_Avoid_: Locked property

## The block model

**Block**:
One vertical unit of a **content document** as the **book engine** sees it. It is either a **container block**, a **text block**, a **replaced block** or a rule.
_Avoid_: Box, node, element

**Container block**:
A **block** that holds other blocks and contributes only edges: margins, padding, borders, list numbering. A blockquote or a list is a container block.
_Avoid_: Wrapper, section

**Text block**:
A **block** holding one flow of styled text, laid out as lines. It is the only block a **page** break can split.
_Avoid_: Paragraph (a text block need not be a `p`)

**Replaced block**:
A **block** whose content is an image rather than text, such as an `img` or an SVG.
_Avoid_: Media block, figure

## Asking about a passage

**Passage**:
The text the reader selected and hands to a **chat**, always from a single **page**. It is never stored or highlighted. Once it's sent, the selection goes away.
_Avoid_: Quote, excerpt, highlight

**Prompt template**:
The wording that turns a **passage** into the first message of a **chat**. It can name the book's title, author and chapter. There is one global template, and a **publication** may override it with its own.
_Avoid_: Prompt, preset, instruction

**Chat**:
One conversation with a model about one or more **passages**. It lasts only while the chat panel is open. Closing the panel ends it, and there's no chat history.
_Avoid_: Thread, session, conversation history
