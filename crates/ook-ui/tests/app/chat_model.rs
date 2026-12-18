//! The model picker and the missing-key note (#269, ticket 6 of #264). The picker sits in the
//! chat panel's header, the catalogue grouped by provider; a pick is saved in the library (or kept
//! in memory for a loose book), and the next message goes to it. When the panel opens, and when
//! the model changes, the store is asked off the UI thread whether that provider's key is set:
//! until it answers the panel shows neither the conversation nor the note; with no key it says to
//! add one; with the store unavailable it says so. Input goes in as the Mac sends it (clicks);
//! what's asserted is what the reader sees in the panel's tree, what the library keeps, and which
//! model the reply's provider was built for.

use std::sync::{Arc, Mutex};

use ook_core::ai::{ChatModel, GeminiModel, Provider};
use ook_core::secrets::{Memory, api_key};
use ook_ui::Services;
use ook_ui::testing::{self, Script, TestLibrary, UnavailableStore, settle};

use crate::chat::{PLAIN_REPLY, ask, keyed, mac_with, node, on_screen, open_chat, plain, text_of};
use crate::settings::{Rt, centre_of, click};
use crate::theme::run_out;

const GEMINI_PLAIN: &[u8] = include_bytes!("../../../ook-ai/tests/transcripts/gemini/plain.sse");

/// The picker's trigger.
const PICKER: &str = "chat-model-trigger";

/// The (role, name) of every node in the tree under `key`, in order, the ones with a name.
fn named_in(rt: &Rt, key: &str) -> Vec<(String, String)> {
    fn walk(v: &serde_json::Value, out: &mut Vec<(String, String)>) {
        let field = |f: &str| v.get(f).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
        if !field("name").is_empty() {
            out.push((field("role"), field("name")));
        }
        for c in v.get("children").and_then(|c| c.as_array()).into_iter().flatten() {
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    if let Some(n) = node(rt, key) {
        walk(&n, &mut out);
    }
    out
}

/// The model the picker shows: its trigger's value, as a screen reader reads it.
fn picked(rt: &Rt) -> String {
    let trigger = node(rt, PICKER).expect("the picker is in the panel");
    trigger["value"].as_str().unwrap_or_default().to_owned()
}

/// Picks `model` with two clicks: the picker, then its option.
fn pick(rt: &mut Rt, model: &ChatModel) {
    let trigger = centre_of(rt, PICKER);
    click(rt, trigger);
    run_out(rt);
    let option = centre_of(rt, &format!("chat-model-option-{}", model.key()));
    click(rt, option);
    settle(rt);
    run_out(rt);
}

/// A store with made-up keys for `providers`.
fn keys_for(providers: &[Provider]) -> Arc<Memory> {
    let store = Arc::new(Memory::default());
    for &provider in providers {
        api_key::save(store.as_ref(), provider, "sk-test").expect("the memory store saves");
    }
    store
}

/// `services` whose provider hook also records which model each reply was built for.
fn recording(services: Services) -> (Services, Arc<Mutex<Vec<ChatModel>>>) {
    let models = Arc::new(Mutex::new(Vec::new()));
    let seen = models.clone();
    let inner = services.providers.clone();
    let services = Services {
        providers: Arc::new(move |store, model| {
            seen.lock().unwrap().push(model.clone());
            inner(store, model)
        }),
        ..services
    };
    (services, models)
}

fn flash() -> ChatModel {
    ChatModel::gemini(GeminiModel::Flash)
}

fn flash_lite() -> ChatModel {
    ChatModel::gemini(GeminiModel::FlashLite)
}

/// The note in place of the conversation and the composer, if it shows.
fn note(rt: &Rt) -> Option<String> {
    on_screen(rt, "chat-key-note").then(|| text_of(rt, "chat-key-note"))
}

/// Whether the conversation and the composer show.
fn conversation_shows(rt: &Rt) -> bool {
    on_screen(rt, "chat-list") && on_screen(rt, "chat-composer")
}

/// The picker, labelled "Model", shows the chat model (Luna by default) and lists the catalogue
/// under its providers, as ook-reader's `optgroup`s: Luna under OpenAI, then Gemini's Flash Lite
/// and Flash under Gemini, each by its id.
#[test]
fn picker_lists_models_grouped_by_provider() {
    let mut rt = mac_with(keyed(), []);
    open_chat(&mut rt);
    let trigger = node(&rt, PICKER).expect("the picker is in the panel's header");
    assert_eq!(trigger["name"], "Model");
    assert_eq!(picked(&rt), "gpt-6-luna");
    assert!(
        named_in(&rt, "chat-header").iter().any(|(_, name)| name == "Model"),
        "the picker sits in the header"
    );

    let at = centre_of(&rt, PICKER);
    click(&mut rt, at);
    run_out(&mut rt);
    let listed: Vec<String> = named_in(&rt, "chat-model-content")
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    assert_eq!(
        listed,
        [
            "Model",
            "OpenAI",
            "gpt-6-luna",
            "Gemini",
            "gemini-3.5-flash-lite",
            "gemini-3.5-flash"
        ],
        "the listbox (named for the picker), top to bottom"
    );
}

/// A pick is the chat model from then on: saved in the library (one row), shown when the panel
/// opens again, and kept by a loose book with no library for as long as the app runs.
#[test]
fn picking_a_model_saves_it() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("league");
    let services = testing::with_secrets(library.services(), keys_for(&Provider::ALL));
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    let cover = centre_of(&rt, &format!("cover-{id}"));
    click(&mut rt, cover);
    settle(&mut rt);
    open_chat(&mut rt);
    pick(&mut rt, &flash());
    assert_eq!(picked(&rt), "gemini-3.5-flash");
    assert_eq!(
        library.library().chat_model().unwrap(),
        flash(),
        "the library keeps the pick"
    );
    close_chat(&mut rt);
    open_chat(&mut rt);
    assert_eq!(
        picked(&rt),
        "gemini-3.5-flash",
        "the pick shows when the panel opens again"
    );
    drop(rt);

    // The next launch, over the same library.
    let services = testing::with_secrets(library.services(), keys_for(&Provider::ALL));
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    let cover = centre_of(&rt, &format!("cover-{id}"));
    click(&mut rt, cover);
    settle(&mut rt);
    open_chat(&mut rt);
    assert_eq!(picked(&rt), "gemini-3.5-flash", "the pick outlasts the app");

    // A loose book, no library: the pick lasts as long as the app.
    let mut rt = mac_with(keys_for(&Provider::ALL), []);
    open_chat(&mut rt);
    pick(&mut rt, &flash_lite());
    close_chat(&mut rt);
    open_chat(&mut rt);
    assert_eq!(picked(&rt), "gemini-3.5-flash-lite");
}

fn close_chat(rt: &mut Rt) {
    let close = centre_of(rt, "chat-close");
    click(rt, close);
    run_out(rt);
    assert!(!testing::chat_open(rt));
}

/// Changing the model mid-chat keeps the conversation, and the next message goes to the new one,
/// with the conversation so far as its history (ook-reader's).
#[test]
fn the_next_message_uses_the_new_model() {
    let luna = plain();
    let gemini = Script::events(Provider::Gemini, GEMINI_PLAIN);
    let services = testing::with_replies(
        testing::with_secrets(testing::services(), keys_for(&Provider::ALL)),
        [luna.clone(), gemini.clone()],
    );
    let (services, models) = recording(services);
    let mut rt = crate::settings::league(services);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    luna.release_all();
    testing::take_reply(&mut rt, &luna);

    pick(&mut rt, &flash());
    assert_eq!(text_of(&rt, "chat-message-1"), PLAIN_REPLY, "the conversation stays");
    let composer = centre_of(&rt, "chat-composer");
    click(&mut rt, composer);
    ask(&mut rt, "And in Ukrainian?");
    gemini.release_all();
    testing::take_reply(&mut rt, &gemini);

    assert_eq!(*models.lock().unwrap(), [ChatModel::luna(), flash()]);
    let history: Vec<String> = gemini.sent()[0].iter().map(|m| m.text().to_owned()).collect();
    assert_eq!(history, ["Which city?", PLAIN_REPLY, "And in Ukrainian?"]);
    assert_eq!(testing::chat_messages(&rt).len(), 4);
}

/// The picker is off while a reply streams (its reply goes on to the model it was sent to; a pick
/// whose provider has no key would hide Stop under the note), and on again once it settles.
#[test]
fn the_picker_is_off_while_a_reply_streams() {
    let script = plain();
    let mut rt = mac_with(keys_for(&Provider::ALL), [script.clone()]);
    open_chat(&mut rt);
    let disabled = |rt: &Rt| {
        node(rt, PICKER).expect("the picker")["states"]
            .as_array()
            .is_some_and(|states| states.iter().any(|s| s == "disabled"))
    };
    assert!(!disabled(&rt));
    ask(&mut rt, "Which city?");
    script.release(2);
    testing::take_reply(&mut rt, &script);
    assert!(disabled(&rt), "off while the reply streams");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    assert!(!disabled(&rt), "on once it settled");
}

/// With no key for the chat model's provider, the panel says to add one, in place of the
/// conversation and the composer; the picker stays, so another model can be picked.
#[test]
fn missing_key_message() {
    let mut rt = mac_with(Arc::new(Memory::default()), []);
    open_chat(&mut rt);
    assert_eq!(note(&rt).as_deref(), Some("Add your OpenAI key in settings to chat."));
    assert!(!on_screen(&rt, "chat-composer"), "no composer");
    assert!(!on_screen(&rt, "chat-list"), "no conversation");
    assert!(on_screen(&rt, PICKER), "the picker stays");
}

/// Until the store answers, the panel shows neither the note nor the conversation: never a wrong
/// note. Then the answer shows. Each opening asks again, so what the last one heard never shows
/// meanwhile: a key forgotten since (in Settings › AI) gives the note, never a moment of the
/// composer.
#[test]
fn key_note_waits_for_the_store() {
    let empty = Arc::new(Memory::default());
    let store = keyed();
    for (store, then) in [
        (empty, Some("Add your OpenAI key in settings to chat.")),
        (store.clone(), None),
    ] {
        let services = testing::hold_secrets(testing::with_secrets(testing::services(), store.clone()));
        let mut rt = crate::settings::league(services);
        open_held(&mut rt);
        testing::release_secrets(&mut rt);
        settle(&mut rt);
        run_out(&mut rt);
        assert_eq!(note(&rt).as_deref(), then);
        assert_eq!(conversation_shows(&rt), then.is_none());

        if then.is_none() {
            close_chat(&mut rt);
            api_key::forget(store.as_ref(), Provider::OpenAi).expect("the memory store forgets");
            testing::hold_secrets_again(&mut rt);
            open_held(&mut rt);
            testing::release_secrets(&mut rt);
            settle(&mut rt);
            assert_eq!(note(&rt).as_deref(), Some("Add your OpenAI key in settings to chat."));
        }
    }
}

/// Opens the chat with the store held: the header is up, and neither the note nor the
/// conversation.
fn open_held(rt: &mut Rt) {
    let ask_ai = centre_of(rt, "chrome-ask-ai");
    click(rt, ask_ai);
    run_out(rt);
    assert!(on_screen(rt, PICKER), "the panel's header is up");
    assert_eq!(note(rt), None, "no note before the store answers");
    assert!(!conversation_shows(rt), "no composer before the store answers");
}

/// Gemini's models need Gemini's key: with only OpenAI's, picking one shows Gemini's note, and
/// picking Luna again brings the composer back.
#[test]
fn picking_gemini_without_its_key_shows_the_note() {
    let mut rt = mac_with(keyed(), []);
    open_chat(&mut rt);
    assert!(conversation_shows(&rt), "OpenAI's key is set");

    pick(&mut rt, &flash_lite());
    assert_eq!(note(&rt).as_deref(), Some("Add your Gemini key in settings to chat."));
    assert!(!conversation_shows(&rt));

    pick(&mut rt, &ChatModel::luna());
    assert_eq!(note(&rt), None);
    assert!(conversation_shows(&rt));
}

/// A store that can't be read (a locked keychain; the simulator's unsigned build) says so in the
/// chat, in place of the conversation, as Settings › AI does.
#[test]
fn unavailable_store_says_so_in_chat() {
    let mut rt = mac_with(Arc::new(UnavailableStore), []);
    open_chat(&mut rt);
    assert_eq!(note(&rt).as_deref(), Some("Secret store unavailable"));
    assert!(!conversation_shows(&rt));
}

// ── Review round 1 ──────────────────────────────────────────────────────────────────────────

/// What `drag_words(rt, "Sherlock", "autumn")` selects on the league's first page.
const AUTUMN: &str = "Sherlock Holmes, one day in the autumn";

/// Selects a passage with the mouse and presses Ask AI in the chrome.
fn ask_ai_about_a_passage(rt: &mut Rt) {
    crate::selection::drag_words(rt, "Sherlock", "autumn");
    let ask_ai = centre_of(rt, "chrome-ask-ai");
    click(rt, ask_ai);
    assert!(testing::chat_open(rt), "Ask AI opened the chat");
}

/// The keyboard focus the reader moved while the store was answering (the Mac's keychain prompt
/// up) stays where they put it: the answer brings up the composer without taking it. Close after
/// Tab; the picker after Tab to Close and Shift-Tab back (#353: where the panel put the focus, but
/// the reader's choice now); the picker's listbox, open. A pick from that listbox asks again, and
/// its answer hands the composer the focus, as the panel opening does.
#[test]
fn the_key_answer_leaves_a_moved_focus() {
    for case in ["close", "back to the picker", "the listbox"] {
        let store = keys_for(&[Provider::OpenAi, Provider::Gemini]);
        let services = testing::hold_secrets(testing::with_secrets(testing::services(), store));
        let mut rt = crate::settings::league(services);
        open_held(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some(PICKER), "{case}: the panel's focus");
        if case == "the listbox" {
            let trigger = centre_of(&rt, PICKER);
            click(&mut rt, trigger);
            run_out(&mut rt);
        } else {
            tab(&mut rt, false);
            assert_eq!(
                rt.presented_focus_key(),
                Some("chat-close"),
                "{case}: Tab reached Close"
            );
            if case == "back to the picker" {
                tab(&mut rt, true);
            }
        }
        let chosen = rt.presented_focus_key().map(str::to_owned);

        testing::release_secrets(&mut rt);
        settle(&mut rt);
        run_out(&mut rt);
        assert!(conversation_shows(&rt), "{case}: the composer came up");
        assert_eq!(rt.presented_focus_key(), chosen.as_deref(), "{case}: the focus stayed");

        if case == "the listbox" {
            assert!(on_screen(&rt, "chat-model-content"), "the listbox stayed open");
            testing::hold_secrets_again(&mut rt);
            let option = centre_of(&rt, &format!("chat-model-option-{}", flash_lite().key()));
            click(&mut rt, option);
            run_out(&mut rt);
            testing::release_secrets(&mut rt);
            settle(&mut rt);
            run_out(&mut rt);
            assert_eq!(picked(&rt), flash_lite().id);
            assert!(
                crate::chat::composer_focused(&rt),
                "after the pick, the focus is on {:?}",
                rt.presented_focus_key()
            );
        }
    }
}

/// Tab (Shift-Tab with `back`), and its frame.
fn tab(rt: &mut Rt, back: bool) {
    rt.key(rune::KeyEvent {
        key: rune::Key::Tab,
        mods: rune::Mods {
            shift: back,
            ..rune::Mods::default()
        },
    });
    settle(rt);
    rt.frame(0.0);
}

/// Ask AI with a passage as the panel opens, before the store has said whether there's a key:
/// nothing is sent (no runtime, no provider) until it answers; with a key, the passage is sent
/// then.
#[test]
fn a_passage_waits_for_the_key_then_sends() {
    let script = plain();
    let services = testing::hold_secrets(testing::with_replies(
        testing::with_secrets(testing::services(), keyed()),
        [script.clone()],
    ));
    let mut rt = crate::settings::league(services);
    ask_ai_about_a_passage(&mut rt);
    run_out(&mut rt);
    assert!(!testing::chat_runtime_started(&rt), "sent before the store answered");
    assert!(testing::chat_messages(&rt).is_empty());

    testing::release_secrets(&mut rt);
    settle(&mut rt);
    script.release_all();
    testing::take_reply(&mut rt, &script);
    let sent = script.sent();
    assert_eq!(sent.len(), 1, "sent once the key was there");
    assert!(
        sent[0][0].text().contains(AUTUMN),
        "the passage: {:?}",
        sent[0][0].text()
    );
    assert_eq!(testing::chat_messages(&rt).len(), 2);
    assert_eq!(testing::chat_draft(&rt), "");
}

/// Ask AI with a passage and no key for the chat model's provider (or no store): nothing is
/// sent, no runtime starts and no provider is built; the passage waits in the composer, under the
/// note. Picking a model whose provider has a key shows it there, still unsent (ook-reader's
/// `submit` returned early and left it in the draft).
#[test]
fn a_passage_without_a_key_waits_in_the_composer() {
    let gemini_only: ook_ui::Secrets = keys_for(&[Provider::Gemini]);
    let unavailable: ook_ui::Secrets = Arc::new(UnavailableStore);
    for (store, said) in [
        (gemini_only, "Add your OpenAI key in settings to chat."),
        (unavailable, "Secret store unavailable"),
    ] {
        let (services, models) = recording(testing::with_secrets(testing::services(), store));
        let mut rt = crate::settings::league(services);
        ask_ai_about_a_passage(&mut rt);
        settle(&mut rt);
        run_out(&mut rt);
        assert_eq!(note(&rt).as_deref(), Some(said));
        assert!(testing::chat_draft(&rt).contains(AUTUMN), "{said}: the passage waits");
        assert!(testing::chat_messages(&rt).is_empty(), "{said}: nothing sent");
        assert!(!testing::chat_runtime_started(&rt), "{said}: no runtime");
        assert!(models.lock().unwrap().is_empty(), "{said}: no provider built");

        if said.starts_with("Add") {
            pick(&mut rt, &flash_lite());
            assert!(conversation_shows(&rt));
            assert!(testing::chat_draft(&rt).contains(AUTUMN), "in the composer now");
            assert!(testing::chat_messages(&rt).is_empty(), "still unsent");
        }
    }
}

/// Ask AI with a passage when the panel already knows there's no key (the note is up): the
/// passage goes straight to the composer, with no store call and nothing sent.
#[test]
fn a_passage_with_the_key_known_missing_goes_to_the_draft() {
    let mut rt = mac_with(Arc::new(Memory::default()), []);
    open_chat(&mut rt);
    assert!(note(&rt).is_some());
    testing::ask_ai_past_the_panel(&mut rt, "one day in the autumn");
    assert!(testing::chat_draft(&rt).contains("one day in the autumn"));
    assert!(testing::chat_messages(&rt).is_empty());
    assert!(!testing::chat_runtime_started(&rt));
}

/// The note is announced once, politely, when the store's answer brings it up (decision 10, as
/// the error line is); another model of the same provider changes nothing, and says nothing again.
#[test]
fn the_note_is_announced_once() {
    let mut rt = mac_with(keyed(), []);
    open_chat(&mut rt);
    pick(&mut rt, &flash_lite());
    assert_eq!(
        crate::chat_panel::announced(&rt).as_deref(),
        Some("Add your Gemini key in settings to chat.")
    );
    let said = crate::chat_panel::announced_raw(&rt);
    pick(&mut rt, &flash());
    assert_eq!(crate::chat_panel::announced_raw(&rt), said, "said again");
}

/// Closing the panel before the store answers drops the waiting passage: it's never sent, not
/// when the answer lands and not when the panel opens again.
#[test]
fn closing_before_the_key_answer_drops_the_passage() {
    let script = plain();
    let services = testing::hold_secrets(testing::with_replies(
        testing::with_secrets(testing::services(), keyed()),
        [script.clone()],
    ));
    let mut rt = crate::settings::league(services);
    ask_ai_about_a_passage(&mut rt);
    crate::settings::press(&mut rt, rune::Key::Escape);
    assert!(!testing::chat_open(&rt));
    testing::release_secrets(&mut rt);
    settle(&mut rt);
    open_chat(&mut rt);
    run_out(&mut rt);
    assert!(testing::chat_messages(&rt).is_empty(), "the dropped passage was sent");
    assert_eq!(testing::chat_draft(&rt), "");
    assert!(!testing::chat_runtime_started(&rt));
}
