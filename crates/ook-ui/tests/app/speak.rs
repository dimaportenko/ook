//! Speak (slice 16, #386): the selection menu's item that reads the selection aloud, and its Stop
//! Speaking. `ook_ui::app` under Rune's headless runtime, with `Speech::fake` as the synthesizer
//! (`testing::with_speech`): what it was asked to say (`spoken()`) and stop (`stop_count()`) is
//! what the system's voice would get. The menu is driven as the platform drives it: the Mac's
//! right-click, the iPhone's long press, then the menu's pick (`rt.resolve_popup`).

use ook_ui::Services;
use ook_ui::testing::{self, SpeechError, SpeechVoice, TestLibrary, TestSpeech, settle};
use rune::{Key, KeyEvent, Mods, PopupEntry, Runtime, TouchPhase};

use crate::logs::capture_logs;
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

/// The Red-Headed League on an iPhone-sized runtime at 3×, settled, reading to a fake. It's
/// iOS's (`Services::ios`), which `on_visibility` reads.
fn phone() -> (Rt, TestSpeech) {
    let (services, speech) = testing::with_speech(Services { ios: true, ..league() });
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
    assert_eq!(speech.session(), (1, 1), "the poll after Finished let the session go");
    pick(&mut rt, "speak");
    assert_eq!(spoken(&speech).len(), 2, "read again");
    assert_eq!(speech.session(), (2, 1), "activated again before the next Speak");

    assert!(speech.fake.fail_active(SpeechError::Backend("no audio".into())));
    right_click_inside(&mut rt);
    assert_eq!(last_item(&rt), ("speak".into(), "Speak".into()), "after it failed");
    assert_eq!(speech.session(), (2, 2), "the poll after Failed let the session go");
    assert_eq!(speech.fake.stop_count(), 0);
}

/// Stop Speaking stops the reading, once, and the menu offers Speak again.
#[test]
fn stop_speaking_stops() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    right_click_inside(&mut rt);
    rt.resolve_popup(Some("stop-speaking")).expect("Stop Speaking picked");
    // Before any frame: a stop as the app is left may get no poll after it.
    assert_eq!((speech.fake.stop_count(), speech.session()), (1, (1, 1)));
    settle(&mut rt);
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
        (speech.fake.stop_count(), current(&rt), speech.session()),
        (1, 0, (1, 1)),
        "iPhone: stopped, no turn, the session let go"
    );

    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    let (_, edge) = edge_word(&rt, true);
    click(&mut rt, edge);
    frames(&mut rt, 60);
    assert_eq!(
        (speech.fake.stop_count(), current(&rt), speech.session()),
        (1, 0, (1, 1)),
        "Mac: stopped, no turn, the session let go"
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
    assert_eq!((speech.fake.stop_count(), speech.session()), (1, (1, 1)));
}

/// The synthesizer is made at the first Speak, never before (decision 9: the system's lists every
/// installed voice on the main thread as it's made): not by launch into the library, opening a
/// book, or launch with a loose book. It's kept: a second Speak makes none. The audio session
/// (decision 11) is likewise first activated just before the first Speak, and again before a
/// later one only once it was let go (here by the second selection, which stopped the first).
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
    assert_eq!(speech.session(), (0, 0), "launch or opening a book touched the session");

    let (mut rt, speech) = mac();
    assert_eq!(speech.made(), 0, "launch with a loose book made a synthesizer");
    assert_eq!(speech.session(), (0, 0), "launch with a loose book touched the session");
    speak_a_line(&mut rt);
    assert_eq!(speech.session(), (1, 0), "activated for the first Speak");
    speak_a_line(&mut rt);
    assert_eq!((speech.made(), spoken(&speech).len(), speech.session()), (1, 2, (2, 1)));
    assert_eq!(speech.spoken_at_activation(), [0, 1], "each activated before its Speak");
}

/// If iOS cancels a reading (no Stop from Ook, no `Finished`), that lets the audio session go too,
/// so the next Speak activates it again.
#[test]
fn a_cancelled_reading_lets_the_session_go() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    assert!(speech.cancel_active());
    frames(&mut rt, 1);
    assert_eq!(speech.session(), (1, 1));
    right_click_inside(&mut rt);
    pick(&mut rt, "speak");
    assert_eq!(speech.session(), (2, 1), "activated for the next Speak");
}

/// Reading a passage draws nothing (decision 10): the synthesizer's word boundaries wake nothing,
/// ask for no frame, set no wake and run no view, however many come. Its end wakes the app once,
/// with no input, and that poll lets the audio session go, still running no view. The wakes are
/// counted on the app's waker (`testing::app_wakes`): the headless runtime polls every frame, so
/// a wake would otherwise show nothing here.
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
    assert_eq!(speech.session(), (1, 0), "still being read");
    assert!(speech.fake.finish_active());
    assert_eq!(testing::app_wakes(&rt), wakes + 1, "the end woke the app once");
    frames(&mut rt, 1);
    assert_eq!(speech.session(), (1, 1), "the woken poll let the session go");
    // PROTOTYPE: the end runs the view once, for the popup's Stop to turn to Play.
    assert_eq!(rt.stats.commits, commits + 1, "a word ran the view, or the end more than once");
    frames(&mut rt, 120);
    assert!(!rt.animating && rt.wake_deadline().is_none(), "at rest after the end");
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

/// A word on the phone's page, long-pressed, and Speak picked: it keeps the selection.
fn speak_a_word(rt: &mut Rt) {
    let (_, at) = edge_word(rt, false);
    long_press(rt, at);
    pick(rt, "speak");
}

/// Presses `key` as the platform does, then lets the frames run.
fn press_key(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// A finger dragging sideways from `(x, y)` by `dx` over 0.3 s, then lifting: a swipe.
fn swipe(rt: &mut Rt, (x, y): (f32, f32), dx: f32) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(1.0 / 120.0);
    for i in 1..=10 {
        rt.touch(1, TouchPhase::Moved, x + dx * i as f32 / 10.0, y, 0.03 * i as f64);
        rt.frame(0.03);
    }
    rt.touch(1, TouchPhase::Ended, x + dx, y, 0.3);
    frames(rt, 60);
}

/// A turn stops the reading (decision 4; ADR-0005 rules 4 (c), 5, 6): a turn clears the selection
/// it was read from (#216). A key and the wheel on the Mac. The edge tap's turn can't be reached
/// while reading: its tap clears the selection first (rule 4 (a)), which
/// `clearing_the_selection_stops_speaking` pins. **A swipe is the exception**: rule 5 says it does
/// nothing while a selection exists, so on the phone it turns nothing, clears nothing, and the
/// reading goes on, until the selection goes.
#[test]
fn a_turn_stops_speaking() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    press_key(&mut rt, Key::Right);
    assert_eq!((current(&rt), speech.fake.stop_count()), (1, 1), "a key");

    press_key(&mut rt, Key::Left);
    speak_a_line(&mut rt);
    rt.wheel_event(
        rune::WheelEvent::new(-50.0, 0.0)
            .at(400.0, 300.0)
            .phase(rune::GesturePhase::Moved),
    );
    settle(&mut rt);
    assert_eq!((current(&rt), speech.fake.stop_count()), (1, 2), "the wheel");

    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    swipe(&mut rt, (300.0, 400.0), -150.0);
    assert_eq!(
        (current(&rt), speech.fake.stop_count(), copy(&mut rt).is_some()),
        (0, 0, true),
        "a swipe with a selection does nothing: the reading goes on"
    );
}

/// A new selection stops the reading (ADR-0005 rule 3): a double click on another word and a
/// right-click on another word on the Mac; a long press on another word on the phone.
#[test]
fn a_new_selection_stops_speaking() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    let other = char_centre(&rt, page_text(&rt).find("Very much").unwrap() + 1);
    click(&mut rt, other);
    click(&mut rt, other);
    settle(&mut rt);
    assert!(copy(&mut rt).is_some(), "the double click selected a word");
    assert_eq!(speech.fake.stop_count(), 1, "a double click");

    speak_a_line(&mut rt);
    right_click(&mut rt, other);
    pick(&mut rt, "copy");
    assert_eq!(speech.fake.stop_count(), 2, "a right-click on another word");

    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    let (_, other) = edge_word(&rt, true);
    long_press(&mut rt, other);
    assert_eq!(speech.fake.stop_count(), 1, "a long press on another word");
}

/// Ask AI stops the reading (decision 4: it clears the selection, and the panel is modal): from
/// the chrome, and from the selection menu.
#[test]
fn ask_ai_stops_speaking() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    let ask = crate::settings::centre_of(&rt, "chrome-ask-ai");
    click(&mut rt, ask);
    frames(&mut rt, 60);
    assert!(testing::chat_open(&rt), "Ask AI opened the chat");
    assert_eq!(
        (speech.fake.stop_count(), speech.session()),
        (1, (1, 1)),
        "the chrome's Ask AI"
    );

    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    right_click_inside(&mut rt);
    rt.resolve_popup(Some("ask-ai")).expect("Ask AI picked");
    assert_eq!(
        (speech.fake.stop_count(), speech.session()),
        (1, (1, 1)),
        "the menu's Ask AI, before any frame"
    );
    settle(&mut rt);
    assert!(testing::chat_open(&rt), "the menu's Ask AI opened the chat");
}

/// The surfaces' row of decision 14, recorded per platform: opening the ToC, Aa (the reading
/// settings) or the scrubber (a tap on the folio) clears the selection on **both** platforms (a
/// click off the selection group on the Mac, #362's addendum; a touch off it on the phone), so
/// each stops the reading. Aa's own steps can't be reached while reading: the panel is modal, so
/// there is no selection under it.
#[test]
fn opening_a_surface_stops_speaking() {
    let on = |(mut rt, speech): (Rt, TestSpeech), speak: fn(&mut Rt), press: fn(&mut Rt, (f32, f32))| {
        for (n, surface) in ["chrome-toc", "chrome-settings", "folio"].into_iter().enumerate() {
            speak(&mut rt);
            assert_eq!(speech.fake.stop_count(), n, "{surface}: reading");
            let at = crate::settings::centre_of(&rt, surface);
            press(&mut rt, at);
            settle(&mut rt);
            assert_eq!(
                (speech.fake.stop_count(), copy(&mut rt)),
                (n + 1, None),
                "opening {surface}"
            );
            // The same press again closes it, for the next one's selection.
            press(&mut rt, at);
            settle(&mut rt);
        }
    };
    on(mac(), speak_a_line, click);
    on(phone(), speak_a_word, tap);
}

/// What keeps the selection keeps the reading: ⌘C, Copy, Look Up and Search Web (menu items) and
/// a window move (ADR-0005: a moved press is cancelled). So does the Mac's window losing focus or
/// going off screen (decision 6).
#[test]
fn copy_look_up_search_web_and_a_window_move_keep_speaking() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    assert!(copy(&mut rt).is_some(), "⌘C");
    for id in ["copy", "look-up", "search-web"] {
        right_click_inside(&mut rt);
        pick(&mut rt, id);
    }
    rt.set_window_origin((120.0, 80.0));
    frames(&mut rt, 30);
    assert_eq!(speech.fake.stop_count(), 0, "the menu's items, a window move");
    rt.window_focus(false);
    frames(&mut rt, 10);
    assert_eq!(speech.fake.stop_count(), 0, "focus lost");
    rt.set_live_visible(false);
    assert_eq!(speech.fake.stop_count(), 0, "minimised");
    rt.set_live_visible(true);
    rt.window_focus(true);
    frames(&mut rt, 10);
    right_click_inside(&mut rt);
    assert_eq!(last_item(&rt).0, "stop-speaking", "still being read");
}

/// Leaving the app stops a reading on iOS (decision 6), at once: no frame runs once the app is in
/// the background, so none runs here before the stop is read, nor before the audio session is let
/// go. Control Center or a banner over Ook only takes the focus, and the reading goes on. Coming
/// back doesn't read again.
#[test]
fn leaving_the_app_stops_speaking_on_ios() {
    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    rt.window_focus(false);
    frames(&mut rt, 10);
    assert_eq!(
        (speech.fake.stop_count(), speech.session()),
        (0, (1, 0)),
        "Control Center"
    );
    rt.window_focus(true);
    frames(&mut rt, 10);

    rt.window_focus(false);
    rt.set_live_visible(false);
    assert_eq!(
        (speech.fake.stop_count(), speech.session()),
        (1, (1, 1)),
        "Home, before any frame"
    );
    rt.set_live_visible(true);
    rt.window_focus(true);
    frames(&mut rt, 10);
    assert_eq!((speech.fake.stop_count(), spoken(&speech).len()), (1, 1), "back");
}

/// A relayout doesn't stop a reading (decision 4: "if Rune drops the selection then"): at
/// `47afa67` Rune keeps the selection through a resize and through a rotation, so the reading goes
/// on, and so does the selection. (An Aa step does clear the selection, but only the panel's
/// opening can reach it: `opening_a_surface_stops_speaking`.)
#[test]
fn a_resize_while_speaking() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    rt.set_viewport((700.0, 500.0), 2.0);
    settle(&mut rt);
    assert_eq!(
        (speech.fake.stop_count(), copy(&mut rt).as_deref()),
        (0, Some("Sherlock Holmes, one day in the autumn")),
        "Mac: a resize"
    );

    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    rt.set_viewport((844.0, 390.0), 3.0);
    rt.set_safe_area([0.0, 59.0, 21.0, 59.0]);
    settle(&mut rt);
    assert_eq!(
        (speech.fake.stop_count(), copy(&mut rt).is_some()),
        (0, true),
        "iPhone: a rotation"
    );
}

/// A passage that fails is logged once, with the error and never its text (decision 13), however
/// many frames follow; the menu offers Speak again (`the_menu_offers_stop_while_speaking`).
#[test]
fn a_failed_passage_is_logged_once() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    let mut logs = capture_logs(|| {
        assert!(speech.fake.fail_active(SpeechError::Backend("no audio".into())));
        frames(&mut rt, 30);
    });
    logs.retain(|l| l.contains("Speak failed"));
    assert_eq!(logs.len(), 1, "{logs:?}");
    assert!(
        logs[0].contains("no audio") && !logs[0].contains("Sherlock"),
        "{logs:?}"
    );
    right_click_inside(&mut rt);
    assert_eq!(last_item(&rt).0, "speak");
}

/// PROTOTYPE: the popup's button, as assistive technology names it, and its rect.
fn popup(rt: &Rt) -> Option<(&'static str, [f32; 4])> {
    let (rect, _) = rt.presented("speak-popup")?;
    let tree = rt.accessibility_tree();
    let label = ["Stop", "Play"]
        .into_iter()
        .find(|l| tree.nodes.iter().any(|(_, n)| n.label() == Some(*l)))?;
    Some((label, rect))
}

fn centre([x, y, w, h]: [f32; 4]) -> (f32, f32) {
    (x + w * 0.5, y + h * 0.5)
}

/// PROTOTYPE: none before a Speak; Stop while it reads, a press stops and leaves Play; Play reads
/// the same text in the same voice, as often as it's pressed; the reading's end turns it to Play.
/// The selection stays throughout, each reading takes and lets go the audio session, a held press
/// changes nothing but its own button, and a tap elsewhere removes it all. Finger and mouse.
#[test]
fn the_popup_replays_the_selection() {
    for ((mut rt, speech), phone) in [(phone(), true), (mac(), false)] {
        let press: fn(&mut Rt, (f32, f32)) = if phone { tap } else { click };
        if phone {
            let word = edge_word(&rt, false).1;
            long_press(&mut rt, word);
        } else {
            drag_words(&mut rt, "Sherlock", "autumn");
            right_click_inside(&mut rt);
        }
        assert!(popup(&rt).is_none(), "no popup before Speak");
        pick(&mut rt, "speak");
        let selected = copy(&mut rt).expect("selected");
        let (label, rect) = popup(&rt).expect("Speak shows it");
        assert_eq!(label, "Stop");
        assert!(rect[2] >= 44.0 && rect[3] >= 44.0, "{rect:?}");

        press(&mut rt, centre(rect));
        settle(&mut rt);
        assert_eq!((popup(&rt), speech.fake.stop_count()), (Some(("Play", rect)), 1), "stopped");
        for n in 2..=4 {
            press(&mut rt, centre(rect));
            settle(&mut rt);
            assert_eq!((popup(&rt), spoken(&speech).len()), (Some(("Stop", rect)), n));
            assert_eq!(speech.session(), (n, n - 1), "activated again");
            assert!(speech.fake.finish_active());
            settle(&mut rt);
            assert_eq!(popup(&rt), Some(("Play", rect)), "ended");
            assert_eq!(speech.session(), (n, n), "let go again");
            assert_eq!(copy(&mut rt).as_ref(), Some(&selected), "still selected");
        }
        if phone {
            // A finger that rests on the button is a slow press, not a word pick under it.
            long_press(&mut rt, centre(rect));
            settle(&mut rt);
            assert!(rt.popup_menu().is_none(), "no menu over the popup");
            assert_eq!(copy(&mut rt).as_ref(), Some(&selected), "a held press kept the selection");
        }
        let all = speech.fake.spoken();
        assert!(all.iter().all(|u| u.text == all[0].text && u.options.voice_id() == all[0].options.voice_id()));

        let other = edge_word(&rt, true).1;
        press(&mut rt, other);
        frames(&mut rt, 60);
        assert_eq!((popup(&rt), copy(&mut rt), current(&rt)), (None, None, 0), "a tap elsewhere");
    }
}

/// PROTOTYPE: a turn, another selection, a surface, Ask AI and Close each take the popup away; a
/// rotation carries it along.
#[test]
fn the_popup_goes_with_its_selection() {
    let (mut rt, _speech) = mac();
    speak_a_line(&mut rt);
    press_key(&mut rt, Key::Right);
    assert!(popup(&rt).is_none(), "a turn");
    press_key(&mut rt, Key::Left);
    speak_a_line(&mut rt);
    drag_words(&mut rt, "Holmes pulled", "Very much");
    assert!(popup(&rt).is_none(), "another selection");
    for surface in ["chrome-toc", "folio", "chrome-ask-ai"] {
        let (mut rt, speech) = mac();
        speak_a_line(&mut rt);
        assert!(popup(&rt).is_some());
        let at = crate::settings::centre_of(&rt, surface);
        click(&mut rt, at);
        settle(&mut rt);
        assert_eq!((popup(&rt), speech.fake.stop_count()), (None, 1), "{surface}");
    }

    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    let before = popup(&rt).unwrap().1;
    rt.set_viewport((844.0, 390.0), 3.0);
    rt.set_safe_area([0.0, 59.0, 21.0, 59.0]);
    settle(&mut rt);
    let (label, after) = popup(&rt).expect("kept through a rotation");
    assert_ne!(before, after);
    assert_eq!((label, speech.fake.stop_count()), ("Stop", 0));
    assert!(after[0] >= 59.0 && after[0] + 44.0 <= 844.0 - 59.0 && after[1] + 44.0 <= 390.0, "{after:?}");
}

/// PROTOTYPE: screenshots. `OOK_SPEAK_SNAPS=DIR cargo test -p ook-ui --test app -- --ignored speak::snap_popup`
#[test]
#[ignore = "writes PNGs, by hand"]
fn snap_popup() {
    let dir = std::path::PathBuf::from(std::env::var("OOK_SPEAK_SNAPS").expect("OOK_SPEAK_SNAPS"));
    let sizes = [
        ("ipad", (834.0, 1194.0), 2.0, [24.0, 0.0, 20.0, 0.0]),
        ("iphone", PHONE, 3.0, PORTRAIT_INSETS),
    ];
    for (device, size, scale, insets) in sizes {
        for (n, theme) in ook_core::Theme::ALL.into_iter().enumerate() {
            for place in ["mid", "top", "edge", "tall"] {
                if n > 0 && place != "mid" {
                    continue;
                }
                let (services, speech) = testing::with_speech(Services { ios: true, ..league() });
                let mut rt = testing::headless(services, size, scale);
                rt.set_safe_area(insets);
                rt.set_titlebar_inset(0.0);
                testing::choose_theme(&mut rt, theme);
                settle(&mut rt);
                press_key(&mut rt, Key::Right);
                if place == "tall" {
                    let text = page_text(&rt);
                    let (first, last) = (text.split_whitespace().next().unwrap(), text.split_whitespace().last().unwrap());
                    let (first, last) = (text.find(first).unwrap(), text.rfind(last).unwrap());
                    let ((x0, y0), (x1, y1)) = (char_centre(&rt, first), char_centre(&rt, last));
                    rt.pointer_move(x0 - 3.0, y0);
                    rt.pointer_down(x0 - 3.0, y0);
                    rt.frame(0.01);
                    rt.pointer_move(x1, y1);
                    rt.frame(0.01);
                    rt.pointer_up(x1, y1);
                    settle(&mut rt);
                    right_click(&mut rt, (x0, y0));
                } else {
                    // A word of five letters or more, nearest the wanted point of the page.
                    let page = &rt.state.book().unwrap().pages()[1];
                    let want = match place {
                        "mid" => (page.width * 0.5, page.height * 0.5),
                        "top" => (page.width * 0.5, 0.0),
                        _ => (page.width, page.height * 0.6),
                    };
                    let words = page.text.char_indices().enumerate().filter(|(_, (at, c))| {
                        c.is_alphabetic()
                            && !page.text[..*at].ends_with(char::is_alphabetic)
                            && page.text[*at..].chars().take(5).all(char::is_alphabetic)
                    });
                    let far = |k: usize| {
                        let r = page.rects[k];
                        // Lines first, then along the line.
                        ((r[1] - want.1).abs() * if place == "edge" { 0.05 } else { 20.0 }, (r[0] - want.0).abs())
                    };
                    let (_, (at, _)) = words
                        .min_by(|a, b| {
                            let (a, b) = (far(a.0), far(b.0));
                            (a.0 + a.1).total_cmp(&(b.0 + b.1))
                        })
                        .unwrap();
                    let at = char_centre(&rt, at);
                    long_press(&mut rt, at);
                }
                pick(&mut rt, "speak");
                for state in ["reading", "ended"] {
                    if state == "ended" {
                        assert!(speech.fake.finish_active());
                        settle(&mut rt);
                    }
                    frames(&mut rt, 60);
                    println!("{device} {theme:?} {place} {state}: {:?}", popup(&rt));
                    let (w, rgba) = crate::theme::capture(&mut rt, "book");
                    let h = rgba.len() / 4 / w;
                    ook_testkit::Image::new(w as u32, h as u32, rgba)
                        .write_png(&dir.join(format!("{device}-{theme:?}-{place}-{state}.png").to_lowercase()))
                        .expect("written");
                }
            }
        }
    }
}
