//! The voice for a passage's language (slice 16, #387): [`voice_for`] picks one of the installed
//! voices for the first of a passage's language tags (innermost first) that has any. Pure: the
//! caller lists the voices (`Speech::voices()` in `ook-ui`) and passes the answer on as the
//! utterance's voice id.

/// A voice's quality tier, worst first: `Premium` outranks `Enhanced` outranks `Standard`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Quality {
    #[default]
    Standard,
    Enhanced,
    Premium,
}

/// An installed voice, as far as the pick needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Voice<'a> {
    /// The platform's identifier for it, what [`voice_for`] returns.
    pub id: &'a str,
    /// Its BCP 47 tag (`fr-CA`; `en_US` is read as `en-US`).
    pub language: &'a str,
    pub quality: Quality,
    /// Whether it is the system's default voice.
    pub is_default: bool,
}

/// A well-formed language tag, lowercased: its primary subtag and its region (two letters or three
/// digits), if it has one.
struct Tag {
    primary: String,
    region: Option<String>,
    whole: String,
}

/// `tag` as a language: `None` for a private-use tag (`x-local`, `i-…`) or a malformed one (blank,
/// a primary subtag that isn't two or three letters, a subtag that isn't 1–8 letters or digits).
fn parse(tag: &str) -> Option<Tag> {
    let whole = tag.trim().replace('_', "-").to_ascii_lowercase();
    let mut subtags = whole.split('-');
    let primary = subtags.next()?;
    if !(2..=3).contains(&primary.len()) || !primary.chars().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    let mut region = None;
    for (i, sub) in subtags.enumerate() {
        if !(1..=8).contains(&sub.len()) || !sub.chars().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        let is_region = (sub.len() == 2 && sub.chars().all(|c| c.is_ascii_alphabetic()))
            || (sub.len() == 3 && sub.chars().all(|c| c.is_ascii_digit()));
        // After the language and an optional script, before any variant or extension.
        if is_region && region.is_none() && i <= 1 {
            region = Some(sub.to_owned());
        }
    }
    Some(Tag {
        primary: primary.to_owned(),
        region,
        whole,
    })
}

/// How good a candidate voice is, greater first: in the tag's own region, in the default voice's,
/// in the language's home region, then its quality.
type Rank = (bool, bool, bool, Quality);

/// The region `wanted` is read in when neither the tag nor the reader has a voice to say which
/// (#405): the tag has no region, or no voice is in its own (`fr-BE`). Only for the languages Apple
/// ships voices for in more than one region; any other goes straight to quality. English comes to
/// this only when the default voice has no English region to lend: `en-US`, as Apple does. Chinese
/// is `zh-TW` for Traditional (the script `Hant`, or no script and `HK` or `MO`), else `zh-CN`.
fn home_region(wanted: &Tag) -> Option<&'static str> {
    Some(match wanted.primary.as_str() {
        "en" => "us",
        "es" => "es",
        "fr" => "fr",
        "nl" => "nl",
        "pt" => "pt",
        // The second subtag is the script, or the region when there is none.
        "zh" if matches!(wanted.whole.split('-').nth(1), Some("hant" | "hk" | "mo")) => "tw",
        "zh" => "cn",
        _ => return None,
    })
}

/// The id of the voice to read a passage in, given its language `tags`, innermost first. For each
/// well-formed tag in turn:
///
/// - a voice whose language is exactly the tag;
/// - else one with the same primary subtag (`fr` for `fr-CA`), preferring the tag's own region,
///   then the system default voice's region, then the language's home region ([`home_region`]),
///   then the better quality;
/// - among equals, the earlier one listed.
///
/// The first tag that has any voice wins. Private-use and malformed tags are skipped, as are
/// languages with no voice, so a passage goes outward. `None` when no tag has one: set no voice,
/// and the system's default reads it.
pub fn voice_for<'a>(tags: &[&str], voices: &[Voice<'a>]) -> Option<&'a str> {
    let default_region = voices
        .iter()
        .find(|v| v.is_default)
        .and_then(|v| parse(v.language))
        .and_then(|t| t.region);
    let parsed: Vec<(&Voice, Tag)> = voices.iter().filter_map(|v| Some((v, parse(v.language)?))).collect();
    // The best of `candidates`: the tag's own region (`own`), then the default's, then the
    // language's home, then quality. The first listed wins a tie.
    let best = |candidates: Vec<&(&Voice<'a>, Tag)>, own: Option<&str>, home: Option<&str>| {
        let mut best: Option<(&Voice<'a>, Rank)> = None;
        for (voice, tag) in candidates {
            let key = (
                own.is_some() && tag.region.as_deref() == own,
                default_region.is_some() && tag.region == default_region,
                home.is_some() && tag.region.as_deref() == home,
                voice.quality,
            );
            if best.is_none_or(|(_, k)| key > k) {
                best = Some((voice, key));
            }
        }
        best.map(|(v, _)| v.id)
    };
    tags.iter().filter_map(|t| parse(t)).find_map(|tag| {
        let exact: Vec<_> = parsed.iter().filter(|(_, v)| v.whole == tag.whole).collect();
        if exact.is_empty() {
            best(
                parsed.iter().filter(|(_, v)| v.primary == tag.primary).collect(),
                tag.region.as_deref(),
                home_region(&tag),
            )
        } else {
            best(exact, None, None)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v<'a>(id: &'a str, language: &'a str) -> Voice<'a> {
        Voice {
            id,
            language,
            quality: Quality::Standard,
            is_default: false,
        }
    }

    fn pick(tags: &[&str], voices: &[Voice]) -> Option<String> {
        voice_for(tags, voices).map(str::to_owned)
    }

    #[test]
    fn an_exact_tag_beats_the_same_language_in_another_region() {
        let voices = [v("fr-fr", "fr-FR"), v("fr-ca", "fr-CA")];
        assert_eq!(pick(&["fr-CA"], &voices).as_deref(), Some("fr-ca"));
        // Case and `_` don't matter.
        assert_eq!(pick(&["FR_ca"], &voices).as_deref(), Some("fr-ca"));
    }

    #[test]
    fn the_primary_subtag_matches_when_no_voice_is_exact() {
        let voices = [v("en", "en-US"), v("fr-fr", "fr-FR")];
        assert_eq!(pick(&["fr-CA"], &voices).as_deref(), Some("fr-fr"));
        assert_eq!(pick(&["fr"], &voices).as_deref(), Some("fr-fr"));
        assert_eq!(pick(&["fr-Latn-CH"], &voices).as_deref(), Some("fr-fr"));
    }

    #[test]
    fn the_default_voices_region_is_preferred_to_the_home_region_and_quality() {
        let mut default = v("en-gb", "en-GB");
        default.is_default = true;
        let mut better = v("en-us", "en-US");
        better.quality = Quality::Premium;
        let voices = [better, default, v("de", "de-DE")];
        assert_eq!(pick(&["en"], &voices).as_deref(), Some("en-gb"));
        // With no voice in the default's region or the home region, quality decides.
        let mut default = v("fr", "fr-FR");
        default.is_default = true;
        let mut enhanced = v("en-au", "en-AU");
        enhanced.quality = Quality::Enhanced;
        let voices = [v("en-ie", "en-IE"), enhanced, default];
        assert_eq!(pick(&["en"], &voices).as_deref(), Some("en-au"));
    }

    #[test]
    fn the_tags_own_region_is_preferred_to_the_defaults_and_the_home() {
        let mut default = v("fr-ch", "fr-CH");
        default.is_default = true;
        let voices = [v("fr-fr", "fr-FR"), default, v("fr-ca", "fr-CA")];
        // The script keeps this from being an exact match.
        assert_eq!(pick(&["fr-Latn-CA"], &voices).as_deref(), Some("fr-ca"));
        assert_eq!(
            pick(&["fr-BE"], &voices).as_deref(),
            Some("fr-ch"),
            "no own region: the default's"
        );
    }

    #[test]
    fn a_tag_with_no_region_is_read_in_the_languages_home_region_whatever_is_listed_first() {
        for (tag, away, home) in [
            ("en", "en-AU", "en-US"),
            ("es", "es-MX", "es-ES"),
            ("fr", "fr-CA", "fr-FR"),
            ("nl", "nl-BE", "nl-NL"),
            ("pt", "pt-BR", "pt-PT"),
        ] {
            let voices = [v(away, away), v(home, home)];
            assert_eq!(pick(&[tag], &voices).as_deref(), Some(home), "{tag}");
        }
    }

    #[test]
    fn the_home_region_is_preferred_to_quality() {
        let mut better = v("fr-ca", "fr-CA");
        better.quality = Quality::Premium;
        let voices = [better, v("fr-fr", "fr-FR")];
        assert_eq!(pick(&["fr"], &voices).as_deref(), Some("fr-fr"));
    }

    #[test]
    fn traditional_chinese_is_at_home_in_taiwan_and_the_rest_in_china() {
        // The wrong one is listed first.
        for (tag, away, home) in [
            ("zh-Hant", "zh-CN", "zh-TW"),
            ("zh-HK", "zh-CN", "zh-TW"),
            ("ZH_hant_HK", "zh-CN", "zh-TW"),
            ("zh-MO", "zh-CN", "zh-TW"),
            ("zh", "zh-TW", "zh-CN"),
            ("zh-Hans", "zh-TW", "zh-CN"),
            ("zh-Hans-HK", "zh-TW", "zh-CN"),
        ] {
            let voices = [v(away, away), v(home, home)];
            assert_eq!(pick(&[tag], &voices).as_deref(), Some(home), "{tag}");
        }
    }

    #[test]
    fn a_language_with_no_home_region_goes_straight_to_quality() {
        let mut better = v("de-at", "de-AT");
        better.quality = Quality::Enhanced;
        let voices = [v("de-de", "de-DE"), better];
        assert_eq!(pick(&["de"], &voices).as_deref(), Some("de-at"));
    }

    #[test]
    fn quality_runs_premium_enhanced_standard_and_the_first_listed_breaks_a_tie() {
        let q = |id, quality| Voice {
            quality,
            ..v(id, "de-DE")
        };
        let voices = [
            q("a", Quality::Standard),
            q("b", Quality::Enhanced),
            q("c", Quality::Premium),
            q("d", Quality::Premium),
        ];
        assert_eq!(pick(&["de"], &voices).as_deref(), Some("c"));
        assert_eq!(pick(&["de"], &voices[..2]).as_deref(), Some("b"));
        assert_eq!(pick(&["de"], &voices[..1]).as_deref(), Some("a"));
    }

    #[test]
    fn private_use_malformed_and_voiceless_tags_are_skipped_outward() {
        let voices = [v("en", "en-US"), v("fr", "fr-FR")];
        for skipped in [
            "x-local",
            "i-klingon",
            "",
            "  ",
            "english",
            "f",
            "fr-",
            "fr--CA",
            "fr-toolongsub",
        ] {
            assert_eq!(pick(&[skipped, "en"], &voices).as_deref(), Some("en"), "{skipped:?}");
        }
        // Latin has no voice: the next tag out reads it.
        assert_eq!(pick(&["la", "en-GB"], &voices).as_deref(), Some("en"));
        // The innermost tag with a voice wins.
        assert_eq!(pick(&["fr", "en"], &voices).as_deref(), Some("fr"));
    }

    #[test]
    fn no_voice_for_any_tag_is_none() {
        assert_eq!(voice_for(&["la", "x-local", "tlh"], &[v("en", "en-US")]), None);
        assert_eq!(voice_for(&[], &[v("en", "en-US")]), None);
        assert_eq!(voice_for(&["en"], &[]), None);
    }
}
