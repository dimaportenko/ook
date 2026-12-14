//! The passage (#268, ticket 5 of #264): Ask AI, the chrome's or the selection menu's, takes the
//! page's selection, renders it into the book's **prompt template**, clears the selection and
//! sends it. What's asserted is what the scripted provider was sent (`Script::sent`), what the
//! reader sees in the panel and on the page, never `State`. Input goes in as the platform sends
//! it: a mouse drag or a long press selects, a click or a tap presses Ask AI, a right-click or the
//! edit menu opens the menu.

use ook_ai::Role;
use ook_ai::prompt::{Passage, render};
use ook_core::ai::{DEFAULT_PROMPT_TEMPLATE, MAX_PASSAGE_CHARS};
use ook_core::library::PromptTemplateScope;
use ook_ui::Services;
use ook_ui::testing::{self, Script, TestLibrary, settle};
use rune::{Key, KeyEvent, Mods};

use crate::chat::{PLAIN_REPLY, ask, keyed, mac_with, on_screen, open_chat, phone_with, plain, reply_shown};
use crate::selection::{copy, drag_words, edge_word, long_press, page_text, right_click};
use crate::settings::{Rt, centre_of, click, press, tap};

const TITLE: &str = "The Adventures of Sherlock Holmes";
const AUTHOR: &str = "Arthur Conan Doyle";
/// The ToC's label for spine 3, where `league` opens.
const LEAGUE: &str = "II. THE RED-HEADED LEAGUE";
/// What `drag_words(rt, "Sherlock", "autumn")` selects on the league's first page.
const AUTUMN: &str = "Sherlock Holmes, one day in the autumn";

/// The messages `script` was sent, one list per request, as (role, text).
fn sent(script: &Script) -> Vec<Vec<(Role, String)>> {
    script
        .sent()
        .iter()
        .map(|messages| messages.iter().map(|m| (m.role(), m.text().to_owned())).collect())
        .collect()
}

/// The one message `script` was sent, as its only request's only message, from the reader.
fn the_question(rt: &Rt, script: &Script) -> String {
    testing::reply_waits(rt, script);
    let sent = sent(script);
    assert_eq!(sent.len(), 1, "one request: {sent:?}");
    assert_eq!(sent[0].len(), 1, "one message: {sent:?}");
    assert_eq!(sent[0][0].0, Role::User);
    sent[0][0].1.clone()
}

/// The default template around `text` on the league's page, for the loose fixture, as the chat
/// sends it (`Conversation::ask` trims a question).
fn default_message(text: &str) -> String {
    trimmed(render(
        DEFAULT_PROMPT_TEMPLATE,
        &Passage {
            title: TITLE,
            author: Some(AUTHOR),
            chapter: Some(LEAGUE),
            text,
        },
    ))
}

fn trimmed(message: String) -> String {
    message.trim().to_owned()
}

/// A click on Ask AI in the chrome.
fn press_ask_ai(rt: &mut Rt) {
    let ask_ai = centre_of(rt, "chrome-ask-ai");
    click(rt, ask_ai);
    assert!(testing::chat_open(rt), "Ask AI opened the chat");
}

/// Ask AI with a selection sends it, in the template, as the chat's first message, and clears it:
/// the passage shows as the reader's message, and ⌘C has nothing left to copy once the panel
/// closes. On the Mac (a drag, then a click) and the iPhone (a long press, then a tap).
#[test]
fn ask_ai_takes_and_clears_passage() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    drag_words(&mut rt, "Sherlock", "autumn");
    press_ask_ai(&mut rt);
    let message = the_question(&rt, &script);
    assert_eq!(message, default_message(AUTUMN));
    script.release_all();
    testing::take_reply(&mut rt, &script);
    assert_eq!(
        testing::chat_messages(&rt),
        [(true, message), (false, PLAIN_REPLY.to_owned())],
        "the passage is the reader's message, and the reply follows"
    );
    press(&mut rt, Key::Escape);
    assert_eq!(copy(&mut rt), None, "the selection was cleared");

    let script = plain();
    let mut rt = phone_with(keyed(), [script.clone()]);
    let (word, at) = edge_word(&rt, false);
    long_press(&mut rt, at);
    // The edit menu's up; a tap outside it on the chrome dismisses it, as UIKit does, and presses
    // Ask AI.
    rt.resolve_popup(None).expect("the edit menu dismissed");
    let ask_ai = centre_of(&rt, "chrome-ask-ai");
    tap(&mut rt, ask_ai);
    assert!(testing::chat_open(&rt));
    assert_eq!(the_question(&rt, &script), default_message(&word), "iPhone");
    press(&mut rt, Key::Escape);
    assert_eq!(copy(&mut rt), None, "iPhone: the selection was cleared");
}

/// Ask AI with nothing selected, or only a space, opens an empty chat: nothing is sent, the
/// chat's runtime isn't built, and the composer waits for a question (ook-reader's
/// `a_blank_ask_messages_nothing`, through the button).
#[test]
fn ask_ai_without_selection_opens_empty_chat() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    press_ask_ai(&mut rt);
    settle(&mut rt);
    assert!(testing::chat_messages(&rt).is_empty());
    assert_eq!(reply_shown(&rt), None);
    assert!(!testing::chat_runtime_started(&rt), "nothing was sent");
    press(&mut rt, Key::Escape);

    let space = page_text(&rt).find(' ').unwrap();
    rt.update(|_, tx| tx.select_text("text-0-0", space..space + 1));
    rt.frame(0.0);
    assert_eq!(copy(&mut rt).as_deref(), Some(" "), "a space is selected");
    press_ask_ai(&mut rt);
    settle(&mut rt);
    assert!(testing::chat_messages(&rt).is_empty(), "a blank selection asked");
    assert!(!testing::chat_runtime_started(&rt));
    assert!(sent(&script).is_empty());
}

/// A library book's passage goes in the book's own template, with its title, author and chapter
/// filled in from the library row and the ToC, not the global one beside it. The row is made to
/// differ from the EPUB (another title, no author), so reading the byline instead of the row, or
/// a row with no author, shows.
#[test]
fn ask_ai_uses_the_book_s_template() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("league");
    let db = rusqlite::Connection::open(library.config().app_dir.join("library.sqlite3")).unwrap();
    db.execute(
        "UPDATE books SET title = 'On the Shelf', author = NULL WHERE id = ?1",
        [id],
    )
    .unwrap();
    let store = library.library();
    store
        .save_prompt_template(PromptTemplateScope::Global, "Global: {selection}")
        .unwrap();
    store
        .save_prompt_template(
            PromptTemplateScope::Book(id),
            "Book: {title} / {author} / {chapter}\n{selection}",
        )
        .unwrap();
    let script = plain();
    let services = testing::with_replies(testing::with_secrets(library.services(), keyed()), [script.clone()]);
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    let cover = centre_of(&rt, &format!("cover-{id}"));
    click(&mut rt, cover);
    testing::jump_to(&mut rt, 3);
    settle(&mut rt);

    drag_words(&mut rt, "Sherlock", "autumn");
    press_ask_ai(&mut rt);
    assert_eq!(
        the_question(&rt, &script),
        format!("Book: On the Shelf /  / {LEAGUE}\n> {AUTUMN}")
    );
}

/// A loose book's passage goes in the default template with no library, and in the global one
/// when there's a library (a loose book has no template of its own), with the title and author
/// from the book's own metadata. A page the ToC doesn't name (here a book with no ToC) leaves
/// `{chapter}` empty, as ook-reader did (its
/// `a_page_with_no_toc_chapter_leaves_the_chapter_placeholder_empty`), never the chrome's
/// "Chapter 1 of 1".
#[test]
fn a_loose_book_asks_with_the_default_template() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    drag_words(&mut rt, "Sherlock", "autumn");
    press_ask_ai(&mut rt);
    let message = the_question(&rt, &script);
    assert_eq!(message, default_message(AUTUMN));
    assert!(message.starts_with("Я читаю *"), "the Ukrainian default: {message}");

    let library = TestLibrary::new();
    library
        .library()
        .save_prompt_template(
            PromptTemplateScope::Global,
            "[{chapter}] {title} by [{author}]: {selection}",
        )
        .unwrap();
    let script = plain();
    let services = Services {
        publication: Some(ook_ui::Source::CompiledIn(crate::images::epub(
            "No ToC",
            &["<p>Watson waited by the fire.</p>"],
            vec![],
        ))),
        ..testing::with_replies(testing::with_secrets(library.services(), keyed()), [script.clone()])
    };
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    drag_words(&mut rt, "Watson", "waited");
    press_ask_ai(&mut rt);
    assert_eq!(the_question(&rt, &script), "[] No ToC by []: > Watson waited");
}

/// Ask AI with the panel open and the chat idle (decision 3 on #264) sends the passage as the
/// next message, after the chat so far. No input reaches it today: the panel is a modal, so
/// nothing past it can be pressed or selected (`testing::ask_ai_past_the_panel` says why), and
/// the test hands the passage in.
#[test]
fn ask_ai_with_open_panel_adds_message() {
    let (first, second) = (plain(), plain());
    let mut rt = mac_with(keyed(), [first.clone(), second.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    first.release_all();
    testing::take_reply(&mut rt, &first);

    testing::ask_ai_past_the_panel(&mut rt, "Sherlock");
    testing::reply_waits(&rt, &second);
    let sent = sent(&second);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0],
        [
            (Role::User, "Which city?".to_owned()),
            (Role::Assistant, PLAIN_REPLY.to_owned()),
            (Role::User, default_message("Sherlock")),
        ]
    );
    assert!(testing::chat_draft(&rt).is_empty(), "sent, not drafted");
}

/// Ask AI while a reply streams (decision 3) can't send: the passage goes into the composer as a
/// draft, in its template, the reply carries on, and the draft sends once it's done.
#[test]
fn ask_ai_while_replying_drafts_the_passage() {
    let (first, second) = (plain(), plain());
    let mut rt = mac_with(keyed(), [first.clone(), second.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    first.release(2);
    testing::take_reply(&mut rt, &first);
    assert_eq!(reply_shown(&rt).as_deref(), Some("Ankh-Morpork"));
    // Something half-typed in the composer, which the passage replaces and ⌘Z brings back.
    rt.key(KeyEvent {
        key: Key::Text("And its river".to_owned()),
        mods: Mods::default(),
    });
    rt.frame(0.0);

    testing::ask_ai_past_the_panel(&mut rt, "Sherlock");
    settle(&mut rt);
    // Untrimmed: the caret sits on a fresh line under the passage, for a question.
    assert_eq!(testing::chat_draft(&rt), format!("{}\n", default_message("Sherlock")));
    assert_eq!(testing::chat_messages(&rt).len(), 1, "nothing more was sent");
    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);
    assert_eq!(
        testing::chat_draft(&rt),
        "And its river",
        "⌘Z brings back what was typed"
    );
    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods {
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);

    first.release_all();
    testing::take_reply(&mut rt, &first);
    assert_eq!(reply_shown(&rt), None, "the reply settled");
    press(&mut rt, Key::Enter);
    testing::reply_waits(&rt, &second);
    assert_eq!(
        sent(&second)[0].last(),
        Some(&(Role::User, default_message("Sherlock"))),
        "the draft sent"
    );
}

/// The selection menu offers "Ask AI", enabled over a selection: the Mac's right-click inside one.
/// Its place (last, after Search Web) and its disabled state with nothing selected are pinned with
/// the other items' in `selection::selection_menu_offers_look_up_and_search_web` and
/// `selection::selection_menu_waits_for_a_selection`.
#[test]
fn selection_menu_offers_ask_ai() {
    let mut rt = mac_with(keyed(), []);
    drag_words(&mut rt, "Sherlock", "autumn");
    let inside = crate::selection::char_centre(&rt, page_text(&rt).find("Holmes").unwrap());
    right_click(&mut rt, inside);
    let menu = rt.popup_menu().expect("a menu is open");
    let item = menu.find("ask-ai").unwrap_or_else(|| panic!("no Ask AI in {menu:?}"));
    assert_eq!(item.title(), "Ask AI");
    assert!(item.is_enabled(), "Ask AI is disabled over a selection");
}

/// The menu's Ask AI does what the chrome's does with the menu's text: the Mac's right-click
/// inside a selection across paragraphs (each quoted, no line wraps), and the iPhone's edit menu
/// over the word a long press picked. The selection goes, and the panel opens with the passage.
#[test]
fn selection_menu_ask_ai_sends_the_selection() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    drag_words(&mut rt, "Holmes pulled", "Very much");
    let selected = copy(&mut rt).expect("a selection");
    assert_eq!(selected.matches('\n').count(), 3, "four paragraphs");
    let inside = crate::selection::char_centre(&rt, page_text(&rt).find("pulled").unwrap());
    right_click(&mut rt, inside);
    rt.resolve_popup(Some("ask-ai")).expect("Ask AI picked");
    settle(&mut rt);
    assert!(testing::chat_open(&rt));
    assert!(on_screen(&rt, "chat-message-0"), "the passage shows as a message");
    assert_eq!(the_question(&rt, &script), default_message(&selected));
    press(&mut rt, Key::Escape);
    assert_eq!(copy(&mut rt), None, "the selection was cleared");

    let script = plain();
    let mut rt = phone_with(keyed(), [script.clone()]);
    let (word, at) = edge_word(&rt, false);
    long_press(&mut rt, at);
    rt.resolve_popup(Some("ask-ai")).expect("Ask AI picked");
    settle(&mut rt);
    assert!(testing::chat_open(&rt), "iPhone");
    assert_eq!(the_question(&rt, &script), default_message(&word), "iPhone");
}

/// A passage longer than 4,000 chars (a select-all of a tall page) is cut at 4,000, then "...".
#[test]
fn a_long_passage_is_cut_at_4000_chars() {
    let script = plain();
    let services = testing::with_replies(testing::with_secrets(testing::services(), keyed()), [script.clone()]);
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..services
        },
        (900.0, 3000.0),
        1.0,
    );
    settle(&mut rt);
    rt.update(|_, tx| tx.select_all_text("page-0"));
    rt.frame(0.0);
    let selected = copy(&mut rt).expect("the page is selected");
    let selected = selected.trim();
    assert!(
        selected.chars().count() > MAX_PASSAGE_CHARS,
        "the page holds {} chars",
        selected.chars().count()
    );
    press_ask_ai(&mut rt);
    let message = the_question(&rt, &script);
    let quoted: String = message
        .lines()
        .filter_map(|l| l.strip_prefix("> "))
        .collect::<Vec<_>>()
        .join("\n");
    let kept: String = selected.chars().take(MAX_PASSAGE_CHARS).collect();
    assert_eq!(quoted, format!("{kept}..."), "the first 4,000 chars, then \"...\"");
}
