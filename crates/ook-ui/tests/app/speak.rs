//! Speak (slice 16, #386): the selection menu's item that reads the selection aloud, and its Stop
//! Speaking. `ook_ui::app` under Rune's headless runtime, with `Speech::fake` as the synthesizer
//! (`testing::with_speech`): what it was asked to say (`spoken()`) and stop (`stop_count()`) is
//! what the system's voice would get. The menu is driven as the platform drives it: the Mac's
//! right-click, the iPhone's long press, then the menu's pick (`rt.resolve_popup`).

use ook_ui::testing::{self, SpeechError, SpeechVoice, TestLibrary, TestSpeech, settle};
use rune::{PopupEntry, Runtime};

use crate::selection::{
    PHONE, PORTRAIT_INSETS, char_centre, click, copy, current, drag_words, edge_word, frames, league, long_press,
    page_text, right_click, tap,
};

type Rt = Runtime<ook_ui::State>;

/// The Red-Headed League on a Mac-sized runtime at 2×, settled, reading to a fake.
fn mac() -> (Rt, TestSpeech) {
    let (services, speech) = testing::with_speech(league());
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    (rt, speech)
}

/// The Red-Headed League on an iPhone-sized runtime at 3×, settled, reading to a fake.
fn phone() -> (Rt, TestSpeech) {
    let (services, speech) = testing::with_speech(league());
    let mut rt = testing::headless(services, PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    (rt, speech)
}

/// The open menu's last item: its id and title.
fn last_item(rt: &Rt) -> (String, String) {
    let menu = rt.popup_menu().expect("a menu is open");
    match menu.entries().last() {
        Some(PopupEntry::Item(i)) => (i.id().to_owned(), i.title().to_owned()),
        other => panic!("the menu ends with {other:?}"),
    }
}

/// The open menu's `id`, picked, then settled.
fn pick(rt: &mut Rt, id: &str) {
    rt.resolve_popup(Some(id))
        .unwrap_or_else(|e| panic!("{id} not picked: {e:?}"));
    settle(rt);
}

/// "Sherlock Holmes, one day in the autumn" selected by a mouse drag, right-clicked inside, and
/// Speak picked.
fn speak_a_line(rt: &mut Rt) {
    drag_words(rt, "Sherlock", "autumn");
    right_click_inside(rt);
    pick(rt, "speak");
}

/// A right-click inside the selection of [`speak_a_line`]: it keeps the selection.
fn right_click_inside(rt: &mut Rt) {
    let inside = char_centre(rt, page_text(rt).find("Holmes").unwrap());
    right_click(rt, inside);
}

/// What the fake was asked to say, in order.
fn spoken(speech: &TestSpeech) -> Vec<String> {
    speech.fake.spoken().into_iter().map(|u| u.text).collect()
}

/// Speak reads what Copy copies (decision 2): a selection across a line wrap and three paragraph
/// breaks reads with no wrap and a `\n` for each break, in the default voice (the passage's
/// language is #387's). Picking Speak keeps the selection: ⌘C still copies it, and the reading
/// goes on.
#[test]
fn speak_reads_what_copy_copies() {
    let (mut rt, speech) = mac();
    drag_words(&mut rt, "Holmes pulled", "Very much");
    let copied = copy(&mut rt).expect("⌘C copies the selection");
    assert_eq!(copied.matches('\n').count(), 3, "{copied:?}");
    let inside = char_centre(&rt, page_text(&rt).find("pulled").unwrap() + 2);
    right_click(&mut rt, inside);
    pick(&mut rt, "speak");
    let utterances = speech.fake.spoken();
    assert_eq!(spoken(&speech), std::slice::from_ref(&copied));
    assert_eq!(utterances[0].options.voice_id(), None, "the default voice");
    assert_eq!(copy(&mut rt), Some(copied), "Speak kept the selection");
    assert_eq!(speech.fake.stop_count(), 0, "the reading goes on");
}

/// While a passage is read, the menu's last item is Stop Speaking (decision 3), over the same
/// selection; once the reading has ended, by itself or failing, it's Speak again, and Speak reads
/// again.
#[test]
fn the_menu_offers_stop_while_speaking() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    right_click_inside(&mut rt);
    assert_eq!(last_item(&rt), ("stop-speaking".into(), "Stop Speaking".into()));
    rt.resolve_popup(None).expect("dismissed");
    settle(&mut rt);

    assert!(speech.fake.finish_active());
    right_click_inside(&mut rt);
    assert_eq!(last_item(&rt), ("speak".into(), "Speak".into()), "after it finished");
    pick(&mut rt, "speak");
    assert_eq!(spoken(&speech).len(), 2, "read again");

    assert!(speech.fake.fail_active(SpeechError::Backend("no audio".into())));
    right_click_inside(&mut rt);
    assert_eq!(last_item(&rt), ("speak".into(), "Speak".into()), "after it failed");
    assert_eq!(speech.fake.stop_count(), 0);
}

/// Stop Speaking stops the reading, once, and the menu offers Speak again.
#[test]
fn stop_speaking_stops() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    right_click_inside(&mut rt);
    pick(&mut rt, "stop-speaking");
    assert_eq!(speech.fake.stop_count(), 1);
    right_click_inside(&mut rt);
    assert_eq!(last_item(&rt).0, "speak");
}

/// A reading belongs to its selection (decision 4): a tap or click on the page clears the
/// selection (ADR-0005 rule 4 (a)), and the reading stops with it, with no turn. A finger after
/// the iPhone's edit menu, a mouse after the Mac's right-click.
#[test]
fn clearing_the_selection_stops_speaking() {
    let (mut rt, speech) = phone();
    let (word, at) = edge_word(&rt, false);
    long_press(&mut rt, at);
    pick(&mut rt, "speak");
    assert_eq!(
        spoken(&speech).iter().map(|s| s.trim_end()).collect::<Vec<_>>(),
        [word.as_str()]
    );
    assert_eq!(speech.fake.stop_count(), 0, "iPhone: the pick kept the reading");
    let (_, edge) = edge_word(&rt, true);
    tap(&mut rt, edge);
    frames(&mut rt, 60);
    assert_eq!(
        (speech.fake.stop_count(), current(&rt)),
        (1, 0),
        "iPhone: stopped, no turn"
    );

    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    let (_, edge) = edge_word(&rt, true);
    click(&mut rt, edge);
    frames(&mut rt, 60);
    assert_eq!(
        (speech.fake.stop_count(), current(&rt)),
        (1, 0),
        "Mac: stopped, no turn"
    );
}

/// Closing the book stops its reading (decision 5).
#[test]
fn closing_the_book_stops_speaking() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    let ([x, y, w, h], _) = rt.presented("chrome-close").expect("Close");
    click(&mut rt, (x + w * 0.5, y + h * 0.5));
    assert!(rt.state.book().is_none(), "Close left the book open");
    assert_eq!(speech.fake.stop_count(), 1);
}

/// The synthesizer is made at the first Speak, never before (decision 9: the system's lists every
/// installed voice on the main thread as it's made): not by launch into the library, opening a
/// book, or launch with a loose book. It's kept: a second Speak makes none.
#[test]
fn launch_makes_no_synthesizer() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let (services, speech) = testing::with_speech(library.services());
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    let ([x, y, w, h], _) = rt.presented(&format!("cover-{id}")).expect("the cover");
    click(&mut rt, (x + w * 0.5, y + h * 0.5));
    settle(&mut rt);
    assert!(rt.state.book().is_some(), "the book opened");
    assert_eq!(speech.made(), 0, "launch or opening a book made a synthesizer");

    let (mut rt, speech) = mac();
    assert_eq!(speech.made(), 0, "launch with a loose book made a synthesizer");
    speak_a_line(&mut rt);
    speak_a_line(&mut rt);
    assert_eq!((speech.made(), spoken(&speech).len()), (1, 2));
}

/// Reading a passage draws nothing (decision 10): no waker, so the synthesizer's word boundaries
/// wake nothing, ask for no frame, set no wake and run no view, however many come. The wakes are
/// counted on the app's waker (`testing::app_wakes`): the headless runtime polls every frame, so
/// a waker on `Speech` would otherwise draw nothing more here.
#[test]
fn speaking_draws_no_frames() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    rt.check_live_only(false);
    frames(&mut rt, 120);
    let (commits, wakes) = (rt.stats.commits, testing::app_wakes(&rt));
    for word in 0..6 {
        assert!(speech.fake.step_word().is_some(), "word {word}");
        frames(&mut rt, 30);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "a word asked for a frame (deadline {:?})",
            rt.wake_deadline()
        );
    }
    assert_eq!(testing::app_wakes(&rt), wakes, "a word woke the app");
    assert_eq!(rt.stats.commits, commits, "a word ran the view");
}

/// A Mac-sized runtime on a one-chapter book (`ook_testkit::language_book`) with an English
/// paragraph holding a French phrase and a Latin one, whose OPF names `dc_languages` and whose
/// `<html>` has no language; an English and a French voice are installed (no Latin one).
fn languages(dc_languages: &[&str]) -> (Rt, TestSpeech) {
    let body = r#"<p>The old waiter said <i xml:lang="fr">à la mode</i> twice, and then <i xml:lang="la">e pluribus unum</i> once more, as the evening wore on.</p>"#;
    let bytes: &'static [u8] = Box::leak(ook_testkit::language_book(dc_languages, "", body).into_boxed_slice());
    let (services, speech) = testing::with_speech(ook_ui::Services::compiled_in(bytes));
    speech.fake.set_voices(vec![
        SpeechVoice::new("voice.en", "Eve", "en-US"),
        SpeechVoice::new("voice.fr", "Félix", "fr-FR"),
    ]);
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    (rt, speech)
}

/// Speak over the words `from`..`to` of the page, and the voice the fake was asked for.
fn voice_of(rt: &mut Rt, speech: &TestSpeech, from: &str, to: &str) -> Option<String> {
    drag_words(rt, from, to);
    let inside = char_centre(rt, page_text(rt).find(from).unwrap());
    right_click(rt, inside);
    pick(rt, "speak");
    speech
        .fake
        .spoken()
        .last()
        .expect("it was read")
        .options
        .voice_id()
        .map(str::to_owned)
}

/// A phrase in `xml:lang="fr"` is read by the French voice (decision 7), not the book's English.
#[test]
fn a_phrase_is_read_in_its_own_language() {
    let (mut rt, speech) = languages(&["en"]);
    assert_eq!(voice_of(&mut rt, &speech, "à la", "mode").as_deref(), Some("voice.fr"));
}

/// The English sentence around the phrase is the paragraph's: the book's `dc:language`, since the
/// `<html>` names none. A selection that only starts in the phrase is not the phrase's.
#[test]
fn a_sentence_around_a_phrase_is_read_in_the_paragraph_s() {
    let (mut rt, speech) = languages(&["en"]);
    assert_eq!(
        voice_of(&mut rt, &speech, "old waiter", "twice").as_deref(),
        Some("voice.en")
    );
    assert_eq!(voice_of(&mut rt, &speech, "mode", "twice").as_deref(), Some("voice.en"));
}

/// Latin has no voice installed, so the phrase goes outward and is read in English.
#[test]
fn a_language_with_no_voice_falls_back_outward() {
    let (mut rt, speech) = languages(&["en"]);
    assert_eq!(
        voice_of(&mut rt, &speech, "e pluribus", "unum").as_deref(),
        Some("voice.en")
    );
}

/// A book that declares no language reads what is in no declared language in the system's voice
/// (no voice set), though a declared phrase in it still has its own.
#[test]
fn a_book_with_no_language_speaks_in_the_system_voice() {
    let (mut rt, speech) = languages(&[]);
    assert_eq!(voice_of(&mut rt, &speech, "old waiter", "twice"), None);
    assert_eq!(voice_of(&mut rt, &speech, "à la", "mode").as_deref(), Some("voice.fr"));
}

/// What `f` logs on this thread, one line per record. The test binary's one logger keeps records
/// only for a thread inside `capture_logs`, so tests running in parallel never see each other's.
fn capture_logs(f: impl FnOnce()) -> Vec<String> {
    use std::cell::RefCell;
    thread_local! {
        static CAPTURED: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    }
    struct Capture;
    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &log::Record<'_>) {
            CAPTURED.with_borrow_mut(|logs| {
                if let Some(logs) = logs {
                    logs.push(format!("{} {}", record.level(), record.args()));
                }
            });
        }
        fn flush(&self) {}
    }
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&Capture).expect("no other logger in the test binary");
        log::set_max_level(log::LevelFilter::Info);
    });
    CAPTURED.set(Some(Vec::new()));
    f();
    CAPTURED.take().unwrap_or_default()
}

/// A passage with no voice installed for its language is logged once a book, with the tags and
/// never the text: two Speaks in one book log one line; closing the book and opening it again
/// logs again, on its first.
#[test]
fn a_language_with_no_voice_is_logged_once_a_book() {
    let library = TestLibrary::new();
    let book = ook_testkit::language_book(&["la"], "", "<p>The old waiter said nothing at all.</p>");
    let id = library.seed("latin", &book);
    let (services, speech) = testing::with_speech(library.services());
    speech
        .fake
        .set_voices(vec![SpeechVoice::new("voice.en", "Eve", "en-US")]);
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);

    let open = |rt: &mut Rt| {
        let ([x, y, w, h], _) = rt.presented(&format!("cover-{id}")).expect("the cover");
        click(rt, (x + w * 0.5, y + h * 0.5));
        settle(rt);
    };
    let speak_twice = |rt: &mut Rt| {
        capture_logs(|| {
            for _ in 0..2 {
                drag_words(rt, "old waiter", "nothing");
                let inside = char_centre(rt, page_text(rt).find("waiter").unwrap());
                right_click(rt, inside);
                pick(rt, "speak");
            }
        })
        .into_iter()
        .filter(|l| l.contains("Speak:"))
        .collect::<Vec<_>>()
    };
    open(&mut rt);
    let first = speak_twice(&mut rt);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("\"la\""), "the tags: {first:?}");
    assert!(!first[0].contains("waiter"), "never the text: {first:?}");
    assert_eq!(speech.fake.spoken().len(), 2);
    assert!(speech.fake.spoken().iter().all(|u| u.options.voice_id().is_none()));

    let ([x, y, w, h], _) = rt.presented("chrome-close").expect("Close");
    click(&mut rt, (x + w * 0.5, y + h * 0.5));
    assert!(rt.state.book().is_none());
    open(&mut rt);
    assert_eq!(speak_twice(&mut rt).len(), 1, "the reopened book logs once more");
}
