//! Which links in a reply open (#270, spec #264 story 14): only `http`, `https` and `mailto`, so
//! a reply can never open anything else on the reader's device. Ported from ook-reader's
//! `src/chat/markdown.rs` (`SAFE_PREFIXES`, `safe_href`) at `549b83d`, without its block tree:
//! `rune_kit::Markdown` parses replies now, and `ook-ui` asks [`safe_href`] of every destination
//! it hands over, both to draw a link at all and to open it.

/// The schemes a reply's link may open, lowercased.
const SAFE_PREFIXES: [&str; 3] = ["http://", "https://", "mailto:"];

/// What a reply's link to `dest` opens: `dest` with its scheme lowercased when it's `http://`,
/// `https://` or `mailto:` in any case, `mailto:` + `dest` for a bare e-mail address (an e-mail
/// autolink, `<me@example.com>`, which `rune_kit::Markdown` hands over without its `mailto:`),
/// and `None` for anything else: other schemes, relative links, fragments, a scheme with no host
/// or address after it, and anything with whitespace or a control character inside. Surrounding
/// spaces don't count.
pub fn safe_href(dest: &str) -> Option<String> {
    let dest = dest.trim();
    if is_email(dest) {
        return Some(format!("mailto:{dest}"));
    }
    if dest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    SAFE_PREFIXES.into_iter().find_map(|prefix| {
        let head = dest.get(..prefix.len())?;
        let rest = &dest[prefix.len()..];
        // A host (or an address, for `mailto:`) must follow the scheme.
        let addressed = !rest.is_empty() && !rest.starts_with(['/', '?', '#']);
        (head.eq_ignore_ascii_case(prefix) && addressed).then(|| format!("{prefix}{rest}"))
    })
}

/// Whether `s` is an e-mail address as CommonMark's e-mail autolink takes one: a local part of
/// letters, digits and ``.!#$%&'*+/=?^_`{|}~-``, an `@`, then dot-separated labels of letters,
/// digits and inner hyphens, each at most 63 long. ook-reader knew this from pulldown-cmark's
/// `LinkType::Email`; Rune doesn't say which kind a link was, so its grammar decides here. An
/// inline link written to a bare address (`[x](me@example.com)`) becomes `mailto:` too.
fn is_email(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    let local_ok = !local.is_empty()
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b));
    let label_ok = |l: &str| {
        let b = l.as_bytes();
        !b.is_empty()
            && b.len() <= 63
            && b[0].is_ascii_alphanumeric()
            && b[b.len() - 1].is_ascii_alphanumeric()
            && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
    };
    local_ok && domain.split('.').all(label_ok)
}

#[cfg(test)]
mod tests {
    //! Ported from ook-reader's `chat/markdown.rs` tests, each now on the destination alone: the
    //! scheme rules (`safe_schemes_become_links`, `the_scheme_is_matched_in_any_case_and_lowercased`,
    //! `other_links_keep_only_their_text`, `autolinks_are_links`). The ones that pinned the block
    //! tree are dropped (see the commit): Rune's parser resolves references, nests formatting and
    //! images in links, and keeps a refused link's formatting (`Markdown::link_targets`).

    use super::safe_href;

    #[test]
    fn safe_schemes_become_links() {
        for dest in ["https://a.example", "http://b.example/x?y=1", "mailto:c@example.com"] {
            assert_eq!(safe_href(dest).as_deref(), Some(dest));
        }
    }

    #[test]
    fn the_scheme_is_matched_in_any_case_and_lowercased() {
        assert_eq!(
            safe_href("HTTPS://Example.com/Path").as_deref(),
            Some("https://Example.com/Path")
        );
        assert_eq!(safe_href("Http://x.example").as_deref(), Some("http://x.example"));
        assert_eq!(
            safe_href(" MailTo:y@example.com").as_deref(),
            Some("mailto:y@example.com")
        );
    }

    #[test]
    fn other_links_keep_only_their_text() {
        for dest in [
            "javascript:alert(1)",
            "notes.md",
            "data:text/html,hi",
            "#top",
            "file:///etc/passwd",
            "https:x",
            "ook:book/1",
            "tel:+15555550100",
            "",
            "@example.com",
            "me@",
            "me@-x.example",
            "me@x..example",
            "a b@example.com",
            "https://",
            "http:///etc/passwd",
            "https://?q",
            "mailto:",
            "https://a b.example",
            "https://x.example/\u{0}",
            "https://x.example/\nok",
        ] {
            assert_eq!(safe_href(dest), None, "{dest:?}");
        }
    }

    #[test]
    fn autolinks_are_links() {
        assert_eq!(safe_href("https://x.example/a").as_deref(), Some("https://x.example/a"));
        assert_eq!(safe_href("me@example.com").as_deref(), Some("mailto:me@example.com"));
        assert_eq!(
            safe_href("first.o'last+tag@mail.x-y.example").as_deref(),
            Some("mailto:first.o'last+tag@mail.x-y.example")
        );
    }
}
