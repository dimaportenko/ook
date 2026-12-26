//! Styling a content document (ADR-0002, #9): stylesheets parsed behind our own [`CssParser`]
//! trait (simplecss today, #14), cascaded per element without the reading settings, then
//! [`Typography`] applied to the computed style on the reader-owned properties in a pass of its
//! own ([`ComputedStyle::apply`], #204), so a change of settings restyles without a cascade.
//!
//! Two origins (ADR-0002): the bundled RS defaults, then the book's author styles (its sheets,
//! read by `sheets.rs` after the pre-passes, and its `style` attributes). Author `!important`
//! outranks only other author rules; the reading settings beat both.

use std::fmt;
use std::sync::Arc;

use ook_core::Typography;

use crate::hyphenate::Dictionary;

/// The bundled **RS defaults** stylesheet.
pub const RS_DEFAULTS: &str = include_str!("rs-defaults.css");

/// One CSS declaration, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration<'a> {
    pub name: &'a str,
    pub value: &'a str,
    pub important: bool,
}

/// One style rule: a selector and what it declares.
pub struct Rule<'a> {
    pub selector: Box<dyn Selector + 'a>,
    pub specificity: [u8; 3],
    pub declarations: Vec<Declaration<'a>>,
}

/// A parsed selector, matched against an element of the content document.
pub trait Selector: Send + Sync {
    fn matches(&self, element: Element<'_, '_>) -> bool;
}

/// Turns a stylesheet into rules. Rules a parser can't read are dropped (#9).
pub trait CssParser {
    fn parse<'a>(&self, css: &'a str) -> Vec<Rule<'a>>;
}

/// An element of a content document, as selectors see it.
#[derive(Clone, Copy)]
pub struct Element<'a, 'input>(pub roxmltree::Node<'a, 'input>);

/// The longest selector matched, in bytes (#427): simplecss matches one by recursion, a part
/// (`p+p+p`) at a time. The corpus's longest is 118.
const MAX_SELECTOR: usize = 1024;

/// Whether `selector` is longer than [`MAX_SELECTOR`].
pub(crate) fn too_long(selector: &simplecss::Selector<'_>) -> bool {
    struct Room(usize);
    impl fmt::Write for Room {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.0 = self.0.checked_sub(s.len()).ok_or(fmt::Error)?;
            Ok(())
        }
    }
    fmt::Write::write_fmt(&mut Room(MAX_SELECTOR), format_args!("{selector}")).is_err()
}

/// [`CssParser`] over simplecss, without the rules whose selector is [`too_long`].
pub struct SimpleCss;

impl CssParser for SimpleCss {
    fn parse<'a>(&self, css: &'a str) -> Vec<Rule<'a>> {
        simplecss::StyleSheet::parse(css)
            .rules
            .into_iter()
            .filter(|rule| !too_long(&rule.selector))
            .map(|rule| Rule {
                specificity: rule.selector.specificity(),
                selector: Box::new(SimpleSelector(rule.selector)),
                declarations: rule
                    .declarations
                    .into_iter()
                    .map(|d| Declaration {
                        name: d.name,
                        value: d.value,
                        important: d.important,
                    })
                    .collect(),
            })
            .collect()
    }
}

struct SimpleSelector<'a>(simplecss::Selector<'a>);

impl Selector for SimpleSelector<'_> {
    fn matches(&self, element: Element<'_, '_>) -> bool {
        self.0.matches(&element)
    }
}

impl simplecss::Element for Element<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.0.parent_element().map(Element)
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.0.prev_sibling_element().map(Element)
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.0.tag_name().name().eq_ignore_ascii_case(name)
    }

    fn attribute_matches(&self, local_name: &str, operator: simplecss::AttributeOperator<'_>) -> bool {
        self.0.attributes().find(|a| a.name() == local_name).is_some_and(|a| {
            // HTML's `dir` is an enumerated attribute: its value matches a selector whatever its
            // case (`dir="RTL"` is right-to-left).
            if local_name == "dir" {
                operator.matches(&a.value().to_ascii_lowercase())
            } else {
                operator.matches(a.value())
            }
        })
    }

    fn pseudo_class_matches(&self, class: simplecss::PseudoClass<'_>) -> bool {
        match class {
            simplecss::PseudoClass::FirstChild => self.0.prev_sibling_element().is_none(),
            _ => false,
        }
    }
}

/// Where a rule comes from (ADR-0002), weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    RsDefaults,
    Author,
}

impl Origin {
    /// The cascade's precedence of a declaration from this origin: RS defaults < author normal
    /// < author `!important` (< RS defaults `!important`, which the bundled sheet doesn't use).
    fn level(self, important: bool) -> u8 {
        match (self, important) {
            (Origin::RsDefaults, false) => 0,
            (Origin::Author, false) => 1,
            (Origin::Author, true) => 2,
            (Origin::RsDefaults, true) => 3,
        }
    }
}

/// Sets a property on [`Specified`] from its value, as written (trimmed) and lowercased.
type Apply = fn(&mut Specified, &str, &str);

/// The properties layout honours (#9's allowlist, as far as layout has got), each with what it
/// sets: every other declaration is dropped. The one list both [`Specified::apply`] and
/// [`honours`] read, so `@supports` can't unwrap a property layout ignores or miss one it reads.
const PROPERTIES: &[(&str, Apply)] = &[
    ("display", |s, _, v| s.display(v)),
    ("font-size", |s, value, _| s.font_size(value)),
    ("font-weight", |s, _, v| s.font_weight(v)),
    ("font-style", |s, _, v| s.font_style(v)),
    ("text-align", |s, _, v| s.text_align(v)),
    ("text-indent", |s, value, _| {
        s.text_indent = Length::parse(value).or(s.text_indent)
    }),
    ("white-space", |s, _, v| s.white_space(v)),
    ("margin", |s, value, _| four(&mut s.margin, value, margin_length)),
    ("margin-top", |s, value, _| one(&mut s.margin[0], value, margin_length)),
    ("margin-right", |s, value, _| {
        one(&mut s.margin[1], value, margin_length)
    }),
    ("margin-bottom", |s, value, _| {
        one(&mut s.margin[2], value, margin_length)
    }),
    ("margin-left", |s, value, _| one(&mut s.margin[3], value, margin_length)),
    ("padding", |s, value, _| four(&mut s.padding, value, Length::parse)),
    ("padding-top", |s, value, _| {
        one(&mut s.padding[0], value, Length::parse)
    }),
    ("padding-right", |s, value, _| {
        one(&mut s.padding[1], value, Length::parse)
    }),
    ("padding-bottom", |s, value, _| {
        one(&mut s.padding[2], value, Length::parse)
    }),
    ("padding-left", |s, value, _| {
        one(&mut s.padding[3], value, Length::parse)
    }),
    ("border", |s, _, v| s.border([0, 1, 2, 3], v)),
    ("border-top", |s, _, v| s.border([0], v)),
    ("border-right", |s, _, v| s.border([1], v)),
    ("border-bottom", |s, _, v| s.border([2], v)),
    ("border-left", |s, _, v| s.border([3], v)),
    ("border-width", |s, _, v| four(&mut s.border_width, v, border_width)),
    ("border-top-width", |s, _, v| {
        one(&mut s.border_width[0], v, border_width)
    }),
    ("border-right-width", |s, _, v| {
        one(&mut s.border_width[1], v, border_width)
    }),
    ("border-bottom-width", |s, _, v| {
        one(&mut s.border_width[2], v, border_width)
    }),
    ("border-left-width", |s, _, v| {
        one(&mut s.border_width[3], v, border_width)
    }),
    ("border-style", |s, _, v| four(&mut s.border_style, v, border_style)),
    ("border-top-style", |s, _, v| {
        one(&mut s.border_style[0], v, border_style)
    }),
    ("border-right-style", |s, _, v| {
        one(&mut s.border_style[1], v, border_style)
    }),
    ("border-bottom-style", |s, _, v| {
        one(&mut s.border_style[2], v, border_style)
    }),
    ("border-left-style", |s, _, v| {
        one(&mut s.border_style[3], v, border_style)
    }),
    ("list-style-type", |s, _, v| {
        s.list_style_type = ListStyleType::parse(v).or(s.list_style_type)
    }),
    ("list-style", |s, _, v| s.list_style(v)),
    ("orphans", |s, _, v| s.orphans = lines(v).or(s.orphans)),
    ("widows", |s, _, v| s.widows = lines(v).or(s.widows)),
    ("break-before", |s, _, v| {
        s.break_before = Break::parse(v).or(s.break_before)
    }),
    ("break-after", |s, _, v| {
        s.break_after = Break::parse(v).or(s.break_after)
    }),
    ("break-inside", |s, _, v| {
        s.break_inside = inside_avoid(v).or(s.break_inside)
    }),
    // The legacy properties map onto the new ones (CSS Fragmentation 3.1): `always`, `left` and
    // `right` are a page break, `avoid` is `avoid`.
    ("page-break-before", |s, _, v| {
        s.break_before = Break::parse_legacy(v).or(s.break_before)
    }),
    ("page-break-after", |s, _, v| {
        s.break_after = Break::parse_legacy(v).or(s.break_after)
    }),
    ("page-break-inside", |s, _, v| {
        s.break_inside = inside_avoid(v).or(s.break_inside)
    }),
    // Inline type (#159).
    ("font-family", |s, value, v| match v {
        // Inherited, so `inherit` and `unset` take the parent's (a `pre code` stays mono).
        "inherit" | "unset" => (s.monospace, s.font_family) = (None, None),
        // The initial family is the reader's.
        "initial" => (s.monospace, s.font_family) = (Some(false), Some(FontFamilies::default())),
        // `revert` would roll back to the RS defaults' value: not modelled, so dropped.
        "revert" | "revert-layer" => {}
        _ => {
            let families = FontFamilies::parse(value);
            s.monospace = Some(families.names_monospace());
            s.font_family = Some(families);
        }
    }),
    ("font-variant", |s, _, v| s.font_variant(v)),
    ("font-variant-caps", |s, _, v| s.caps = Caps::parse(v).or(s.caps)),
    ("font-variant-numeric", |s, _, v| s.font_variant_numeric(v)),
    ("font-variant-ligatures", |s, _, v| {
        s.ligatures = ligatures(v).or(s.ligatures)
    }),
    ("font-feature-settings", |s, value, _| {
        s.feature_settings = feature_settings(value).or(s.feature_settings.take())
    }),
    ("letter-spacing", |s, value, _| {
        s.letter_spacing = spacing(value).or(s.letter_spacing)
    }),
    ("word-spacing", |s, value, _| {
        s.word_spacing = spacing(value).or(s.word_spacing)
    }),
    ("vertical-align", |s, _, v| {
        s.vertical_align = VerticalAlign::parse(v).or(s.vertical_align)
    }),
    ("text-decoration", |s, _, v| s.text_decoration(v)),
    ("text-decoration-line", |s, _, v| s.text_decoration(v)),
    ("text-transform", |s, _, v| {
        s.text_transform = TextTransform::parse(v).or(s.text_transform)
    }),
    ("direction", |s, _, v| {
        s.rtl = match v {
            "rtl" => Some(true),
            "ltr" => Some(false),
            _ => s.rtl,
        }
    }),
    // Hyphenation (#160), with the prefixed names older books and Standard Ebooks write.
    ("hyphens", hyphens),
    ("-epub-hyphens", hyphens),
    ("-webkit-hyphens", hyphens),
    // Adobe's own property: only its `none` is read, as `hyphens: none`.
    ("adobe-hyphenate", |s, _, v| {
        s.hyphens = (v == "none").then_some(Hyphens::None).or(s.hyphens)
    }),
    ("text-align-last", |s, _, v| {
        s.text_align_last = match v {
            "auto" => Some(None),
            v => text_align(v).map(Some).or(s.text_align_last),
        }
    }),
    // A replaced element's size (#182, ADR-0002's allowlist growth): read only by images. `auto`
    // and `none` are no size; anything else unreadable is dropped.
    ("width", |s, _, v| s.size[0] = size(v).or(s.size[0])),
    ("height", |s, _, v| s.size[1] = size(v).or(s.size[1])),
    ("max-width", |s, _, v| s.size[2] = size(v).or(s.size[2])),
    ("max-height", |s, _, v| s.size[3] = size(v).or(s.size[3])),
    // A floated image is a centred replaced block (#9, #182); a float on anything else is dropped.
    ("float", |s, _, v| {
        s.float = match v {
            "left" | "right" | "inline-start" | "inline-end" => Some(true),
            "none" => Some(false),
            _ => s.float,
        }
    }),
];

/// A replaced element's `width`, `height`, `max-width` or `max-height` (#182), as written:
/// `Some(None)` for `auto` or `none`, `None` when it can't be read.
fn size(v: &str) -> Option<Option<SizeSpec>> {
    match v {
        "auto" | "none" | "initial" | "unset" => Some(None),
        v if v.ends_with('%') => v[..v.len() - 1]
            .trim()
            .parse::<f32>()
            .ok()
            .map(|p| Some(SizeSpec::Percent(p))),
        v => Length::parse(v).map(|l| Some(SizeSpec::Length(l))),
    }
}

/// A size as specified: a length (resolved against the element's font size) or a percentage.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SizeSpec {
    Length(Length),
    Percent(f32),
}

/// A replaced element's size (#182), in points or a percentage of the column (widths) or of the
/// page's content height (heights), which only layout knows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Pt(f32),
    Percent(f32),
}

impl Size {
    /// In points, against `whole` for a percentage.
    pub fn resolve(self, whole: f32) -> f32 {
        match self {
            Size::Pt(pt) => pt,
            Size::Percent(p) => p / 100.0 * whole,
        }
    }

    /// An HTML `width` or `height` attribute: CSS pixels (a whole or decimal number, `px`
    /// allowed) or a percentage.
    pub fn attribute(value: &str) -> Option<Size> {
        let v = value.trim();
        if let Some(p) = v.strip_suffix('%') {
            return p.trim().parse::<f32>().ok().filter(|p| *p > 0.0).map(Size::Percent);
        }
        v.strip_suffix("px")
            .unwrap_or(v)
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|n| *n > 0.0)
            .map(Size::Pt)
    }
}

/// A replaced element's `width`, `height`, `max-width` and `max-height` (#182). Not inherited.
/// The four sizes are written by [`ReplacedSize::apply`] from the settings-free `basis` the
/// cascade leaves (#204): an `em` follows the reader's font size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplacedSize {
    pub width: Option<Size>,
    pub height: Option<Size>,
    pub max_width: Option<Size>,
    pub max_height: Option<Size>,
    /// Width, height, max-width, max-height, before the reading settings.
    pub(crate) basis: [Option<SizeBasis>; 4],
}

impl ReplacedSize {
    /// The sizes `basis` gives, unresolved until [`ReplacedSize::apply`].
    pub(crate) fn from_basis(basis: [Option<SizeBasis>; 4]) -> ReplacedSize {
        ReplacedSize {
            basis,
            ..ReplacedSize::default()
        }
    }

    /// Writes the sizes for a body font size of `body` points.
    pub(crate) fn apply(&mut self, body: f32) {
        [self.width, self.height, self.max_width, self.max_height] = self.basis.map(|b| b.map(|b| b.at(body)));
    }
}

/// A replaced element's size as the cascade leaves it (#204): a length, which may follow the
/// body font size, or a percentage, which waits for layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SizeBasis {
    Length(Rel),
    Percent(f32),
}

impl SizeBasis {
    fn at(self, body: f32) -> Size {
        match self {
            SizeBasis::Length(l) => Size::Pt(l.at(body)),
            SizeBasis::Percent(p) => Size::Percent(p),
        }
    }
}

impl From<Size> for SizeBasis {
    /// An HTML attribute's size: CSS pixels never follow the font size.
    fn from(size: Size) -> SizeBasis {
        match size {
            Size::Pt(pt) => SizeBasis::Length(Rel::pt(pt)),
            Size::Percent(p) => SizeBasis::Percent(p),
        }
    }
}

/// `hyphens` and its prefixed names.
fn hyphens(s: &mut Specified, _: &str, v: &str) {
    s.hyphens = Hyphens::parse(v).or(s.hyphens);
}

/// `hyphens` (#160): where a line may break inside a word. Inherited; `manual` is the RS
/// default, as it was WebKit's in ook-reader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hyphens {
    /// At the book's own soft hyphens (U+00AD) only.
    #[default]
    Manual,
    /// At the book's soft hyphens and at the dictionary's break points in the text's language.
    Auto,
    /// Nowhere: the book's soft hyphens are taken out of the text.
    None,
}

impl Hyphens {
    fn parse(v: &str) -> Option<Hyphens> {
        Some(match v {
            "manual" => Hyphens::Manual,
            "auto" => Hyphens::Auto,
            "none" => Hyphens::None,
            _ => return None,
        })
    }
}

/// A `text-align` or `text-align-last` keyword.
fn text_align(v: &str) -> Option<TextAlign> {
    Some(match v {
        "start" => TextAlign::Start,
        "end" => TextAlign::End,
        "left" => TextAlign::Left,
        "right" => TextAlign::Right,
        "center" => TextAlign::Center,
        "justify" => TextAlign::Justify,
        _ => return None,
    })
}

/// An element's `font-family` list as the book wrote it (#183), in its order: what typesetting
/// turns into a font stack, under the Publisher font choice (ADR-0002). Empty is the reader's
/// font. Shared, so inheriting it copies a pointer; the empty list holds none, since
/// `Arc<[T]>::default()` is one static allocation whose count every thread would bump on every
/// style it clones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontFamilies(Option<Arc<[FamilyName]>>);

/// One entry of a `font-family` list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FamilyName {
    /// A family name, quoted or not, as written: an `@font-face` family the book embeds, or a
    /// system font, which is skipped (ADR-0001).
    Named(String),
    /// A generic family that stands for the reading font: `serif`, `cursive`, `fantasy` and the
    /// other generics but the sans and monospace ones.
    Reading,
    /// The generic `sans-serif` (or `system-ui`, `ui-sans-serif`): Source Sans 3 under the
    /// Publisher font choice (#201's decision 3, ADR-0002's slice-8 addendum), as WebKit gave
    /// ook-reader the system sans.
    Sans,
    /// The generic `monospace` (or `ui-monospace`): IBM Plex Mono (ADR-0002's addendum).
    Monospace,
}

impl FontFamilies {
    /// A `font-family` value: comma-separated names, each quoted (a name, whatever it says) or
    /// unquoted (a generic keyword, or words joined by single spaces). An entry that is neither
    /// (an unclosed quote, a stray token) is dropped.
    fn parse(value: &str) -> FontFamilies {
        let mut out = Vec::new();
        for item in value.split(',') {
            let item = item.trim();
            let quoted = ['"', '\'']
                .into_iter()
                .find(|&q| item.len() >= 2 && item.starts_with(q) && item.ends_with(q));
            if let Some(q) = quoted {
                let name = item[1..item.len() - 1].trim();
                if !name.is_empty() && !name.contains(q) {
                    out.push(FamilyName::Named(name.to_owned()));
                }
                continue;
            }
            let words: Vec<&str> = item.split_ascii_whitespace().collect();
            if words.is_empty() || words.iter().any(|w| w.contains(['"', '\'', '(', ')', ';'])) {
                continue;
            }
            out.push(match words.as_slice() {
                [w] if w.eq_ignore_ascii_case("monospace") || w.eq_ignore_ascii_case("ui-monospace") => {
                    FamilyName::Monospace
                }
                [w] if SANS_FAMILIES.iter().any(|g| w.eq_ignore_ascii_case(g)) => FamilyName::Sans,
                [w] if GENERIC_FAMILIES.iter().any(|g| w.eq_ignore_ascii_case(g)) => FamilyName::Reading,
                _ => FamilyName::Named(words.join(" ")),
            });
        }
        FontFamilies((!out.is_empty()).then(|| out.into()))
    }

    /// Whether the list names the generic `monospace` (unquoted, anywhere in it): its text is
    /// set as monospace text (#155, ADR-0002's addendum).
    pub fn names_monospace(&self) -> bool {
        self.iter().any(|f| *f == FamilyName::Monospace)
    }

    /// Whether it names a family (not only generics).
    pub fn names_a_family(&self) -> bool {
        self.iter().any(|f| matches!(f, FamilyName::Named(_)))
    }

    pub fn iter(&self) -> impl Iterator<Item = &FamilyName> {
        self.0.iter().flat_map(|families| families.iter())
    }
}

/// CSS's sans generic families (CSS Fonts 4): each is Source Sans 3 under Publisher.
const SANS_FAMILIES: &[&str] = &["sans-serif", "system-ui", "ui-sans-serif"];

/// CSS's other generic families but `monospace` and `ui-monospace` (CSS Fonts 4): each is the
/// reading font.
const GENERIC_FAMILIES: &[&str] = &[
    "serif",
    "cursive",
    "fantasy",
    "ui-serif",
    "ui-rounded",
    "math",
    "emoji",
    "fangsong",
];

impl fmt::Display for FontFamilies {
    /// As a list: `"OldStandard", serif, sans-serif, monospace` (every generic but the sans
    /// ones and `monospace` is `serif`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, family) in self.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            match family {
                FamilyName::Named(name) => write!(f, "{name:?}")?,
                FamilyName::Reading => write!(f, "serif")?,
                FamilyName::Sans => write!(f, "sans-serif")?,
                FamilyName::Monospace => write!(f, "monospace")?,
            }
        }
        Ok(())
    }
}

/// `letter-spacing` or `word-spacing`: a length (not a percentage) or `normal`, which is 0.
fn spacing(value: &str) -> Option<Length> {
    match value.trim() {
        v if v.eq_ignore_ascii_case("normal") => Some(Length::Pt(0.0)),
        v if v.ends_with('%') => None,
        v => Length::parse(v),
    }
}

/// `font-variant-ligatures`: whether the font's standard ligatures stay on. Only turning them
/// off is honoured (`none`, `no-common-ligatures`); the other values leave them on.
fn ligatures(v: &str) -> Option<bool> {
    let mut on = None;
    for token in v.split_whitespace() {
        on = Some(match token {
            "none" | "no-common-ligatures" => false,
            "normal" | "common-ligatures" => true,
            "discretionary-ligatures"
            | "no-discretionary-ligatures"
            | "historical-ligatures"
            | "no-historical-ligatures"
            | "contextual"
            | "no-contextual" => on.unwrap_or(true),
            _ => return None,
        });
    }
    on
}

/// `font-feature-settings`: `normal`, or a comma list of a quoted four-letter tag and `on`, `off`
/// or a whole number (`"onum"`, `"smcp" on`, `"ss01" 2`). Dropped whole when any entry isn't one.
fn feature_settings(value: &str) -> Option<Arc<[FeatureSetting]>> {
    if value.trim().eq_ignore_ascii_case("normal") {
        return Some(Arc::from([]));
    }
    let mut out = Vec::new();
    for entry in value.split(',') {
        let entry = entry.trim();
        let quote = entry.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let rest = &entry[1..];
        let close = rest.find(quote)?;
        let tag: [u8; 4] = rest.as_bytes()[..close].try_into().ok()?;
        if !tag.iter().all(|b| (0x20..=0x7e).contains(b)) {
            return None;
        }
        let value = match rest[close + 1..].trim() {
            "" | "on" => 1,
            "off" => 0,
            n => n.parse::<u16>().ok()?,
        };
        out.push(FeatureSetting { tag, value });
    }
    Some(Arc::from(out))
}

/// `orphans` or `widows`: a positive whole number of lines.
fn lines(v: &str) -> Option<u32> {
    v.parse::<u32>().ok().filter(|n| *n > 0)
}

/// `break-inside` (and `page-break-inside`): whether it's `avoid` (`avoid-page` too); `auto` is
/// `false`. Column and region values mean nothing here: `auto`, as in [`Break::parse`].
fn inside_avoid(v: &str) -> Option<bool> {
    match v {
        "avoid" | "avoid-page" => Some(true),
        "auto" | "avoid-column" | "avoid-region" => Some(false),
        _ => None,
    }
}

/// A `break-before`/`break-after` value (#13): there are no spreads or columns, so every page
/// break is one break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    Auto,
    /// Don't break here if another place will do (`avoid`, `avoid-page`).
    Avoid,
    /// A forced page break (`page`, `left`, `right`, `recto`, `verso`, `always`).
    Page,
}

impl Break {
    fn parse(v: &str) -> Option<Break> {
        Some(match v {
            "auto" | "column" | "avoid-column" | "region" | "avoid-region" => Break::Auto,
            "avoid" | "avoid-page" => Break::Avoid,
            "page" | "left" | "right" | "recto" | "verso" | "always" | "all" => Break::Page,
            _ => return None,
        })
    }

    fn parse_legacy(v: &str) -> Option<Break> {
        Some(match v {
            "auto" => Break::Auto,
            "avoid" => Break::Avoid,
            "always" | "left" | "right" => Break::Page,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Break::Auto => "auto",
            Break::Avoid => "avoid",
            Break::Page => "page",
        }
    }
}

/// An OpenType feature and its value, as `font-feature-settings` sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureSetting {
    pub tag: [u8; 4],
    pub value: u16,
}

/// `font-variant-caps` (#159): `small-caps` is the font's `smcp`, `all-small-caps` its `smcp` and
/// `c2sc`; synthesized in a face without them. The petite caps fall back to small caps, as CSS
/// has it for a font without `pcap`; the other values are dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Caps {
    #[default]
    Normal,
    Small,
    AllSmall,
}

impl Caps {
    fn parse(v: &str) -> Option<Caps> {
        Some(match v {
            "normal" => Caps::Normal,
            "small-caps" | "petite-caps" => Caps::Small,
            "all-small-caps" | "all-petite-caps" => Caps::AllSmall,
            _ => return None,
        })
    }
}

/// The OpenType features an element's text asks for (#159), inherited as CSS's `font-variant-*`
/// and `font-feature-settings` are. `features` turns them into what parley shapes with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Features {
    pub caps: Caps,
    pub numeric: Numeric,
    /// The standard ligatures (`liga`, `clig`) stay on.
    pub ligatures: bool,
    /// `font-feature-settings`, after the rest (so it wins, as in CSS); `None` for none. Not an
    /// empty `Arc<[T]>`: its `default()` is one static allocation, whose count every thread
    /// would bump on every style it clones (#183's review).
    pub settings: Option<Arc<[FeatureSetting]>>,
}

impl Features {
    /// Normal text: no features asked for, the standard ligatures on.
    pub(crate) fn normal() -> Features {
        Features {
            ligatures: true,
            ..Features::default()
        }
    }

    /// The features to shape with, the caps left out: `typeset` asks for those, and synthesizes
    /// them in a face without them (its small-caps switch).
    pub(crate) fn settings(&self) -> Vec<FeatureSetting> {
        let on = |tag| FeatureSetting { tag, value: 1 };
        let mut out: Vec<FeatureSetting> = self.numeric.tags().map(on).collect();
        if !self.ligatures {
            out.extend([*b"liga", *b"clig"].map(|tag| FeatureSetting { tag, value: 0 }));
        }
        out.extend(self.settings.iter().flat_map(|s| s.iter()).copied());
        out
    }
}

impl fmt::Display for Features {
    /// What differs from normal text, for the snapshots: ` small-caps onum no-ligatures "ss01" 1`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.caps {
            Caps::Normal => {}
            Caps::Small => write!(f, " small-caps")?,
            Caps::AllSmall => write!(f, " all-small-caps")?,
        }
        for tag in self.numeric.tags() {
            write!(f, " {}", String::from_utf8_lossy(&tag))?;
        }
        if !self.ligatures {
            write!(f, " no-ligatures")?;
        }
        for s in self.settings.iter().flat_map(|s| s.iter()) {
            write!(f, " {:?} {}", String::from_utf8_lossy(&s.tag), s.value)?;
        }
        Ok(())
    }
}

/// `vertical-align`'s honoured values (#159): a shift of the baseline by parley's CSS 2 amounts.
/// Lengths, `top`, `middle` and the rest are dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Sub,
    Super,
}

impl VerticalAlign {
    fn parse(v: &str) -> Option<VerticalAlign> {
        Some(match v {
            "baseline" => VerticalAlign::Baseline,
            "sub" => VerticalAlign::Sub,
            "super" => VerticalAlign::Super,
            _ => return None,
        })
    }
}

/// `text-transform` (#159), applied by the block builder to the text it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

impl TextTransform {
    fn parse(v: &str) -> Option<TextTransform> {
        Some(match v {
            "none" => TextTransform::None,
            "uppercase" => TextTransform::Uppercase,
            "lowercase" => TextTransform::Lowercase,
            "capitalize" => TextTransform::Capitalize,
            _ => return None,
        })
    }
}

/// Whether layout honours property `name` (lowercase): a simple `@supports` on one is unwrapped
/// (#14).
pub fn honours(name: &str) -> bool {
    PROPERTIES.iter().any(|(n, _)| *n == name)
}

/// The rules of every stylesheet that applies: the RS defaults and the author's, each in source
/// order.
pub struct Cascade<'a> {
    rs_defaults: &'a [Rule<'a>],
    author: &'a [Rule<'a>],
}

/// A declaration's precedence: origin and importance, whether it's from a `style` attribute
/// (which beats any selector), specificity, then source order.
type Precedence = (u8, bool, [u8; 3], usize);

impl<'a> Cascade<'a> {
    pub fn new(rs_defaults: &'a [Rule<'a>], author: &'a [Rule<'a>]) -> Cascade<'a> {
        Cascade { rs_defaults, author }
    }

    /// The declarations that apply to `element`, weakest first.
    fn declarations<'e>(&self, element: Element<'e, '_>) -> Vec<Declaration<'e>>
    where
        'a: 'e,
    {
        let mut matched: Vec<(Precedence, Declaration<'e>)> = Vec::new();
        let mut order = 0;
        for (origin, rules) in [(Origin::RsDefaults, self.rs_defaults), (Origin::Author, self.author)] {
            for rule in rules {
                order += 1;
                if rule.selector.matches(element) {
                    for d in &rule.declarations {
                        matched.push(((origin.level(d.important), false, rule.specificity, order), d.clone()));
                    }
                }
            }
        }
        if let Some(style) = element.0.attribute("style") {
            for d in simplecss::DeclarationTokenizer::from(style) {
                let precedence = (Origin::Author.level(d.important), true, [0; 3], order);
                matched.push((
                    precedence,
                    Declaration {
                        name: d.name,
                        value: d.value,
                        important: d.important,
                    },
                ));
            }
        }
        matched.sort_by_key(|(precedence, _)| *precedence);
        matched.into_iter().map(|(_, d)| d).collect()
    }

    /// `element`'s computed style, inheriting from `parent` (the root's parent is
    /// [`ComputedStyle::root`]), before the reading settings: [`ComputedStyle::apply`] writes
    /// them in after the cascade (#204).
    pub fn compute(&self, element: Element<'_, '_>, parent: &ComputedStyle) -> ComputedStyle {
        let mut specified = Specified::default();
        for d in self.declarations(element) {
            specified.apply(&d);
        }
        reading_settings_override(&mut specified, element);
        specified.dictionary = crate::hyphenate::element_language(element.0);
        specified.resolve(parent)
    }
}

/// ADR-0002: after the cascade, the reading settings own font size, line height, font family,
/// colours and page margins, whatever any origin said, `!important` included. Line height,
/// family and colours never reach [`Specified`]; the body's size and the line height are the
/// settings' ([`ComputedStyle::apply`]). This drops the rest.
fn reading_settings_override(specified: &mut Specified, element: Element<'_, '_>) {
    let name = element.0.tag_name().name();
    let is = |tags: &[&str]| tags.iter().any(|t| name.eq_ignore_ascii_case(t));
    // The body size is the user's everywhere; only these keep a size relative to it.
    if !is(&["h1", "h2", "h3", "h4", "h5", "h6", "sub", "sup", "small"]) {
        specified.font_size = None;
    }
    // The page margins are the reader's: margins on html and body are ignored, and so are their
    // padding and borders, which would only move the page margins too.
    if is(&["html", "body"]) {
        specified.margin = [None; 4];
        specified.padding = [None; 4];
        specified.border_style = [None; 4];
    }
}

/// How an element takes part in layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Block,
    /// A block with a list marker (`display: list-item`).
    ListItem,
    Inline,
    /// A table cell (#9's linearization): inline content of its row, after a cell gap; a cell
    /// that holds blocks passes through as a container, as an inline element does.
    TableCell,
    None,
}

/// `list-style-type`'s honoured values (#157). `None` draws no marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListStyleType {
    Disc,
    Circle,
    Square,
    Decimal,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
    None,
}

impl ListStyleType {
    /// A lowercased keyword; `None` for one that isn't honoured (it's dropped).
    fn parse(v: &str) -> Option<ListStyleType> {
        Some(match v {
            "disc" => ListStyleType::Disc,
            "circle" => ListStyleType::Circle,
            "square" => ListStyleType::Square,
            "decimal" => ListStyleType::Decimal,
            "lower-alpha" | "lower-latin" => ListStyleType::LowerAlpha,
            "upper-alpha" | "upper-latin" => ListStyleType::UpperAlpha,
            "lower-roman" => ListStyleType::LowerRoman,
            "upper-roman" => ListStyleType::UpperRoman,
            "none" => ListStyleType::None,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            ListStyleType::Disc => "disc",
            ListStyleType::Circle => "circle",
            ListStyleType::Square => "square",
            ListStyleType::Decimal => "decimal",
            ListStyleType::LowerAlpha => "lower-alpha",
            ListStyleType::UpperAlpha => "upper-alpha",
            ListStyleType::LowerRoman => "lower-roman",
            ListStyleType::UpperRoman => "upper-roman",
            ListStyleType::None => "none",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Start,
    End,
    /// `left` and `right` are physical: in a right-to-left block they aren't `start`/`end`.
    Left,
    Right,
    Center,
    Justify,
}

/// The style an element ends up with: lengths in points.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputedStyle {
    pub display: Display,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    /// Line height as a multiple of the font size (reader-owned).
    pub line_height: f32,
    pub text_align: TextAlign,
    pub text_indent: f32,
    /// Whitespace and line breaks are kept as written (`white-space: pre`).
    pub preserve_whitespace: bool,
    /// Top, right, bottom, left.
    pub margin: [f32; 4],
    /// Top, right, bottom, left.
    pub padding: [f32; 4],
    /// The width of each visible border (any visible style is drawn solid, in ink); 0 where the
    /// style is `none` or `hidden`. Top, right, bottom, left.
    pub border: [f32; 4],
    /// Inherited, so a `ul`'s reaches its items.
    pub list_style_type: ListStyleType,
    /// The fewest lines of a split text block left at a page's bottom (`orphans`) and top
    /// (`widows`), inherited (#13).
    pub orphans: u32,
    pub widows: u32,
    /// Not inherited.
    pub break_before: Break,
    pub break_after: Break,
    /// `break-inside: avoid`. Not inherited.
    pub break_inside_avoid: bool,
    /// The OpenType features its text asks for: small caps, figures, ligatures. Inherited.
    pub features: Features,
    /// Extra space after each letter and each word, in points. Inherited.
    pub letter_spacing: f32,
    pub word_spacing: f32,
    /// The baseline shift of its text. Not inherited in CSS, but an inline element's shift
    /// carries to the inline elements inside it (a `<sup><i>2</i></sup>` is raised whole).
    pub vertical_align: VerticalAlign,
    /// Its text is underlined or struck through: its own `text-decoration-line` or an
    /// ancestor's, which CSS draws across descendants (a child can't take one off).
    pub underline: bool,
    pub line_through: bool,
    /// Inherited; applied to the text by the block builder.
    pub text_transform: TextTransform,
    /// `direction: rtl`, inherited. Honoured per text block (its base direction); within a
    /// block the bidi algorithm orders the runs.
    pub rtl: bool,
    /// Set in the monospace face (the generic `monospace`, #159). Inherited.
    pub monospace: bool,
    /// The book's `font-family` list (#183). Inherited.
    pub font_family: FontFamilies,
    /// `hyphens` (#160). Inherited.
    pub hyphens: Hyphens,
    /// The hyphenation dictionary for its text: the language of the nearest `xml:lang` or
    /// `lang`, if hypher has it (#160). Inherited, as the attributes are.
    pub dictionary: Option<Dictionary>,
    /// `text-align-last`; `None` is `auto`. Inherited.
    pub text_align_last: Option<TextAlign>,
    /// `float: left` or `right` (#182): read only on a replaced element, which it makes a centred
    /// replaced block. Not inherited.
    pub float: bool,
    /// `width`, `height`, `max-width`, `max-height` (#182): read only on a replaced element. Not
    /// inherited.
    pub size: ReplacedSize,
    /// What the cascade settled on for the lengths the reading settings move (#204, ADR-0002):
    /// [`ComputedStyle::apply`] writes `font_size`, `line_height`, `text_indent`, `margin`,
    /// `padding`, `border`, `letter_spacing`, `word_spacing` and `size` from it.
    pub(crate) basis: Basis,
}

/// A length as the cascade leaves it, before the reading settings (#204): points, or a multiple
/// of the body font size the settings pick (an `em` or a percentage, which follow the reader's
/// size). One of the two is always 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rel {
    pt: f32,
    body: f32,
}

impl Rel {
    pub(crate) const ZERO: Rel = Rel { pt: 0.0, body: 0.0 };

    fn pt(pt: f32) -> Rel {
        Rel { pt, body: 0.0 }
    }

    /// In points, for a body font size of `body` points. Exact: the part that's 0 adds nothing.
    pub(crate) fn at(self, body: f32) -> f32 {
        self.pt + self.body * body
    }

    fn max0(self) -> Rel {
        Rel {
            pt: self.pt.max(0.0),
            body: self.body.max(0.0),
        }
    }
}

/// An element's lengths before the reading settings (#204): what [`ComputedStyle::apply`] writes
/// its reader-owned and font-relative properties from, so a restyle needs no cascade.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Basis {
    /// The font size as a multiple of the body size: only `h1`–`h6`, `sub`, `sup` and `small`
    /// keep one other than their parent's (ADR-0002).
    pub(crate) font_size: f32,
    pub(crate) text_indent: Rel,
    pub(crate) margin: [Rel; 4],
    pub(crate) padding: [Rel; 4],
    pub(crate) border: [Rel; 4],
    pub(crate) letter_spacing: Rel,
    pub(crate) word_spacing: Rel,
}

/// The base body font size at 100%, in points (ook-reader's 16 px browser default).
pub const BASE_FONT_SIZE: f32 = 16.0;

/// The body font size `typography` sets, in points.
pub(crate) fn body_size(typography: &Typography) -> f32 {
    BASE_FONT_SIZE * typography.font_size as f32 / 100.0
}

impl ComputedStyle {
    /// Writes the reading settings into the style (ADR-0002, #204): the font size (the body's,
    /// times what the cascade kept), the line height, and every length that follows the font
    /// size. Everything it writes comes from `basis` and `typography` alone, so a style restyled
    /// any number of times equals one cascaded under `typography` fresh.
    pub(crate) fn apply(&mut self, typography: &Typography) {
        let body = body_size(typography);
        let b = &self.basis;
        self.font_size = b.font_size * body;
        self.line_height = typography.line_height as f32 / 100.0;
        self.text_indent = b.text_indent.at(body);
        self.margin = b.margin.map(|l| l.at(body));
        self.padding = b.padding.map(|l| l.at(body));
        self.border = b.border.map(|l| l.at(body));
        self.letter_spacing = b.letter_spacing.at(body);
        self.word_spacing = b.word_spacing.at(body);
        self.size.apply(body);
    }

    /// The style the root element inherits from, before the reading settings: the body font size
    /// (a multiple of 1) and the line height come from them ([`ComputedStyle::apply`]).
    pub fn root() -> ComputedStyle {
        ComputedStyle {
            display: Display::Block,
            font_size: 0.0,
            font_weight: 400,
            italic: false,
            line_height: 0.0,
            text_align: TextAlign::Start,
            text_indent: 0.0,
            preserve_whitespace: false,
            margin: [0.0; 4],
            padding: [0.0; 4],
            border: [0.0; 4],
            list_style_type: ListStyleType::Disc,
            // No rule: the RS defaults set 2 on `html` (CSS's initial value), and it's inherited.
            orphans: 1,
            widows: 1,
            break_before: Break::Auto,
            break_after: Break::Auto,
            break_inside_avoid: false,
            features: Features::normal(),
            letter_spacing: 0.0,
            word_spacing: 0.0,
            vertical_align: VerticalAlign::Baseline,
            underline: false,
            line_through: false,
            text_transform: TextTransform::None,
            rtl: false,
            monospace: false,
            font_family: FontFamilies::default(),
            hyphens: Hyphens::Manual,
            dictionary: None,
            text_align_last: None,
            float: false,
            size: ReplacedSize::default(),
            basis: Basis {
                font_size: 1.0,
                ..Basis::default()
            },
        }
    }
}

impl fmt::Display for ComputedStyle {
    /// A compact one-line form for snapshots: only what differs from plain text is named.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.1}pt/{:.2}", self.font_size, self.line_height)?;
        if self.font_weight != 400 {
            write!(f, " w{}", self.font_weight)?;
        }
        if self.italic {
            write!(f, " italic")?;
        }
        match self.text_align {
            TextAlign::Start => {}
            TextAlign::End => write!(f, " end")?,
            TextAlign::Left => write!(f, " left")?,
            TextAlign::Right => write!(f, " right")?,
            TextAlign::Center => write!(f, " center")?,
            TextAlign::Justify => write!(f, " justify")?,
        }
        if self.text_indent != 0.0 {
            write!(f, " indent {:.1}", self.text_indent)?;
        }
        if self.preserve_whitespace {
            write!(f, " pre")?;
        }
        if self.margin != [0.0; 4] {
            let [t, r, b, l] = self.margin;
            write!(f, " margin {t:.1} {r:.1} {b:.1} {l:.1}")?;
        }
        if self.padding != [0.0; 4] {
            let [t, r, b, l] = self.padding;
            write!(f, " padding {t:.1} {r:.1} {b:.1} {l:.1}")?;
        }
        if self.border != [0.0; 4] {
            let [t, r, b, l] = self.border;
            write!(f, " border {t:.1} {r:.1} {b:.1} {l:.1}")?;
        }
        if self.display == Display::ListItem {
            write!(f, " list-item {}", self.list_style_type.name())?;
        }
        if self.break_before != Break::Auto {
            write!(f, " break-before {}", self.break_before.name())?;
        }
        if self.break_after != Break::Auto {
            write!(f, " break-after {}", self.break_after.name())?;
        }
        if self.break_inside_avoid {
            write!(f, " break-inside avoid")?;
        }
        crate::blocks::InlineStyle::of(self).fmt_type(f)?;
        match self.text_transform {
            TextTransform::None => {}
            TextTransform::Uppercase => write!(f, " uppercase")?,
            TextTransform::Lowercase => write!(f, " lowercase")?,
            TextTransform::Capitalize => write!(f, " capitalize")?,
        }
        if self.rtl {
            write!(f, " rtl")?;
        }
        if let Some(last) = self.text_align_last {
            write!(f, " align-last {}", format!("{last:?}").to_lowercase())?;
        }
        match self.hyphens {
            Hyphens::Manual => {}
            Hyphens::None => write!(f, " hyphens none")?,
            // The dictionary it'll use, or none.
            Hyphens::Auto => match self.dictionary {
                Some(dictionary) => write!(f, " hyphens auto {dictionary}")?,
                None => write!(f, " hyphens auto (no dictionary)")?,
            },
        }
        // 2 is the RS defaults' (#13): only a book's own value is named.
        if self.orphans != 2 {
            write!(f, " orphans {}", self.orphans)?;
        }
        if self.widows != 2 {
            write!(f, " widows {}", self.widows)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Length {
    Pt(f32),
    /// A multiple of the font size (`em`, or `%` of it).
    Em(f32),
}

impl Length {
    fn parse(value: &str) -> Option<Length> {
        let v = value.trim().to_ascii_lowercase();
        if v == "0" {
            return Some(Length::Pt(0.0));
        }
        let num = |suffix: &str| v.strip_suffix(suffix).and_then(|n| n.trim().parse::<f32>().ok());
        if let Some(n) = num("em").or_else(|| num("rem")) {
            Some(Length::Em(n))
        } else if let Some(n) = num("%") {
            Some(Length::Em(n / 100.0))
        } else if let Some(n) = num("px") {
            Some(Length::Pt(n))
        } else {
            num("pt").map(|n| Length::Pt(n * 4.0 / 3.0))
        }
    }

    /// Whether it follows the font size it's relative to.
    fn is_relative(self) -> bool {
        matches!(self, Length::Em(_))
    }

    /// For an element whose font size is `font_size` times the body's (#204).
    fn rel(self, font_size: f32) -> Rel {
        match self {
            Length::Pt(n) => Rel::pt(n),
            Length::Em(n) => Rel {
                pt: 0.0,
                body: n * font_size,
            },
        }
    }
}

/// The values the cascade settled on, before inheritance and resolution.
#[derive(Default)]
struct Specified {
    display: Option<Display>,
    font_size: Option<Length>,
    font_weight: Option<u16>,
    bolder: bool,
    italic: Option<bool>,
    text_align: Option<TextAlign>,
    text_indent: Option<Length>,
    white_space: Option<bool>,
    margin: [Option<Length>; 4],
    padding: [Option<Length>; 4],
    border_width: [Option<Length>; 4],
    /// Whether each border's style is visible.
    border_style: [Option<bool>; 4],
    list_style_type: Option<ListStyleType>,
    orphans: Option<u32>,
    widows: Option<u32>,
    break_before: Option<Break>,
    break_after: Option<Break>,
    break_inside: Option<bool>,
    monospace: Option<bool>,
    font_family: Option<FontFamilies>,
    caps: Option<Caps>,
    /// `font-variant-numeric`, both its parts.
    numeric: Option<Numeric>,
    ligatures: Option<bool>,
    feature_settings: Option<Arc<[FeatureSetting]>>,
    letter_spacing: Option<Length>,
    word_spacing: Option<Length>,
    vertical_align: Option<VerticalAlign>,
    /// `text-decoration-line`: underline, line-through; `none` sets neither.
    decoration: Option<(bool, bool)>,
    text_transform: Option<TextTransform>,
    rtl: Option<bool>,
    hyphens: Option<Hyphens>,
    /// From the element's `xml:lang` or `lang`, not from CSS: `Some(None)` when it names a
    /// language with no dictionary.
    dictionary: Option<Option<Dictionary>>,
    text_align_last: Option<Option<TextAlign>>,
    /// `width`, `height`, `max-width`, `max-height`; `Some(None)` is `auto`/`none`.
    size: [Option<Option<SizeSpec>>; 4],
    float: Option<bool>,
}

/// A margin: a length, or `auto` read as 0 (#157; `margin: 0 auto` centres a box CSS gives a
/// width, and layout has no widths, so the box keeps its column).
fn margin_length(value: &str) -> Option<Length> {
    if value.eq_ignore_ascii_case("auto") {
        return Some(Length::Pt(0.0));
    }
    Length::parse(value)
}

/// A border width: a length (not a percentage) or `thin`, `medium`, `thick`.
fn border_width(value: &str) -> Option<Length> {
    match value {
        "thin" => Some(Length::Pt(1.0)),
        "medium" => Some(Length::Pt(3.0)),
        "thick" => Some(Length::Pt(5.0)),
        v if v.ends_with('%') => None,
        v => Length::parse(v),
    }
}

/// Whether a border style is drawn: every style but `none` and `hidden` is, as a solid line.
fn border_style(value: &str) -> Option<bool> {
    match value {
        "none" | "hidden" => Some(false),
        "solid" | "dotted" | "dashed" | "double" | "groove" | "ridge" | "inset" | "outset" => Some(true),
        _ => None,
    }
}

/// One side's value, kept when `value` parses.
fn one<T>(side: &mut Option<T>, value: &str, parse: fn(&str) -> Option<T>) {
    if let Some(v) = parse(value) {
        *side = Some(v);
    }
}

/// A 1–4 value shorthand (top, right, bottom, left), dropped whole when any value doesn't parse.
fn four<T: Copy>(sides: &mut [Option<T>; 4], value: &str, parse: fn(&str) -> Option<T>) {
    let parts: Option<Vec<T>> = value.split_whitespace().map(parse).collect();
    let Some(p) = parts else { return };
    let [t, r, b, l] = match p.as_slice() {
        [a] => [*a; 4],
        [v, h] => [*v, *h, *v, *h],
        [t, h, b] => [*t, *h, *b, *h],
        [t, r, b, l] => [*t, *r, *b, *l],
        _ => return,
    };
    *sides = [Some(t), Some(r), Some(b), Some(l)];
}

impl Specified {
    fn apply(&mut self, d: &Declaration<'_>) {
        let value = d.value.trim();
        let lower = value.to_ascii_lowercase();
        let name = d.name.to_ascii_lowercase();
        // Unknown and not-yet-honoured properties are dropped silently (#9).
        if let Some((_, apply)) = PROPERTIES.iter().find(|(n, _)| *n == name) {
            apply(self, value, &lower);
        }
    }

    fn display(&mut self, v: &str) {
        self.display = match v {
            "none" => Some(Display::None),
            "inline" | "inline-block" => Some(Display::Inline),
            "block" | "flow-root" => Some(Display::Block),
            "list-item" => Some(Display::ListItem),
            "table-cell" => Some(Display::TableCell),
            // The rest of the table family linearizes (#9): a table, its row groups, rows and
            // caption are blocks.
            v if v.starts_with("table") => Some(Display::Block),
            _ => self.display,
        }
    }

    // Only a size relative to the parent's: an absolute one wouldn't follow the reader's size
    // (ADR-0002), so it's dropped and the next one down the cascade stands.
    fn font_size(&mut self, value: &str) {
        // `smaller` and `larger` are relative too: CSS leaves the ratio to the reader; 1.2 is
        // the browsers'.
        let keyword = match value.trim().to_ascii_lowercase().as_str() {
            "smaller" => Some(Length::Em(1.0 / 1.2)),
            "larger" => Some(Length::Em(1.2)),
            _ => None,
        };
        self.font_size = keyword
            .or_else(|| Length::parse(value))
            .filter(|size| size.is_relative())
            .or(self.font_size)
    }

    fn font_weight(&mut self, v: &str) {
        match v {
            "normal" => (self.font_weight, self.bolder) = (Some(400), false),
            "bold" => (self.font_weight, self.bolder) = (Some(700), false),
            "bolder" => self.bolder = true,
            v => {
                if let Ok(w) = v.parse::<u16>() {
                    (self.font_weight, self.bolder) = (Some(w.clamp(1, 1000)), false);
                }
            }
        }
    }

    fn font_style(&mut self, v: &str) {
        match v {
            "italic" | "oblique" => self.italic = Some(true),
            "normal" => self.italic = Some(false),
            _ => {}
        }
    }

    fn text_align(&mut self, v: &str) {
        self.text_align = text_align(v).or(self.text_align);
    }

    fn white_space(&mut self, v: &str) {
        match v {
            "pre" | "pre-wrap" | "pre-line" | "break-spaces" => self.white_space = Some(true),
            "normal" | "nowrap" => self.white_space = Some(false),
            _ => {}
        }
    }

    /// `border` or one side's `border-*` shorthand on `sides`: a width, a style and a colour in
    /// any order. Each part left out is reset to its initial value (`medium`, `none`), and the
    /// colour is dropped (ink is reader-owned). Dropped whole when a part is neither.
    fn border<const N: usize>(&mut self, sides: [usize; N], v: &str) {
        let (mut width, mut style) = (None, None);
        for part in without_arguments(v).split_whitespace() {
            if let Some(w) = border_width(part) {
                width = Some(w);
            } else if let Some(s) = border_style(part) {
                style = Some(s);
            } else if !is_colour(part) {
                return;
            }
        }
        for side in sides {
            self.border_width[side] = Some(width.unwrap_or(Length::Pt(3.0)));
            self.border_style[side] = Some(style.unwrap_or(false));
        }
    }

    /// `list-style`: only its type is honoured; position and image are dropped (#155).
    fn list_style(&mut self, v: &str) {
        if let Some(t) = v.split_whitespace().find_map(ListStyleType::parse) {
            self.list_style_type = Some(t);
        }
    }

    /// `font-variant-numeric`: `normal`, or figure styles and spacings (`oldstyle-nums`,
    /// `lining-nums`, `tabular-nums`, `proportional-nums`). The other values (`ordinal`,
    /// `slashed-zero`, fractions) are read and dropped; anything else drops the declaration.
    fn font_variant_numeric(&mut self, v: &str) {
        self.numeric = Numeric::parse(v).or(self.numeric);
    }

    /// The `font-variant` shorthand: caps, numeric and ligature values in any order, each part
    /// left out reset to `normal`; `none` turns the ligatures off. Dropped whole when a value
    /// is none of those.
    fn font_variant(&mut self, v: &str) {
        let (mut caps, mut ligatures_on, mut numbers) = (Caps::Normal, true, Vec::new());
        for token in v.split_whitespace() {
            if let Some(c) = Caps::parse(token).filter(|c| *c != Caps::Normal) {
                caps = c;
            } else if token != "normal" && Numeric::parse(token).is_some() {
                numbers.push(token);
            } else if let Some(on) = ligatures(token) {
                ligatures_on = ligatures_on && on;
            } else if !FONT_VARIANT_DROPPED.contains(&token) {
                return;
            }
        }
        let numeric = Numeric::parse(&numbers.join(" ")).unwrap_or_default();
        self.caps = Some(caps);
        self.numeric = Some(numeric);
        self.ligatures = Some(ligatures_on);
    }

    /// `text-decoration-line`, or the `text-decoration` shorthand's line (its colour, style and
    /// thickness are dropped: ink is reader-owned). `overline` and `blink` draw nothing.
    fn text_decoration(&mut self, v: &str) {
        let (mut underline, mut line_through) = (false, false);
        for part in without_arguments(v).split_whitespace() {
            match part {
                "none" => {}
                "underline" => underline = true,
                "line-through" => line_through = true,
                "overline" | "blink" => {}
                "solid" | "double" | "dotted" | "dashed" | "wavy" | "auto" | "from-font" => {}
                p if is_colour(p) || Length::parse(p).is_some() => {}
                _ => return,
            }
        }
        self.decoration = Some((underline, line_through));
    }

    /// The computed style, inheriting from `parent`, before the reading settings (#204): every
    /// length that follows the font size is left in [`Basis`] as a multiple of the body size, and
    /// the lengths themselves are 0 until [`ComputedStyle::apply`] writes them.
    fn resolve(&self, parent: &ComputedStyle) -> ComputedStyle {
        // As a multiple of the body size: only a relative size is ever specified (`font_size`).
        let font_size = self.font_size.map_or(parent.basis.font_size, |l| match l {
            Length::Em(n) => n * parent.basis.font_size,
            Length::Pt(_) => unreachable!("an absolute font size is dropped as it's read"),
        });
        let font_weight = match (self.font_weight, self.bolder) {
            (_, true) => (parent.font_weight + 300).min(900),
            (Some(w), false) => w,
            (None, false) => parent.font_weight,
        };
        let length = |l: Option<Length>| l.map_or(Rel::ZERO, |l| l.rel(font_size).max0());
        let border = std::array::from_fn(|i| match self.border_style[i] {
            Some(true) => self.border_width[i].map_or(Rel::pt(3.0), |l| l.rel(font_size).max0()),
            _ => Rel::ZERO,
        });
        let display = self.display.unwrap_or(Display::Inline);
        let features = Features {
            caps: self.caps.unwrap_or(parent.features.caps),
            numeric: self.numeric.unwrap_or(parent.features.numeric),
            ligatures: self.ligatures.unwrap_or(parent.features.ligatures),
            settings: match &self.feature_settings {
                Some(settings) => (!settings.is_empty()).then(|| settings.clone()),
                None => parent.features.settings.clone(),
            },
        };
        let (underline, line_through) = self.decoration.unwrap_or((false, false));
        let p = &parent.basis;
        let basis = Basis {
            font_size,
            text_indent: self.text_indent.map_or(p.text_indent, |l| l.rel(font_size)),
            margin: self.margin.map(|m| m.map_or(Rel::ZERO, |l| l.rel(font_size))),
            padding: self.padding.map(length),
            border,
            // Computed to a length where it's declared, as CSS has it: an `em` follows this
            // element's size, and its descendants inherit the length.
            letter_spacing: self.letter_spacing.map_or(p.letter_spacing, |l| l.rel(font_size)),
            word_spacing: self.word_spacing.map_or(p.word_spacing, |l| l.rel(font_size)),
        };
        // An `em` is this element's; a percentage waits for layout.
        let size = |spec: Option<Option<SizeSpec>>| match spec.flatten()? {
            SizeSpec::Length(l) => Some(SizeBasis::Length(l.rel(font_size).max0())),
            SizeSpec::Percent(p) => Some(SizeBasis::Percent(p.max(0.0))),
        };
        // The lengths are the reading settings' to write (`ComputedStyle::apply`).
        ComputedStyle {
            display,
            font_size: 0.0,
            font_weight,
            italic: self.italic.unwrap_or(parent.italic),
            line_height: 0.0,
            text_align: self.text_align.unwrap_or(parent.text_align),
            text_indent: 0.0,
            preserve_whitespace: self.white_space.unwrap_or(parent.preserve_whitespace),
            margin: [0.0; 4],
            padding: [0.0; 4],
            border: [0.0; 4],
            list_style_type: self.list_style_type.unwrap_or(parent.list_style_type),
            orphans: self.orphans.unwrap_or(parent.orphans),
            widows: self.widows.unwrap_or(parent.widows),
            break_before: self.break_before.unwrap_or(Break::Auto),
            break_after: self.break_after.unwrap_or(Break::Auto),
            break_inside_avoid: self.break_inside.unwrap_or(false),
            features,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            vertical_align: self.vertical_align.unwrap_or(match display {
                Display::Inline => parent.vertical_align,
                _ => VerticalAlign::Baseline,
            }),
            underline: underline || parent.underline,
            line_through: line_through || parent.line_through,
            text_transform: self.text_transform.unwrap_or(parent.text_transform),
            rtl: self.rtl.unwrap_or(parent.rtl),
            monospace: self.monospace.unwrap_or(parent.monospace),
            font_family: self.font_family.clone().unwrap_or_else(|| parent.font_family.clone()),
            hyphens: self.hyphens.unwrap_or(parent.hyphens),
            dictionary: self.dictionary.unwrap_or(parent.dictionary),
            text_align_last: self.text_align_last.unwrap_or(parent.text_align_last),
            float: self.float.unwrap_or(false),
            size: ReplacedSize::from_basis(self.size.map(size)),
            basis,
        }
    }
}

/// `font-variant-numeric`'s figure style (`onum`, `lnum`) and spacing (`tnum`, `pnum`); the
/// rest of its values are read and dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Numeric {
    pub figures: Option<Figures>,
    pub spacing: Option<FigureSpacing>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figures {
    Oldstyle,
    Lining,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FigureSpacing {
    Tabular,
    Proportional,
}

impl Numeric {
    /// A `font-variant-numeric` value, or `None` for one it can't be. `normal` is neither part.
    fn parse(v: &str) -> Option<Numeric> {
        let mut n = Numeric::default();
        for token in v.split_whitespace() {
            match token {
                "normal" => {}
                "oldstyle-nums" => n.figures = Some(Figures::Oldstyle),
                "lining-nums" => n.figures = Some(Figures::Lining),
                "tabular-nums" => n.spacing = Some(FigureSpacing::Tabular),
                "proportional-nums" => n.spacing = Some(FigureSpacing::Proportional),
                "ordinal" | "slashed-zero" | "diagonal-fractions" | "stacked-fractions" => {}
                _ => return None,
            }
        }
        Some(n)
    }

    /// The OpenType features it asks for, figures first.
    fn tags(self) -> impl Iterator<Item = [u8; 4]> {
        let figures = self.figures.map(|f| match f {
            Figures::Oldstyle => *b"onum",
            Figures::Lining => *b"lnum",
        });
        let spacing = self.spacing.map(|s| match s {
            FigureSpacing::Tabular => *b"tnum",
            FigureSpacing::Proportional => *b"pnum",
        });
        figures.into_iter().chain(spacing)
    }
}

/// The `font-variant` shorthand's values layout doesn't honour: read, so the declaration stands,
/// and dropped.
const FONT_VARIANT_DROPPED: [&str; 14] = [
    "titling-caps",
    "unicase",
    "ruby",
    "full-width",
    "proportional-width",
    "jis78",
    "jis83",
    "jis90",
    "jis04",
    "simplified",
    "traditional",
    "sub",
    "super",
    "historical-forms",
];

/// Whether a shorthand's part reads as a colour (which is dropped): a hex, a colour function
/// (its arguments removed by [`without_arguments`]), or a colour keyword. Anything else (a
/// CSS-wide keyword, a typo) makes the declaration invalid, so it's dropped, as CSS does.
fn is_colour(part: &str) -> bool {
    const FUNCTIONS: [&str; 10] = [
        "rgb()", "rgba()", "hsl()", "hsla()", "hwb()", "lab()", "lch()", "oklab()", "oklch()", "color()",
    ];
    (part.starts_with('#') && part.len() > 1 && part[1..].chars().all(|c| c.is_ascii_hexdigit()))
        || FUNCTIONS.contains(&part)
        || COLOUR_KEYWORDS.split_whitespace().any(|k| k == part)
}

/// CSS's named colours, `transparent` and `currentcolor`.
const COLOUR_KEYWORDS: &str = "transparent currentcolor aliceblue antiquewhite aqua aquamarine azure \
    beige bisque black blanchedalmond blue blueviolet brown burlywood cadetblue chartreuse \
    chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan darkgoldenrod darkgray \
    darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange darkorchid darkred \
    darksalmon darkseagreen darkslateblue darkslategray darkslategrey darkturquoise darkviolet \
    deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite forestgreen fuchsia \
    gainsboro ghostwhite gold goldenrod gray green greenyellow grey honeydew hotpink indianred \
    indigo ivory khaki lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral \
    lightcyan lightgoldenrodyellow lightgray lightgreen lightgrey lightpink lightsalmon \
    lightseagreen lightskyblue lightslategray lightslategrey lightsteelblue lightyellow lime \
    limegreen linen magenta maroon mediumaquamarine mediumblue mediumorchid mediumpurple \
    mediumseagreen mediumslateblue mediumspringgreen mediumturquoise mediumvioletred \
    midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab orange \
    orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff \
    peru pink plum powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon \
    sandybrown seagreen seashell sienna silver skyblue slateblue slategray slategrey snow \
    springgreen steelblue tan teal thistle tomato turquoise violet wheat white whitesmoke yellow \
    yellowgreen";

/// `v` with every function's arguments removed: `1px solid rgb(0, 0, 0)` → `1px solid rgb()`.
fn without_arguments(v: &str) -> String {
    let mut depth = 0;
    let mut out = String::new();
    for c in v.chars() {
        match c {
            '(' => {
                if depth == 0 {
                    out.push('(');
                }
                depth += 1;
            }
            ')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.push(')');
                }
            }
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}
