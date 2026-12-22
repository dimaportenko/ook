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
Where the reader is in a **publication**: a spine item plus the **text anchor** of the first character of the **page** they're on. Only navigation moves it; re-pagination never does. The page number is always derived from it, never stored. A **landing** that waited for its chapter commits the place it aimed at instead: the chapter's start for a turn onto its first page, or the target's own anchor for a jump. For a book in the **library** it's saved each time it moves, and the book opens on it.
_Avoid_: Progress, location, current page

**Page strip**:
The pages of the whole **publication** in spine order, one after another, as the reader turns through them. Only the current chapter and its two neighbours are laid out at any time; the rest of the strip is laid out as the reader nears it. Book-wide numbers exist (the **page count**, slice 14), but they come from a separate count: the strip itself still lays out only three chapters.
_Avoid_: Scroller, carousel, book-wide pagination

**Spot**:
A **page** in the **page strip**: a spine item and the page's index in that **content document**'s pages. It's what's on screen, derived from layout, unlike the **reading position**.
_Avoid_: Page number, location

**Page count**:
How many **pages** the whole **publication** has: real screens, every spine item laid out at the window's page under the **reading settings** (its layout key), counted in the background by a second engine (ADR-0008), and the page in its chapter each ToC entry lands on, from which each entry's book-wide page is derived for the ToC (slice 15). Kept in memory only, per layout key, and counted again each time the book opens; a change of size or typography drops it until it's counted again, a theme change keeps it. A page's book-wide number is derived from it and the **spot**, never stored.
_Avoid_: Page total, book length, pagination

**Folio**:
The quiet line centred under the **page**: the book-wide page and the page in the chapter (`124 of 380 · 9 of 12 in chapter`, at every width), or only the chapter part until the **page count** is in; a one-page chapter has no chapter part. "Chapter" here is the **content document**, so in a book whose ToC splits one file into several chapters it counts the file's pages. It becomes the **scrubber**'s button (slice 14).
_Avoid_: Page label, page number, footer

**Scrubber**:
The track that floats over the bottom of the **page** on **glass**, shown by a tap or click on the **folio**, for going to any page of the book: drag it or tap its track (slice 14, #362). Showing it never lays the page out again. It's a **surface** while shown. From the keyboard (#363) ⌥⌘G, or Return or Space on the focused **folio**, opens it with the focus on its slider, which ←/→, Page Up/Down, Home and End step as jumps that keep it shown, and Escape hides; VoiceOver sees an adjustable slider "Go to page".
_Avoid_: Slider, progress bar, seek bar

**Landing**:
Where a **page turn** or a jump ends up. When its chapter isn't laid out yet the landing is *awaited*: the old page stays on screen (a page newly mounted while a resize's re-layout is in flight may be blank for that moment, #76), turns made meanwhile add to it, and it lands once the chapter is laid out. A re-pagination (a resize, a typography change) lands on the reading position's page; after a typography change the old page's pixels stay over it until it's drawn (#204).
_Avoid_: Pending navigation, seek

**Page turn**:
Moving the **reading position** one **page** forward or back. A turn that crosses into the next or previous **content document** is the same kind of turn as one inside a chapter; there is no separate chapter transition.
_Avoid_: Chapter transition, swipe (a swipe is one way to ask for a turn)

**Link region**:
The part of a **page** a link covers, with the link's target as the book wrote it. A link has one region on each page it reaches, made of one piece per line it covers there. An image inside a link is a link region too. Tapping a link region follows the link, and that wins over a **page turn** tap. Activating one with VoiceOver follows it too, whatever is selected: that isn't a tap (#218).
_Avoid_: Hotspot, hit area

## The library

**Library**:
The reader's own books: the **managed copies** in the app's data folder and what's known about each (title, author, cover, when it was added and last opened, its **reading position**). It's also the screen that shows them as a grid of covers, where the app opens.
_Avoid_: Shelf, collection, bookshelf

**Import**:
Bringing a book picked in the system file picker into the **library** by copying it as a **managed copy**. Importing a file that's already there replaces its copy and keeps its place and **reading position**.
_Avoid_: Add (the button's name, not the act), upload, open

**Managed copy**:
The EPUB file the app owns for a book in the **library**, made by **import**. The file the user picked is never read again, so moving or deleting it changes nothing.
_Avoid_: Local copy, cached book, the book file

**Screen**:
What fills the window: the **library**, the book view or the Settings screen, one at a time. The Settings screen (#206) is reached from the gear in the library's header and goes back to it; it holds the Reader theme section (the **reading settings**' controls, as in the **reading settings panel**), AI (each **provider**'s **API key**, #246, and the global **prompt template**, #248) and Acknowledgements (the third-party notices, #170), a sidebar beside the open section on a wide window and a list that opens one section on a narrow one. A screen is not a **surface**: nothing is drawn over the other, and input on one never reaches the other.
_Avoid_: Page (a **page** is laid-out text), view, route

## Gestures

**Pointer sequence**:
One primary pointer (the mouse button or the first finger) from press to release or cancel. It means exactly one **gesture**, or nothing.
_Avoid_: Touch, click, event

**Gesture**:
What a **pointer sequence** on the **page** means to the reader: a **tap**, a **swipe**, a **selection gesture**, or a **window move**. A sequence that's cancelled means nothing.
_Avoid_: Interaction, input

**Tap**:
A **pointer sequence** that ends close to where it started, before it would become a long press. A mouse click is a tap. It goes to the first of: clearing a **selection**, a **link region**, an **edge zone**, the centre. A tap in an edge zone waits for the double-tap window before it turns, in case it's the first of a double tap (#217).
_Avoid_: Click (a click is the mouse's tap), press

**Edge zone**:
The outer ~20% of the **page**'s width on each side, where a **tap** asks for a **page turn** that way, once the double-tap window has passed with no second tap (#217). A tap in the centre between them does nothing (#198). A **turn button** sits over each for VoiceOver.
_Avoid_: Turn zone, hotspot

**Swipe**:
A finger moving mostly sideways across the **page**, dragging the **page strip** with it, or a two-finger sideways swipe on a Mac trackpad. It asks for a **page turn** if it goes far or fast enough. A mouse drag is never a swipe, and neither is a mouse wheel.
_Avoid_: Pan, fling, drag (a drag on text is a **selection gesture**)

**Slide**:
The **page strip**'s movement from where it is to the page on screen, after a **page turn** or a released **swipe**, on one spring. A turn mid-slide retargets it; a jump lands without one.
_Avoid_: Animation, transition, scroll

**Selection gesture**:
A **gesture** that selects text: a long press, a mouse drag, a double tap or double click, or dragging a selection handle. Once a sequence is one, it never becomes a **tap** or a **swipe**.
_Avoid_: Selection drag

**Selection**:
The text marked on the **page** on screen, made by a **selection gesture** (or VoiceOver's caret), cleared by a **tap** or a **page turn**, and always on one page. What a **passage** is taken from. Text being read aloud by **Speak** stops when the selection goes or changes.
_Avoid_: Highlight, range

**Turn button**:
One of the two buttons VoiceOver reads around the **page**'s text, "Previous page" before it and "Next page" after it, that turn the page when activated. They sit over the **edge zones** for accessibility only and take no presses: a tap on one is the page's (#220).
_Avoid_: Turn zone, hotspot

**Window move**:
The macOS **gesture** that moves the window from its top band. It is never also a **tap** on the **page** under it.
_Avoid_: Titlebar drag

**Surface**:
Anything drawn over or beside the **page** that takes every press on its own area: the **chrome**, the ToC popover, the **reading settings panel**, selection handles, and the **chat panel**. (The macOS window move band is not a surface: it stays the native titlebar drag, and a press during which the window moved is cancelled.) A press on a surface is never a page **gesture**.
_Avoid_: Overlay, layer, modal

**Chrome**:
The reader's controls in a band at the top of the book screen, above the **page**: a centred group of **glass** (drawn flat: it's over paper) holding close (back to the **library**), the chapter label, the "Aa" button (the **reading settings panel**), the ToC button and Ask AI (the **chat panel**). The four buttons are alike: 44 pt round icon buttons, Ask AI with no label and no accent (still named "Ask AI"), each 6 pt in from the glass's rim on every side (the study's 1 pt border and 5 pt padding; 2 pt in a window 480 pt tall or less), so the band is 56 pt tall (#339). The label is centred while it fits and takes the room between the buttons when it doesn't (#318 §5, #287). The whole band takes presses. Always shown (#198): the page sits below it and is laid out at the height left, and nothing on the page hides it.
_Avoid_: Toolbar, controls, HUD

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

**Reading settings panel**:
The popover the book header's "Aa" button opens below it, holding the **reading settings**' controls, with the page still in view beside and below it (blurred under its **glass**) so each change shows as it's made. The controls are the shared reading controls, the same as the Settings screen's Reader theme: Theme and Font pickers and four steppers, each a washed capsule of one width, so their ends and their trailing glyphs (a picker's chevron, a stepper's +) line up (#318 §6). For a book in the **library** it also holds the book's **prompt template** (the "This book" group, #249). It's a **surface**, and it and the ToC are never open together.
_Avoid_: Drawer, sheet, inspector

**Theme**:
The **reading setting** that picks the colours (Day, Sepia or Night): a paper, an ink and an accent. Everything else is derived from those three, once per theme (#318 §2): the quiet text, separators, hover and press washes, the accent's washes for current rows and the reader's messages, an accent ink for text on them, the scrim, the **glass** and the focus ring (2 pt of the accent, 3 pt out; on the Mac only once the keys move focus, and never on iOS, #351). Only the destructive red and the selection blue aren't derived. It paints the whole app, not just the book: library, settings and reader chrome all follow it, and the system's light or dark mode does not. The accent tints only the controls; links stay in the ink.
_Avoid_: Appearance, colour scheme, dark mode

**Glass**:
What marks a control or a floating surface over the paper (#318): a tint of the **theme**, a 1 pt rim with a fine top highlight and two soft shadows, and a backdrop blur only where the content under it changes (the delete dialog over the covers; the ToC, the **reading settings panel** and the listboxes, the **chat panel**'s model listbox among them). Over uniform paper it's the same look drawn flat, so no blur runs in a page turn or while a reply streams. Under the system's Reduce Transparency it's opaque; under Increase Contrast it's opaque with a rim in ink (#327). Under Reduce Motion a glass surface shows and goes at once, never fading in with its blur. Content (pages, covers, messages, fields) is never glass.
_Avoid_: Frosted, blur, material, vibrancy

**Reading font**:
The face the font setting picks to set the book's text: Literata under Publisher (and Old style), or the chosen bundled face (Charter for Modern, Source Sans 3 for Sans, Fira Sans for Humanist). Under Publisher it's what the generic families in a book's `font-family` lists become, but `sans-serif` (Source Sans 3) and `monospace` (IBM Plex Mono); a chosen face sets every run but monospace ones (ADR-0002's slice-8 addendum).
_Avoid_: Body font, default font, book font

**Embedded font**:
A font the **publication** ships and its stylesheets name. It sets the book's text under the Publisher font choice; where a book embeds none, or one fails to load, the reading font takes its place. Under a chosen face it only fills in the characters that face lacks, from the run's own `font-family` list.
_Avoid_: Web font, custom font, publisher font

**Missing glyph**:
A character that neither the font it's set in nor any bundled face can draw. It's drawn as a placeholder, `�`, never the face's blank box, so the reader notices it and can ask for a font (#185). Invisible formatting characters are never missing glyphs: they draw nothing.
_Avoid_: Tofu, box, notdef

**Reader-owned property**:
A style property only **reading settings** control. Line height, text and background colour, page margins and body font size are reader-owned, and **author styles** for them are ignored. Font family is reader-owned outside the Publisher font choice; under it, the book's `font-family` list is a font stack of its **embedded fonts**, the generics standing for the reading font (`sans-serif` for Source Sans 3, `monospace` for Plex Mono) and any other name skipped (ADR-0002's slice-7 and slice-8 addenda).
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
A **block** whose content is an image rather than text, such as an `img` or an SVG: one alone in its block (whitespace aside), or floated. It's never split across pages. An image in a line of text isn't one: it sits in its line.
_Avoid_: Media block, figure

## Asking about a passage

**Passage**:
The text the reader selected and hands to a **chat**, always from a single **page**. It is never stored or highlighted. Once it's sent, the selection goes away.
_Avoid_: Quote, excerpt, highlight

**Prompt template**:
The wording that turns a **passage** into the first message of a **chat**. It can name the book's title, author and chapter. There is one global template, which starts as ook-reader's Ukrainian default, and a **publication** in the **library** may have its own. A book follows the global template until it gets its own. A blank text, or the text it inherits, means "follow" (#244).
_Avoid_: Prompt, preset, instruction

**Provider**:
The AI service a **chat model** belongs to: OpenAI (the default) or Gemini. Each has its own **API key**.
_Avoid_: Vendor, backend, endpoint

**Chat model**:
The model a **chat** talks to, picked from a fixed catalogue and saved. It's OpenAI's by default, and a saved pick the catalogue no longer offers falls back to it.
_Avoid_: AI model, engine, LLM

**API key**:
The reader's secret for one **provider**. It's kept only in the platform keychain (service `com.dimaportenko.ook`), never in the database, a log or the accessibility tree, and it's never read at launch (ADR-0007).
_Avoid_: Token, secret, credential (Rune's word for its store's entries)

**Chat**:
One conversation with a model about one or more **passages**, made of **messages**. It lasts only while the **chat panel** is open. Closing the panel ends it, and there's no chat history.
_Avoid_: Thread, session, conversation history

**Chat panel**:
The **surface** a **chat** lives in, opened by Ask AI: on the Mac a panel on the right over a dimmed book, on the iPhone the full width, closed by a swipe right. It's modal: the book under it takes no input, and closing it ends the chat (#264).
_Avoid_: Drawer, sheet, sidebar

**Message**:
One entry of a **chat**: the reader's (a **passage** in its **prompt template**, or a follow-up) or the model's reply. A reply streams in, and Stop or an error keeps what came.
_Avoid_: Turn (a **page turn** is navigation), bubble, post

## Hearing the selection

**Speak**:
The selection menu's item that reads the **selection** aloud in the system's voice for its language. While it reads, the item is Stop Speaking. Reading stops when its selection goes or changes. A popup beside the selection, with one button, stops the reading (Stop) and reads the same text again (Play), until the selection goes.
_Avoid_: Read aloud, TTS, narration
