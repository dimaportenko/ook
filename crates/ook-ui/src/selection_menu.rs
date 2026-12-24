//! The selection menu (#179, #222, #237, #268, #386): Rune's Copy, then Look Up, Search Web, Ask AI
//! and Speak, on the Mac's right-click and the iPhone's edit menu. Rune builds the menu and its Copy and hands
//! it here (`El::selection_menu`, anomalyco/rune#6830), on the page, which holds the selection
//! group.
//!
//! A right-click outside the selection selects the word under it first (Rune's macOS behaviour),
//! so the items act on that word.

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, PopupItem, PopupMenu, SelectionMenuContext, Tx, WindowPointerKind};

use crate::State;
use crate::gesture::TOUCH_SLOP;

/// The engine Search Web opens (#216 decision 4, provisional): Google. DuckDuckGo would be
/// `https://duckduckgo.com/?q=`.
const SEARCH: &str = "https://www.google.com/search?q=";

/// The longest query Search Web sends, in chars (#216).
const QUERY_CAP: usize = 200;

/// Rune's menu with Look Up, Search Web, Ask AI and Speak after its Copy, for the selected text.
/// With nothing selected they're disabled, as Rune's Copy is: Shift+F10 or the Menu key on the
/// focused page opens the menu with no selection (Rune's caret browsing), and Search Web would
/// search for nothing. While a passage is being read, Speak is Stop Speaking, enabled with or
/// without a selection (slice 16, decision 3): the menu reads that as it's built, so one
/// that's open when the reading ends stays as it was.
pub(crate) fn build(s: &State, ctx: &SelectionMenuContext, menu: PopupMenu) -> PopupMenu {
    s.menu_tap.menu_opens(s.services.ios);
    let selected = !ctx.text().trim().is_empty();
    let speak = if s.speaking.is_active() {
        PopupItem::new("stop-speaking", "Stop Speaking")
    } else {
        PopupItem::new("speak", "Speak").enabled(selected)
    };
    menu.item(PopupItem::new("look-up", "Look Up").enabled(selected))
        .item(PopupItem::new("search-web", "Search Web").enabled(selected))
        .item(PopupItem::new("ask-ai", "Ask AI").enabled(selected))
        .item(speak)
}

/// `text` with Rune's menu as it is, heard by [`MenuTap`]: the selectable text off the page (the
/// Acknowledgements, the chat).
pub(crate) fn plain(text: El) -> El {
    let build = |s: &State, _: &SelectionMenuContext, menu| {
        s.menu_tap.menu_opens(s.services.ios);
        menu
    };
    text.selection_menu(build, |_: &mut State, _, _, _| {})
}

/// Our items, picked. Rune runs its own (Copy) itself. `ctx.text()` is what Copy copies: no line
/// wraps (`uncopied`), a paragraph break as `\n`.
pub(crate) fn pick(s: &mut State, id: &str, ctx: &SelectionMenuContext, tx: &mut Tx) {
    s.menu_tap.menu_closed();
    match id {
        // Over the selection's bounding box: Rune trims the term and ignores a blank one. Rune's
        // macOS placement reads a box up to 72 pt tall as one line, so for a selection of two or
        // three lines the popover's overlay lands on the second line's left edge, in a font as
        // tall as the box's 78 %. Rune gives the menu no line boxes (the Rune issue drafted on
        // #237); the walk (#224) checks it.
        "look-up" => tx.look_up(ctx.text(), ctx),
        // The browser's URL carries the selected text: the log doesn't.
        "search-web" => {
            if let Err(e) = tx.open_url(&search_url(ctx.text())) {
                log::warn!("Search Web not opened: {e}");
            }
        }
        // What the chrome's Ask AI does (decision 1 on #264), with the menu's text.
        "ask-ai" => crate::chat::ask_about(s, Some(ctx.text()), tx),
        // Read aloud, what Copy copies (slice 16, decision 2), in the passage's language's voice (#387).
        "speak" => crate::speak::speak(s, ctx),
        "stop-speaking" => crate::speak::stop(s),
        _ => {}
    }
}

/// The engine's query for `selected`: trimmed, capped at 200 chars, trimmed again (the cap can
/// land after a space), a paragraph break read as a space, then percent-encoded (RFC 3986's
/// unreserved chars as they are, every other byte as `%XX`). At most 2,400 bytes of query (200
/// chars of 4 UTF-8 bytes, 3 each encoded), well under Rune's 8,192-byte link limit.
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

/// The `El::trace_name` of a button that leaves the selection as it is (`keeps_text_selection`), for
/// [`MenuTap`]: Rune's window pointer hook names no other part of an element.
pub(crate) const KEEPS_SELECTION: &str = "keeps-selection";

/// The tap that closes the edit menu, which also clears the selection (ADR-0005 rule 4 (a)).
///
/// A workaround (#417): Rune `6069225` takes a finger away while the menu is up, so no element hears
/// it lift, and Rune doesn't clear the selection itself. The window's pointer hook still hears both
/// ends of it. The hook can't tell a lift from a touch the system cancels, so one cancelled while the
/// menu is up clears the selection too. Drop this, `plain` and `KEEPS_SELECTION` once
/// `rune_gap_tap_with_edit_menu_up_clears_selection` passes (anomalyco/rune#11974).
///
/// Shared by the hook, which gets no state, and `State`, whose `poll` clears.
#[derive(Clone, Default)]
pub(crate) struct MenuTap(Rc<Cell<Phase>>);

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Idle,
    /// A menu was built, and nothing was pressed since. Rune says when an item of ours is picked, not
    /// when the menu goes any other way (Copy), so it may be gone: a tap then clears the selection
    /// anyway, and only a touch the system cancels, the first after it, clears one it shouldn't.
    MenuUp,
    /// A finger went down here with the menu up.
    Down([f32; 2]),
    /// And lifted there again.
    Tapped,
}

impl MenuTap {
    /// Only on iOS: a finger's menu, which AppKit's isn't, and the hook doesn't say what pressed.
    fn menu_opens(&self, ios: bool) {
        if ios {
            self.0.set(Phase::MenuUp);
        }
    }

    fn menu_closed(&self) {
        self.0.set(Phase::Idle);
    }

    /// What `App::on_window_pointer` reports, after Rune dealt with it.
    pub(crate) fn hear(&self, ev: &rune::WindowPointerEvent) {
        match (ev.kind(), self.0.get()) {
            (WindowPointerKind::Down, Phase::MenuUp) => self.0.set(Phase::Down(ev.pos())),
            // A second finger: no tap.
            (WindowPointerKind::Down, Phase::Down(_)) => self.0.set(Phase::Idle),
            (WindowPointerKind::Up, Phase::Down([x, y])) => {
                let [to_x, to_y] = ev.pos();
                let tap = (to_x - x).hypot(to_y - y) <= TOUCH_SLOP;
                let closes = tap && ev.trace_name() != Some(KEEPS_SELECTION);
                self.0.set(if closes { Phase::Tapped } else { Phase::Idle });
            }
            _ => {}
        }
    }

    /// Whether such a tap ended since the last call.
    pub(crate) fn take(&self) -> bool {
        let tapped = matches!(self.0.get(), Phase::Tapped);
        if tapped {
            self.0.set(Phase::Idle);
        }
        tapped
    }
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
