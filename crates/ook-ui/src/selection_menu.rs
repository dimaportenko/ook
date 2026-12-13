//! The selection menu (#179, #222, #237): Rune's Copy, then Look Up and Search Web, on the Mac's
//! right-click and the iPhone's edit menu. Rune builds the menu and its Copy and hands it here
//! (`El::selection_menu`, anomalyco/rune#6830), on the page, which holds the selection group.
//!
//! A right-click outside the selection selects the word under it first (Rune's macOS behaviour),
//! so the items act on that word.

use rune::{PopupItem, PopupMenu, SelectionMenuContext, Tx};

use crate::State;

/// The engine Search Web opens (#216 decision 4, provisional): Google. DuckDuckGo would be
/// `https://duckduckgo.com/?q=`.
const SEARCH: &str = "https://www.google.com/search?q=";

/// The longest query Search Web sends, in chars (#216).
const QUERY_CAP: usize = 200;

/// Rune's menu with Look Up and Search Web after its Copy, for the selected text. With nothing
/// selected they're disabled, as Rune's Copy is: Shift+F10 or the Menu key on the focused page
/// opens the menu with no selection (Rune's caret browsing), and Search Web would search for
/// nothing.
pub(crate) fn build(_: &State, ctx: &SelectionMenuContext, menu: PopupMenu) -> PopupMenu {
    let selected = !ctx.text().trim().is_empty();
    menu.item(PopupItem::new("look-up", "Look Up").enabled(selected))
        .item(PopupItem::new("search-web", "Search Web").enabled(selected))
}

/// Our items, picked. Rune runs its own (Copy) itself. `ctx.text()` is what Copy copies: no line
/// wraps (`uncopied`), a paragraph break as `\n`.
pub(crate) fn pick(_: &mut State, id: &str, ctx: &SelectionMenuContext, tx: &mut Tx) {
    match id {
        // Over the selection (its visible bounds). Rune trims the term and ignores a blank one.
        "look-up" => tx.look_up(ctx.text(), ctx),
        "search-web" => {
            let url = search_url(ctx.text());
            if let Err(e) = tx.open_url(&url) {
                log::warn!("search {url:?} not opened: {e}");
            }
        }
        _ => {}
    }
}

/// The engine's query for `selected`: trimmed, capped at 200 chars, trimmed again (the cap can
/// land after a space), a paragraph break read as a space, then percent-encoded (RFC 3986's
/// unreserved chars as they are, every other byte as `%XX`).
fn search_url(selected: &str) -> String {
    let capped: String = selected.trim().chars().take(QUERY_CAP).collect();
    let mut url = String::from(SEARCH);
    for b in capped.trim().replace('\n', " ").bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => url.push(b as char),
            _ => url.push_str(&format!("%{b:02X}")),
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The trims either side of the cap (#216): leading space doesn't count toward the 200 chars,
    /// and when the cap lands just after a space, the query doesn't end in one. The headless
    /// `search_web_opens_engine_query` covers the rest through the menu; no fixture selection
    /// puts a space at the cap, and Rune's selections don't start with one.
    #[test]
    fn query_trims_around_the_cap() {
        let a = |n| "a".repeat(n);
        let leading = format!("  {}", a(QUERY_CAP));
        assert_eq!(search_url(&leading), format!("{SEARCH}{}", a(QUERY_CAP)), "first trim");
        let at_cap = format!("{} next", a(QUERY_CAP - 1));
        assert_eq!(
            search_url(&at_cap),
            format!("{SEARCH}{}", a(QUERY_CAP - 1)),
            "second trim"
        );
    }
}
