//! Styling a content document (ADR-0002, #9): stylesheets parsed behind our own [`CssParser`]
//! trait (simplecss today, #14), cascaded per element, then [`ReadingSettings`] applied to the
//! computed style on the reader-owned properties.
//!
//! Two origins (ADR-0002): the bundled RS defaults, then the book's author styles (its sheets,
//! read by `sheets.rs` after the pre-passes, and its `style` attributes). Author `!important`
//! outranks only other author rules; the reading settings beat both.

use std::fmt;

use ook_core::ReadingSettings;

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

/// [`CssParser`] over simplecss.
pub struct SimpleCss;

impl CssParser for SimpleCss {
    fn parse<'a>(&self, css: &'a str) -> Vec<Rule<'a>> {
        simplecss::StyleSheet::parse(css)
            .rules
            .into_iter()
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
        self.0
            .attributes()
            .find(|a| a.name() == local_name)
            .is_some_and(|a| operator.matches(a.value()))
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

/// The properties [`Specified::apply`] honours (#9's allowlist, as far as layout has got): every
/// other author declaration is dropped. A simple `@supports` on one of these is unwrapped (#14).
pub const ALLOWLIST: &[&str] = &[
    "display",
    "font-size",
    "font-weight",
    "font-style",
    "text-align",
    "text-indent",
    "white-space",
    "margin",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
];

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
    /// [`ComputedStyle::root`]), with the reading settings applied after the cascade.
    pub fn compute(&self, element: Element<'_, '_>, parent: &ComputedStyle) -> ComputedStyle {
        let mut specified = Specified::default();
        for d in self.declarations(element) {
            specified.apply(&d);
        }
        reading_settings_override(&mut specified, element);
        specified.resolve(parent)
    }
}

/// ADR-0002: after the cascade, the reading settings own font size, line height, font family,
/// colours and page margins, whatever any origin said, `!important` included. Line height,
/// family and colours never reach [`Specified`]; the root's size and line height come from the
/// settings ([`ComputedStyle::root`]). This drops the rest.
fn reading_settings_override(specified: &mut Specified, element: Element<'_, '_>) {
    let name = element.0.tag_name().name();
    let is = |tags: &[&str]| tags.iter().any(|t| name.eq_ignore_ascii_case(t));
    // The body size is the user's everywhere; only these keep a size relative to it.
    if !is(&["h1", "h2", "h3", "h4", "h5", "h6", "sub", "sup", "small"]) {
        specified.font_size = None;
    }
    // The page margins are the reader's: margins on html and body are ignored.
    if is(&["html", "body"]) {
        specified.margin = [None; 4];
    }
}

/// How an element takes part in layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Block,
    Inline,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Start,
    End,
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
}

/// The base body font size at 100%, in points (ook-reader's 16 px browser default).
pub const BASE_FONT_SIZE: f32 = 16.0;

impl ComputedStyle {
    /// The style the root element inherits from: the reading settings' body font and line height.
    pub fn root(settings: &ReadingSettings) -> ComputedStyle {
        ComputedStyle {
            display: Display::Block,
            font_size: BASE_FONT_SIZE * settings.font_size as f32 / 100.0,
            font_weight: 400,
            italic: false,
            line_height: settings.line_height as f32 / 100.0,
            text_align: TextAlign::Start,
            text_indent: 0.0,
            preserve_whitespace: false,
            margin: [0.0; 4],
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

    fn resolve(self, font_size: f32) -> f32 {
        match self {
            Length::Pt(n) => n,
            Length::Em(n) => n * font_size,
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
}

impl Specified {
    fn apply(&mut self, d: &Declaration<'_>) {
        let value = d.value.trim();
        let lower = value.to_ascii_lowercase();
        match d.name.to_ascii_lowercase().as_str() {
            "display" => {
                self.display = match lower.as_str() {
                    "none" => Some(Display::None),
                    "inline" | "inline-block" => Some(Display::Inline),
                    "block" | "list-item" | "flow-root" => Some(Display::Block),
                    v if v.starts_with("table") => Some(Display::Block),
                    _ => self.display,
                }
            }
            // Only a size relative to the parent's: an absolute one wouldn't follow the reader's
            // size (ADR-0002), so it's dropped and the next one down the cascade stands.
            "font-size" => {
                self.font_size = Length::parse(value)
                    .filter(|size| size.is_relative())
                    .or(self.font_size)
            }
            "font-weight" => match lower.as_str() {
                "normal" => (self.font_weight, self.bolder) = (Some(400), false),
                "bold" => (self.font_weight, self.bolder) = (Some(700), false),
                "bolder" => self.bolder = true,
                v => {
                    if let Ok(w) = v.parse::<u16>() {
                        (self.font_weight, self.bolder) = (Some(w.clamp(1, 1000)), false);
                    }
                }
            },
            "font-style" => match lower.as_str() {
                "italic" | "oblique" => self.italic = Some(true),
                "normal" => self.italic = Some(false),
                _ => {}
            },
            "text-align" => {
                self.text_align = match lower.as_str() {
                    "left" | "start" => Some(TextAlign::Start),
                    "right" | "end" => Some(TextAlign::End),
                    "center" => Some(TextAlign::Center),
                    "justify" => Some(TextAlign::Justify),
                    _ => self.text_align,
                }
            }
            "text-indent" => self.text_indent = Length::parse(value).or(self.text_indent),
            "white-space" => match lower.as_str() {
                "pre" | "pre-wrap" | "pre-line" | "break-spaces" => self.white_space = Some(true),
                "normal" | "nowrap" => self.white_space = Some(false),
                _ => {}
            },
            "margin" => {
                let parts: Option<Vec<Length>> = value.split_whitespace().map(Length::parse).collect();
                let Some(p) = parts else { return };
                let [t, r, b, l] = match p.as_slice() {
                    [a] => [*a; 4],
                    [v, h] => [*v, *h, *v, *h],
                    [t, h, b] => [*t, *h, *b, *h],
                    [t, r, b, l] => [*t, *r, *b, *l],
                    _ => return,
                };
                self.margin = [Some(t), Some(r), Some(b), Some(l)];
            }
            side @ ("margin-top" | "margin-right" | "margin-bottom" | "margin-left") => {
                let i = ["margin-top", "margin-right", "margin-bottom", "margin-left"]
                    .iter()
                    .position(|s| *s == side)
                    .expect("one of the four sides");
                if let Some(l) = Length::parse(value) {
                    self.margin[i] = Some(l);
                }
            }
            // Unknown and not-yet-honoured properties are dropped silently (#9).
            _ => {}
        }
    }

    fn resolve(&self, parent: &ComputedStyle) -> ComputedStyle {
        let font_size = self.font_size.map_or(parent.font_size, |l| l.resolve(parent.font_size));
        let font_weight = match (self.font_weight, self.bolder) {
            (_, true) => (parent.font_weight + 300).min(900),
            (Some(w), false) => w,
            (None, false) => parent.font_weight,
        };
        ComputedStyle {
            display: self.display.unwrap_or(Display::Inline),
            font_size,
            font_weight,
            italic: self.italic.unwrap_or(parent.italic),
            line_height: parent.line_height,
            text_align: self.text_align.unwrap_or(parent.text_align),
            text_indent: self.text_indent.map_or(parent.text_indent, |l| l.resolve(font_size)),
            preserve_whitespace: self.white_space.unwrap_or(parent.preserve_whitespace),
            margin: self.margin.map(|m| m.map_or(0.0, |l| l.resolve(font_size))),
        }
    }
}
