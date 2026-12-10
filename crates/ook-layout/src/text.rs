//! Char properties the inline features need (#159): combining marks, which belong to the letter
//! before them, the chars that join a word for `text-transform: capitalize`, and titlecase.

use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategory, GeneralCategoryGroup};

/// Whether `c` extends the char before it into one grapheme: a combining mark (`Mn`, `Mc`,
/// `Me`), or a zero-width joiner.
pub(crate) fn extends(c: char) -> bool {
    c == '\u{200D}' || GeneralCategoryGroup::Mark.contains(CodePointMapData::<GeneralCategory>::new().get(c))
}

/// Whether `c`, before a letter, keeps it in the same word for `capitalize`: a letter or digit,
/// a combining mark (`e` + U+0301 is one letter), or a char that joins a word's parts (UAX #29's
/// apostrophes and middle dots, a soft hyphen).
pub(crate) fn in_word(c: char) -> bool {
    c.is_alphanumeric()
        || extends(c)
        || matches!(
            c,
            '\'' | '\u{2019}' | '\u{00B7}' | '\u{2027}' | '\u{05F3}' | '\u{05F4}' | '\u{00AD}' | '\u{200C}'
        )
}

/// `c` in titlecase, for the first letter of a word: as uppercase, except for the letters whose
/// titlecase differs (`ﬁ` → `Fi`, `ǆ` → `ǅ`). Greek letters with a ypogegrammeni and an accent
/// fall back to uppercase.
pub(crate) fn titlecase(c: char) -> TitleCase {
    let special: Option<&'static str> = match c {
        '\u{FB00}' => Some("Ff"),
        '\u{FB01}' => Some("Fi"),
        '\u{FB02}' => Some("Fl"),
        '\u{FB03}' => Some("Ffi"),
        '\u{FB04}' => Some("Ffl"),
        '\u{FB05}' | '\u{FB06}' => Some("St"),
        '\u{0587}' => Some("\u{0535}\u{0582}"),
        '\u{FB13}' => Some("\u{0544}\u{0576}"),
        '\u{FB14}' => Some("\u{0544}\u{0565}"),
        '\u{FB15}' => Some("\u{0544}\u{056B}"),
        '\u{FB16}' => Some("\u{054E}\u{0576}"),
        '\u{FB17}' => Some("\u{0544}\u{056D}"),
        _ => None,
    };
    if let Some(s) = special {
        return TitleCase::Many(s.chars());
    }
    let one = match c {
        '\u{01C4}'..='\u{01C6}' => '\u{01C5}',
        '\u{01C7}'..='\u{01C9}' => '\u{01C8}',
        '\u{01CA}'..='\u{01CC}' => '\u{01CB}',
        '\u{01F1}'..='\u{01F3}' => '\u{01F2}',
        // Alpha, eta and omega with a ypogegrammeni: the titlecase keeps it, as a prosgegrammeni.
        '\u{1F80}'..='\u{1F87}' | '\u{1F90}'..='\u{1F97}' | '\u{1FA0}'..='\u{1FA7}' => {
            char::from_u32(c as u32 + 8).unwrap_or(c)
        }
        '\u{1F88}'..='\u{1F8F}' | '\u{1F98}'..='\u{1F9F}' | '\u{1FA8}'..='\u{1FAF}' => c,
        '\u{1FB3}' | '\u{1FBC}' => '\u{1FBC}',
        '\u{1FC3}' | '\u{1FCC}' => '\u{1FCC}',
        '\u{1FF3}' | '\u{1FFC}' => '\u{1FFC}',
        _ => return TitleCase::Upper(c.to_uppercase()),
    };
    TitleCase::One(Some(one))
}

/// The chars of [`titlecase`].
pub(crate) enum TitleCase {
    Many(std::str::Chars<'static>),
    One(Option<char>),
    Upper(std::char::ToUppercase),
}

impl Iterator for TitleCase {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        match self {
            TitleCase::Many(chars) => chars.next(),
            TitleCase::One(c) => c.take(),
            TitleCase::Upper(upper) => upper.next(),
        }
    }
}
