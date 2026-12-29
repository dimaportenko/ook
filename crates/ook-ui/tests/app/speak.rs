//! Speak (slice 16, #386): the selection menu's item that reads the selection aloud, and its Stop
//! Speaking. `ook_ui::app` under Rune's headless runtime, with `Speech::fake` as the synthesizer
//! (`testing::with_speech`): what it was asked to say (`spoken()`) and stop (`stop_count()`) is
//! what the system's voice would get. The menu is driven as the platform drives it: the Mac's
//! right-click, the iPhone's long press, then the menu's pick (`rt.resolve_popup`).

use ook_ui::Services;
use ook_ui::testing::{self, SpeechError, SpeechVoice, TestLibrary, TestSpeech, settle};
use rune::a11y::{Action, Role};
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
    select_a_line(rt);
    pick(rt, "speak");
}

/// [`speak_a_line`] up to its open menu, Speak not picked.
fn select_a_line(rt: &mut Rt) {
    drag_words(rt, "Sherlock", "autumn");
    right_click_inside(rt);
}

/// A right-click on `word`, the first on the page.
fn right_click_on(rt: &mut Rt, word: &str) {
    let at = char_centre(rt, page_text(rt).find(word).unwrap() + 1);
    right_click(rt, at);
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
    popup_gone(&mut rt, "a tap");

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
    popup_gone(&mut rt, "a click");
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
    popup_gone(&mut rt, "Close");
}

/// The synthesizer is made at the first Speak, never before (decision 9): not by launch into the library, opening a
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

/// The first Speak waits for the installed voices, which the system lists meanwhile (#440): the popup
/// shows Stop at once, nothing is drawn or asked for but the wake that bounds the wait, and the list
/// wakes the app once to read, in the passage's own language. Nothing says there's no such voice.
#[test]
fn the_first_speak_waits_for_the_voices() {
    let (mut rt, speech) = languages(&["en"]);
    unlist(&speech);
    drag_words(&mut rt, "à la", "mode");
    right_click_on(&mut rt, "mode");
    let mut logs = capture_logs(|| {
        rt.resolve_popup(Some("speak")).expect("Speak picked");
        rt.frame(0.0);
        assert_eq!(button(&rt).as_deref(), Some("Stop"), "the pick's own frame");
        frames(&mut rt, 60);
        assert_eq!(
            (speech.made(), speech.session(), spoken(&speech).len()),
            (1, (1, 0), 0),
            "no voices yet"
        );
        let (commits, wakes) = (rt.stats.commits, testing::app_wakes(&rt));
        frames(&mut rt, 60);
        assert_eq!((rt.stats.commits, testing::app_wakes(&rt)), (commits, wakes), "at rest");
        assert!(!rt.animating && rt.wake_deadline().is_some_and(|due| due > rt.clock() + 2.0));
        speech.fake.set_voices(voices());
        assert_eq!(testing::app_wakes(&rt), wakes + 1, "the list wakes the app");
        frames(&mut rt, 1);
    });
    let read = speech.fake.spoken();
    assert_eq!((read.len(), read[0].options.voice_id()), (1, Some("voice.fr")));
    assert_eq!(rt.wake_deadline(), None, "the wait's wake is dropped");
    logs.retain(|l| l.contains("Speak"));
    assert_eq!(logs, Vec::<String>::new());
}

/// A list of voices that never comes (#440: Rune says nothing when a listing dies) is waited for once,
/// for 5 s: the system's default voice reads then, and any later Speak at once. A list that comes
/// after all is used.
#[test]
fn a_list_of_voices_that_never_comes_is_waited_for_once() {
    let (mut rt, speech) = languages(&["en"]);
    unlist(&speech);
    drag_words(&mut rt, "à la", "mode");
    right_click_on(&mut rt, "mode");
    let mut logs = capture_logs(|| {
        pick(&mut rt, "speak");
        for _ in 0..4 {
            rt.frame(1.0);
        }
        assert_eq!(spoken(&speech).len(), 0, "after 4 s");
        rt.frame(1.1);
        let read = speech.fake.spoken();
        assert_eq!((read.len(), read[0].options.voice_id()), (1, None), "after 5 s");
        assert_eq!(rt.wake_deadline(), None);
        press_button(&mut rt, click);
        press_button(&mut rt, click);
        assert_eq!(spoken(&speech).len(), 2, "Play doesn't wait again");
    });
    logs.retain(|l| l.contains("Speak"));
    assert!(logs.len() == 1 && logs[0].contains("no list of voices"), "{logs:?}");
    speech.fake.set_voices(voices());
    press_button(&mut rt, click);
    press_button(&mut rt, click);
    let last = speech.fake.spoken().pop().expect("read");
    assert_eq!(last.options.voice_id(), Some("voice.fr"), "the list came after all");
}

/// The Mac's first Speak has no audio session to wait for, and waits for the voices all the same
/// (#440): read before they're in, it would be in the system's voice, not the book's language.
#[test]
fn the_first_speak_waits_for_the_voices_with_no_audio_session() {
    let (mut rt, speech) = languages_with(&["fr"], false, false);
    unlist(&speech);
    drag_words(&mut rt, "old waiter", "twice");
    right_click_on(&mut rt, "waiter");
    pick(&mut rt, "speak");
    frames(&mut rt, 10);
    assert_eq!((speech.made(), spoken(&speech).len()), (1, 0), "no voices yet");
    assert_eq!(button(&rt).as_deref(), Some("Stop"));
    speech.fake.set_voices(voices());
    frames(&mut rt, 1);
    let read = speech.fake.spoken();
    assert_eq!((read.len(), read[0].options.voice_id()), (1, Some("voice.fr")));
    assert_eq!(speech.session(), (0, 0));
}

/// A passage stopped and read again in one frame waits for the voices afresh: 5 s from then, not from
/// the first wait's start (#440).
#[test]
fn a_new_wait_for_the_voices_has_its_own_deadline() {
    let (mut rt, speech) = languages(&["en"]);
    unlist(&speech);
    drag_words(&mut rt, "à la", "mode");
    right_click_on(&mut rt, "mode");
    pick(&mut rt, "speak");
    for _ in 0..3 {
        rt.frame(1.0);
    }
    for _ in 0..2 {
        assert!(rt.accessibility_action("speak-popup", Action::Click, None));
    }
    rt.frame(0.0);
    assert_eq!(button(&rt).as_deref(), Some("Stop"), "stopped, then played");
    for _ in 0..4 {
        rt.frame(1.0);
    }
    assert_eq!(spoken(&speech).len(), 0, "4 s into the second wait, 7 into the first");
    rt.frame(1.1);
    assert_eq!(spoken(&speech).len(), 1, "after its 5 s");
    assert_eq!(rt.wake_deadline(), None);
}

/// Stopped before the voices are listed (the popup's Stop, Stop Speaking, a new selection, leaving the
/// app on iOS), nothing is read, then or as the list comes (#440). Where the popup stays, Play reads
/// the passage in its own language's voice.
#[test]
fn a_stop_before_the_voices_are_listed_reads_nothing() {
    type Stop = fn(&mut Rt);
    let press: Stop = |rt| assert!(rt.accessibility_action("speak-popup", Action::Click, None));
    let stops: [(&str, bool, Stop); 4] = [
        ("the popup's Stop", true, press),
        ("Stop Speaking", true, |rt| {
            right_click_on(rt, "mode");
            rt.resolve_popup(Some("stop-speaking")).expect("Stop Speaking picked");
        }),
        ("leaving the app", true, |rt| {
            rt.set_live_visible(false);
            rt.set_live_visible(true);
        }),
        ("a new selection", false, |rt| right_click_on(rt, "waiter")),
    ];
    for (how, stays, stop) in stops {
        let (mut rt, speech) = languages_on(&["en"], how == "leaving the app");
        unlist(&speech);
        drag_words(&mut rt, "à la", "mode");
        right_click_on(&mut rt, "mode");
        pick(&mut rt, "speak");
        assert_eq!(button(&rt).as_deref(), Some("Stop"), "{how}: before");
        stop(&mut rt);
        rt.frame(0.0);
        assert_eq!(rt.wake_deadline(), None, "{how}: the wait's wake is dropped");
        speech.fake.set_voices(voices());
        frames(&mut rt, 10);
        assert_eq!((spoken(&speech).len(), speech.session()), (0, (1, 1)), "{how}");
        assert_eq!(button(&rt).as_deref(), stays.then_some("Play"), "{how}: after");
        if stays {
            press(&mut rt);
            frames(&mut rt, 2);
            let read = speech.fake.spoken();
            assert_eq!((read.len(), speech.made()), (1, 1), "{how}: read once");
            assert_eq!(read[0].options.voice_id(), Some("voice.fr"), "{how}: its own voice");
        }
    }
}

/// A call or an alarm that interrupts a reading ends it (#440), whichever Rune hears first of iOS's
/// pause and its interruption (it drops the second). The app is woken, the popup turns to Play and the
/// session is let go. The passage is stopped, not held: it can't go on by itself after the call, and
/// Play reads it from its start.
#[test]
fn an_interrupted_reading_ends() {
    type Event = fn(&TestSpeech);
    let interrupted: Event = |speech| assert!(speech.fake.interrupt_active());
    let paused: Event = TestSpeech::pause_active;
    for (how, events) in [
        ("interrupted", &[interrupted][..]),
        ("paused", &[paused]),
        ("interrupted, then paused", &[interrupted, paused]),
        ("paused, then interrupted", &[paused, interrupted]),
    ] {
        for ((mut rt, speech), speak, press) in devices() {
            speak(&mut rt);
            speech.fake.step_word();
            let wakes = testing::app_wakes(&rt);
            for event in events {
                event(&speech);
            }
            assert_eq!(testing::app_wakes(&rt), wakes + 1, "{how}: the app is woken once");
            frames(&mut rt, 1);
            assert_eq!(
                (button(&rt).as_deref(), speech.session()),
                (Some("Play"), (1, 1)),
                "{how}"
            );
            assert_eq!(speech.fake.stop_count(), 1, "{how}: stopped");
            assert!(!speech.resume_active(), "{how}: it went on by itself");
            frames(&mut rt, 10);
            assert_eq!(
                (button(&rt).as_deref(), spoken(&speech).len()),
                (Some("Play"), 1),
                "{how}"
            );
            press_button(&mut rt, press);
            let read = spoken(&speech);
            assert_eq!((read.len(), speech.session()), (2, (2, 1)), "{how}: read again");
            assert_eq!(read[0], read[1], "{how}: from its start");
            assert_eq!(button(&rt).as_deref(), Some("Stop"), "{how}");
        }
    }
}

/// The audio session has one owner, Ook (#440): Rune's own is off for every passage, on each device,
/// with a voice found or not.
#[test]
fn rune_manages_no_audio_session() {
    for ((mut rt, speech), speak, press) in devices() {
        speak(&mut rt);
        press_button(&mut rt, press);
        speech
            .fake
            .set_voices(vec![SpeechVoice::new("voice.en", "Eve", "en-US")]);
        press_button(&mut rt, press);
        let read = speech.fake.spoken();
        assert_eq!(read.len(), 2);
        for passage in read {
            assert_eq!(
                passage.options.audio_session_policy(),
                rune::SpeechAudioSession::Unmanaged
            );
        }
    }
}

/// #411: the UI thread waits for no activation either (the held one would hang it). The popup shows
/// Stop meanwhile, and the worker wakes the app to read. A second Speak while the first still waits
/// is the only one read.
#[test]
fn a_speak_does_not_wait_for_the_activation() {
    let (mut rt, speech) = mac();
    speech.hold_activation();
    speak_a_line(&mut rt);
    assert_eq!((button(&rt).as_deref(), spoken(&speech).len()), (Some("Stop"), 0));
    press_key(&mut rt, Key::Right);
    press_key(&mut rt, Key::Left);
    right_click_on(&mut rt, "Very much");
    pick(&mut rt, "speak");
    frames(&mut rt, 10);
    assert_eq!(
        (speech.made(), spoken(&speech).len()),
        (1, 0),
        "not before the session is active"
    );
    let wakes = testing::app_wakes(&rt);
    speech.finish_activation();
    assert_eq!(speech.session(), (1, 0), "one activation for both");
    assert_eq!(testing::app_wakes(&rt), wakes + 1, "the app is woken to read");
    frames(&mut rt, 1);
    assert_eq!(
        spoken(&speech).iter().map(|s| s.trim_end()).collect::<Vec<_>>(),
        ["Very"]
    );
}

/// The Mac has no audio session: the first Speak and the popup's Play read without one.
#[test]
fn speak_reads_with_no_audio_session() {
    let (services, speech) = testing::with_speech(league());
    let services = Services {
        speech_session: None,
        ..services
    };
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    select_a_line(&mut rt);
    rt.resolve_popup(Some("speak")).expect("Speak picked");
    assert_eq!((speech.made(), spoken(&speech).len()), (1, 1), "in the pick itself");
    frames(&mut rt, 1);
    assert!(speech.fake.finish_active());
    frames(&mut rt, 1);
    press_button(&mut rt, click);
    assert_eq!((speech.made(), spoken(&speech).len(), speech.session()), (1, 2, (0, 0)));
}

/// A synthesizer that turns out not to work, on the first Speak (#411): logged once, the popup turns
/// to Play and the session is let go.
#[test]
fn a_first_speak_that_fails_leaves_play() {
    let (mut rt, speech) = mac();
    speech.fake.set_available(false);
    let mut logs = capture_logs(|| {
        speak_a_line(&mut rt);
        frames(&mut rt, 10);
    });
    logs.retain(|l| l.contains("Speak failed"));
    assert_eq!(logs.len(), 1, "{logs:?}");
    assert_eq!((button(&rt).as_deref(), speech.session()), (Some("Play"), (1, 1)));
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
/// with no input, and that poll lets the audio session go and runs the view once, for the popup's
/// Play (#407), which then waits at rest. The wakes are counted on the app's waker
/// (`testing::app_wakes`): the headless runtime polls every frame, so a wake would otherwise show
/// nothing here.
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
        assert_eq!(rt.stats.commits, commits, "word {word} ran the view");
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
    assert_eq!(rt.stats.commits, commits + 1, "the end runs the view once, for Play");
    // The popup waits on Play for as long as the reader likes.
    frames(&mut rt, 60);
    let (commits, wakes) = (rt.stats.commits, testing::app_wakes(&rt));
    frames(&mut rt, 240);
    assert!(
        !rt.animating && rt.wake_deadline().is_none(),
        "the waiting popup asked for a frame"
    );
    assert_eq!((rt.stats.commits, testing::app_wakes(&rt)), (commits, wakes));
}

/// A Mac-sized runtime on a one-chapter book (`ook_testkit::language_book`) with an English
/// paragraph holding a French phrase and a Latin one, whose OPF names `dc_languages` and whose
/// `<html>` has no language; an English and a French voice are installed (no Latin one).
fn languages(dc_languages: &[&str]) -> (Rt, TestSpeech) {
    languages_on(dc_languages, false)
}

/// [`languages`], on iOS's app or the Mac's: what leaving it does (`on_visibility`).
fn languages_on(dc_languages: &[&str], ios: bool) -> (Rt, TestSpeech) {
    languages_with(dc_languages, ios, true)
}

/// [`languages_on`], with an audio session or, as in the Mac's app, with none.
fn languages_with(dc_languages: &[&str], ios: bool, session: bool) -> (Rt, TestSpeech) {
    let body = r#"<p>The old waiter said <i xml:lang="fr">à la mode</i> twice, and then <i xml:lang="la">e pluribus unum</i> once more, as the evening wore on.</p>"#;
    let bytes: &'static [u8] = Box::leak(ook_testkit::language_book(dc_languages, "", body).into_boxed_slice());
    let services = Services {
        ios,
        ..Services::compiled_in(bytes)
    };
    let (mut services, speech) = testing::with_speech(services);
    if !session {
        services.speech_session = None;
    }
    speech.fake.set_voices(voices());
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    (rt, speech)
}

/// An English voice and a French one.
fn voices() -> Vec<SpeechVoice> {
    vec![
        SpeechVoice::new("voice.en", "Eve", "en-US"),
        SpeechVoice::new("voice.fr", "Félix", "fr-FR"),
    ]
}

/// The voices aren't listed yet, as in the apps just after the synthesizer is made.
fn unlist(speech: &TestSpeech) {
    speech.fake.set_voices(vec![]);
    speech.fake.set_voices_loaded(false);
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
    select_a_word(rt);
    pick(rt, "speak");
}

/// [`speak_a_word`] up to its open menu, Speak not picked.
fn select_a_word(rt: &mut Rt) {
    let (_, at) = edge_word(rt, false);
    long_press(rt, at);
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
    popup_gone(&mut rt, "a turn key");

    press_key(&mut rt, Key::Left);
    speak_a_line(&mut rt);
    rt.wheel_event(
        rune::WheelEvent::new(-50.0, 0.0)
            .at(400.0, 300.0)
            .phase(rune::GesturePhase::Moved),
    );
    settle(&mut rt);
    assert_eq!((current(&rt), speech.fake.stop_count()), (1, 2), "the wheel");
    popup_gone(&mut rt, "the wheel");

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
    popup_gone(&mut rt, "a double click");

    speak_a_line(&mut rt);
    right_click(&mut rt, other);
    pick(&mut rt, "copy");
    assert_eq!(speech.fake.stop_count(), 2, "a right-click on another word");

    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    let (_, other) = edge_word(&rt, true);
    long_press(&mut rt, other);
    assert_eq!(speech.fake.stop_count(), 1, "a long press on another word");
    popup_gone(&mut rt, "a long press on another word");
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
    popup_gone(&mut rt, "the chrome's Ask AI");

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
    popup_gone(&mut rt, "the menu's Ask AI");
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
            popup_gone(&mut rt, surface);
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
    speech.hold_deactivation();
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
        (speech.fake.stop_count(), speech.kept_alive()),
        (1, (1, 0)),
        "Home, before any frame: kept running for the deactivation"
    );
    speech.wait_deactivating();
    speech.finish_deactivation();
    assert_eq!(
        (speech.session(), speech.kept_alive()),
        ((1, 1), (1, 1)),
        "deactivated, then free to be suspended"
    );
    rt.set_live_visible(true);
    rt.window_focus(true);
    frames(&mut rt, 10);
    assert_eq!((speech.fake.stop_count(), spoken(&speech).len()), (1, 1), "back");
}

/// A reading stopped, its audio session still being let go (iOS takes ~0.58 s, #410), and Play
/// pressed: the deactivation is running.
fn play_while_deactivating(rt: &mut Rt, speech: &TestSpeech) {
    speak_a_line(rt);
    speech.hold_deactivation();
    press_button(rt, click);
    speech.wait_deactivating();
    press_button(rt, click);
}

/// #410: the UI thread waits for no deactivation. Stop turns the popup to Play while it runs (the
/// held session would hang a UI thread that waited). A Play then reads nothing yet, but shows Stop
/// and offers Stop Speaking; once the deactivation ends, the worker activates the session and wakes
/// the app, and only then is the synthesizer given the passage.
#[test]
fn a_play_during_a_deactivation_waits_for_the_session() {
    let (mut rt, speech) = mac();
    play_while_deactivating(&mut rt, &speech);
    frames(&mut rt, 10);
    assert_eq!(
        (spoken(&speech).len(), speech.session()),
        (1, (1, 0)),
        "not before the session is active"
    );
    assert_eq!(button(&rt).as_deref(), Some("Stop"));
    right_click_inside(&mut rt);
    assert_eq!(last_item(&rt).0, "stop-speaking");
    rt.resolve_popup(None).expect("dismissed");
    settle(&mut rt);

    let wakes = testing::app_wakes(&rt);
    speech.finish_deactivation();
    assert_eq!(speech.session(), (2, 1));
    assert_eq!(testing::app_wakes(&rt), wakes + 1, "the app is woken to read");
    frames(&mut rt, 1);
    assert_eq!(spoken(&speech).len(), 2);
    assert_eq!(spoken(&speech)[0], spoken(&speech)[1]);
    assert_eq!(speech.spoken_at_activation(), [0, 1], "activated, then spoken");
    assert_eq!(button(&rt).as_deref(), Some("Stop"));
    assert_eq!(speech.kept_alive(), (1, 1));
}

/// #410: the latest wish wins. Stopped before the session is active again (the popup's Stop, Stop
/// Speaking, or the selection going), the passage is never read and the session isn't activated
/// for it; a new Speak after that reads only its own.
#[test]
fn a_stop_while_waiting_for_the_session_reads_nothing() {
    type Stop = fn(&mut Rt);
    let stops: [(&str, Stop); 3] = [
        ("the popup's Stop", |rt| press_button(rt, click)),
        ("Stop Speaking", |rt| {
            right_click_inside(rt);
            pick(rt, "stop-speaking");
        }),
        ("a turn", |rt| press_key(rt, Key::Right)),
    ];
    for (how, stop) in stops {
        let (mut rt, speech) = mac();
        play_while_deactivating(&mut rt, &speech);
        stop(&mut rt);
        speech.finish_deactivation();
        assert_eq!(speech.session(), (1, 1), "{how}");
        frames(&mut rt, 10);
        assert_eq!(spoken(&speech).len(), 1, "{how}");
    }

    let (mut rt, speech) = mac();
    play_while_deactivating(&mut rt, &speech);
    press_key(&mut rt, Key::Right);
    let word = page_text(&rt)
        .split_whitespace()
        .find(|w| w.len() > 4 && w.chars().all(char::is_alphabetic))
        .expect("a word")
        .to_owned();
    let at = char_centre(&rt, page_text(&rt).find(&word).unwrap() + 1);
    right_click(&mut rt, at);
    pick(&mut rt, "speak");
    speech.finish_deactivation();
    assert_eq!(speech.session(), (2, 1));
    frames(&mut rt, 10);
    assert_eq!(spoken(&speech)[1..], [word], "the new passage, once");
}

/// A relayout doesn't stop a reading (decision 4: "if Rune drops the selection then"): at
/// `f45386f` Rune keeps the selection through a resize and through a rotation, so the reading goes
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

/// The popup (#407): its button's name to assistive technology and its rect, or `None` when it
/// isn't on screen.
fn popup(rt: &Rt) -> Option<(String, [f32; 4])> {
    let (rect, _) = rt.presented("speak-popup")?;
    let tree = rt.accessibility_tree();
    let (_, button) = (tree.nodes.iter())
        .find(|(_, n)| n.author_id() == Some("speak-popup"))
        .expect("the popup in the accessibility tree");
    assert_eq!(button.role(), Role::Button);
    Some((button.label().expect("named").to_owned(), rect))
}

/// The popup is gone, once its short fade out is over.
fn popup_gone(rt: &mut Rt, why: &str) {
    frames(rt, 60);
    assert!(rt.presented("speak-popup").is_none(), "the popup stayed: {why}");
}

/// The popup's button's name.
fn button(rt: &Rt) -> Option<String> {
    popup(rt).map(|(name, _)| name)
}

/// A finger down and up at `at`, held 80 ms, with the edit menu up, which goes as the finger lands.
pub(crate) fn tap_closing_menu(rt: &mut Rt, (x, y): (f32, f32)) {
    assert!(rt.popup_menu().is_some(), "no edit menu");
    rt.touch(1, TouchPhase::Started, x, y, 5.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.popup_menu().is_none(), "the menu stayed");
    frames(rt, 4);
    rt.touch(1, TouchPhase::Ended, x, y, 5.08);
    settle(rt);
}

/// A press on the popup's button or Ask AI, which leave the selection (`keeps_text_selection`), closes
/// the edit menu when it's up and works the button too (#440).
#[test]
fn a_press_with_the_edit_menu_up_works_the_button() {
    for key in ["speak-popup", "chrome-ask-ai"] {
        let (mut rt, speech) = phone();
        speak_a_word(&mut rt);
        let (_, at) = edge_word(&rt, false);
        long_press(&mut rt, at);
        let selected = rt.selected_text();
        assert!(selected.is_some());
        let stops = speech.fake.stop_count();
        let press = crate::settings::centre_of(&rt, key);
        tap_closing_menu(&mut rt, press);
        assert_eq!(speech.fake.stop_count(), stops + 1, "{key}: the reading goes on");
        assert_eq!(testing::chat_open(&rt), key == "chrome-ask-ai", "{key}: the chat");
        if key == "speak-popup" {
            assert_eq!(rt.selected_text(), selected, "the selection went");
            assert_eq!(button(&rt).as_deref(), Some("Play"));
        }
    }
}

/// The rest of what leaves a selection as it is (#417): a pinch with one finger still once Copy has
/// closed the iPhone's edit menu, and on the Mac a right-click on the title bar after a menu.
#[test]
fn no_tap_closes_a_menu_that_is_gone() {
    let (mut rt, _) = phone();
    let (_, at) = edge_word(&rt, false);
    long_press(&mut rt, at);
    pick(&mut rt, "copy");
    rt.touch(1, TouchPhase::Started, 200.0, 640.0, 5.0);
    rt.touch(2, TouchPhase::Started, 280.0, 640.0, 5.0);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Ended, 200.0, 640.0, 5.1);
    rt.touch(2, TouchPhase::Ended, 280.0, 640.0, 5.1);
    settle(&mut rt);
    assert!(rt.selected_text().is_some(), "the pinch cleared it");

    let (mut rt, _) = mac();
    drag_words(&mut rt, "Sherlock", "autumn");
    right_click_inside(&mut rt);
    rt.resolve_popup(None).expect("dismissed");
    settle(&mut rt);
    right_click(&mut rt, (400.0, 12.0));
    settle(&mut rt);
    assert!(rt.selected_text().is_some(), "the right-click cleared it");
}

/// Once Speak is picked the menu is gone, so a touch the system cancels is no tap that closes it: the
/// reading goes on (#417). So it does after a pinch with one finger still.
#[test]
fn a_cancelled_touch_after_speak_keeps_reading() {
    for pinch in [false, true] {
        let (mut rt, speech) = phone();
        speak_a_word(&mut rt);
        let stops = speech.fake.stop_count();
        rt.touch(1, TouchPhase::Started, 200.0, 640.0, 5.0);
        if pinch {
            rt.touch(2, TouchPhase::Started, 280.0, 640.0, 5.0);
        }
        rt.frame(1.0 / 60.0);
        if pinch {
            rt.touch(2, TouchPhase::Moved, 340.0, 640.0, 5.1);
            rt.frame(1.0 / 60.0);
            rt.touch(2, TouchPhase::Ended, 340.0, 640.0, 5.15);
            rt.touch(1, TouchPhase::Ended, 200.0, 640.0, 5.2);
        } else {
            rt.touch(1, TouchPhase::Cancelled, 203.0, 644.0, 5.1);
        }
        settle(&mut rt);
        assert!(rt.selected_text().is_some(), "pinch {pinch}: the selection went");
        assert_eq!(speech.fake.stop_count(), stops, "pinch {pinch}: the reading stopped");
    }
}

/// Presses the popup's button, by a finger or the mouse, then settles.
fn press_button(rt: &mut Rt, press: fn(&mut Rt, (f32, f32))) {
    let at = crate::settings::centre_of(rt, "speak-popup");
    press(rt, at);
    settle(rt);
}

/// A selection read aloud on each device, how it's spoken again, and how its pointer presses.
type Device = ((Rt, TestSpeech), fn(&mut Rt), fn(&mut Rt, (f32, f32)));
fn devices() -> [Device; 2] {
    [(mac(), speak_a_line, click), (phone(), speak_a_word, tap)]
}

/// #407's behaviour 1–3: the popup comes with Speak and never before it. Its button stops the
/// reading and turns to Play; Play reads the same text again, in the same voice, as often as it's
/// pressed, and each reading's end turns it back to Play. The button never moves, the selection
/// stays, and the audio session is taken before each reading and let go after it. Mouse and finger.
#[test]
fn the_popup_reads_the_passage_again() {
    for ((mut rt, speech), speak, press) in devices() {
        speech
            .fake
            .set_voices(vec![SpeechVoice::new("voice.en", "Eve", "en-US")]);
        assert!(popup(&rt).is_none(), "a popup with nothing read");
        speak(&mut rt);
        let selected = copy(&mut rt).expect("Speak kept the selection");
        let (name, place) = popup(&rt).expect("Speak shows the popup");
        assert_eq!(name, "Stop");
        press_button(&mut rt, press);
        assert_eq!((speech.fake.stop_count(), speech.session()), (1, (1, 1)), "Stop");
        assert_eq!(popup(&rt), Some(("Play".into(), place)), "stopped");
        for n in 2..=4 {
            press_button(&mut rt, press);
            assert_eq!((spoken(&speech).len(), speech.session()), (n, (n, n - 1)), "Play");
            assert_eq!(popup(&rt), Some(("Stop".into(), place)), "reading {n}");
            assert!(speech.fake.finish_active());
            frames(&mut rt, 1);
            assert_eq!(popup(&rt), Some(("Play".into(), place)), "ended {n}");
            assert_eq!(speech.session(), (n, n));
            assert_eq!(copy(&mut rt).as_ref(), Some(&selected), "still selected");
        }
        // Three presses in one frame: Play, Stop, Play. Only the last is read: the first was stopped
        // before its frame's poll could read it (#411).
        for _ in 0..3 {
            assert!(rt.accessibility_action("speak-popup", Action::Click, None));
        }
        settle(&mut rt);
        assert_eq!(
            (spoken(&speech).len(), speech.fake.stop_count()),
            (5, 1),
            "in one frame"
        );
        assert_eq!(popup(&rt), Some(("Stop".into(), place)));
        for again in speech.fake.spoken() {
            assert_eq!((&again.text, again.options.voice_id()), (&selected, Some("voice.en")));
        }
    }
}

/// #407's behaviours 2 and 5: the button turns to Play however the reading stops short of its end
/// with its selection standing: it fails, the system cancels it, Stop Speaking, or, on iOS, leaving
/// the app (seen on coming back, with nothing pressed). Play reads it again after each.
#[test]
fn the_popup_waits_on_play_however_the_reading_stops() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    type Stop = fn(&mut Rt, &TestSpeech);
    let stops: [(&str, Stop); 3] = [
        ("failed", |_, speech| {
            assert!(speech.fake.fail_active(SpeechError::Backend("no audio".into())));
        }),
        ("cancelled", |_, speech| assert!(speech.cancel_active())),
        ("Stop Speaking", |rt, _| {
            right_click_inside(rt);
            pick(rt, "stop-speaking");
        }),
    ];
    for (n, (how, stop)) in stops.into_iter().enumerate() {
        assert_eq!(button(&rt).as_deref(), Some("Stop"), "before: {how}");
        stop(&mut rt, &speech);
        frames(&mut rt, 1);
        assert_eq!(button(&rt).as_deref(), Some("Play"), "{how}");
        press_button(&mut rt, click);
        assert_eq!(spoken(&speech).len(), n + 2, "read again after: {how}");
    }

    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    rt.set_live_visible(false);
    rt.set_live_visible(true);
    frames(&mut rt, 1);
    assert_eq!(
        (button(&rt).as_deref(), spoken(&speech).len()),
        (Some("Play"), 1),
        "back"
    );
}

/// #407's behaviour 4, where the lifecycle tests above don't reach: the popup goes while it waits on
/// Play too, and a press where it was, as it fades, is no longer its own; on the wheel over the
/// button itself, which turns; on Close by a finger; and on what the keys or VoiceOver open or
/// close, which leaves the selection.
#[test]
fn the_popup_goes_with_its_selection() {
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    let button_at = crate::settings::centre_of(&rt, "speak-popup");
    assert!(speech.fake.finish_active());
    frames(&mut rt, 1);
    let (_, other) = edge_word(&rt, true);
    click(&mut rt, other);
    click(&mut rt, button_at);
    popup_gone(&mut rt, "waiting on Play");
    assert_eq!(spoken(&speech).len(), 1, "a press on the popup as it went");

    speak_a_line(&mut rt);
    let go_to_page = Mods {
        cmd: true,
        alt: true,
        logo: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Command('g'),
        mods: go_to_page,
    });
    settle(&mut rt);
    assert!(testing::scrubber_shown(&rt));
    popup_gone(&mut rt, "⌥⌘G");
    assert_eq!((speech.fake.stop_count(), speech.session()), (1, (2, 2)), "⌥⌘G");
    press_key(&mut rt, Key::Escape);

    speak_a_line(&mut rt);
    let (x, y) = crate::settings::centre_of(&rt, "speak-popup");
    rt.wheel_event(
        rune::WheelEvent::new(-50.0, 0.0)
            .at(x, y)
            .phase(rune::GesturePhase::Moved),
    );
    settle(&mut rt);
    popup_gone(&mut rt, "the wheel over it");
    assert_eq!((current(&rt), speech.fake.stop_count()), (1, 2), "the wheel over it");

    // VoiceOver's presses have no pointer, so they leave the selection.
    let (mut rt, speech) = phone();
    for (n, key) in (1..).zip(["chrome-toc", "chrome-settings", "chrome-close"]) {
        speak_a_word(&mut rt);
        assert!(rt.accessibility_action(key, Action::Click, None), "{key}");
        rt.frame(0.0);
        assert_eq!((speech.fake.stop_count(), speech.session()), (n, (n, n)), "{key}");
        popup_gone(&mut rt, key);
        press_key(&mut rt, Key::Escape);
    }

    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    let close = crate::settings::centre_of(&rt, "chrome-close");
    tap(&mut rt, close);
    popup_gone(&mut rt, "Close, by a finger");
    assert_eq!((speech.fake.stop_count(), speech.session()), (1, (1, 1)));
}

/// #407's behaviour 1, after Close: the book opened again, and text selected in it, shows no popup
/// for the passage read before.
#[test]
fn a_reopened_book_has_no_popup() {
    let library = TestLibrary::new();
    let id = library.seed(
        "small",
        &ook_testkit::language_book(&["en"], "", "<p>The old waiter said nothing at all.</p>"),
    );
    let (services, _speech) = testing::with_speech(library.services());
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    let cover = format!("cover-{id}");
    let open = |rt: &mut Rt| {
        let at = crate::settings::centre_of(rt, &cover);
        click(rt, at);
        settle(rt);
    };
    open(&mut rt);
    drag_words(&mut rt, "waiter", "said");
    let inside = char_centre(&rt, page_text(&rt).find("waiter").unwrap());
    right_click(&mut rt, inside);
    pick(&mut rt, "speak");
    assert!(popup(&rt).is_some());
    let close = crate::settings::centre_of(&rt, "chrome-close");
    click(&mut rt, close);
    settle(&mut rt);
    assert!(rt.presented("speak-popup").is_none(), "over the library");
    open(&mut rt);
    let word = char_centre(&rt, page_text(&rt).find("nothing").unwrap() + 2);
    for _ in 0..2 {
        rt.pointer_move(word.0, word.1);
        rt.pointer_down(word.0, word.1);
        rt.frame(0.01);
        assert!(rt.presented("speak-popup").is_none(), "as the word is selected");
        rt.pointer_up(word.0, word.1);
        rt.frame(0.01);
        assert!(rt.presented("speak-popup").is_none(), "as the word is selected");
    }
    assert_eq!(copy(&mut rt).as_deref().map(str::trim_end), Some("nothing"));
}

/// #407's behaviour 6: a swipe over a selection does nothing (ADR-0005 rule 5), so the popup stays
/// where it was and the reading goes on, whether the finger starts on the page or on the button.
#[test]
fn a_swipe_leaves_the_popup() {
    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    let before = popup(&rt);
    let on_button = crate::settings::centre_of(&rt, "speak-popup");
    for from in [(300.0, 500.0), on_button] {
        swipe(&mut rt, from, 150.0_f32.copysign(200.0 - from.0));
        assert_eq!(
            (popup(&rt), current(&rt), speech.fake.stop_count()),
            (before.clone(), 0, 0)
        );
    }
}

/// A press on the button is the button's alone (ADR-0005 rule 1), and leaves the selection: a
/// finger held on it, a mouse drag off it, and a right-click on it each select nothing, open no
/// menu and start or stop no reading; two quick presses are two presses, never a word picked; and
/// it takes no focus, so Space still turns the page.
#[test]
fn a_press_on_the_popup_never_reaches_the_page() {
    let (mut rt, speech) = phone();
    speak_a_word(&mut rt);
    let selected = copy(&mut rt);
    let at = crate::settings::centre_of(&rt, "speak-popup");
    long_press(&mut rt, at);
    settle(&mut rt);
    assert!(rt.popup_menu().is_none(), "a held finger opened a menu");
    assert_eq!(copy(&mut rt), selected, "a held finger");
    let before = spoken(&speech).len();
    for _ in 0..2 {
        tap(&mut rt, at);
    }
    settle(&mut rt);
    assert_eq!((copy(&mut rt), current(&rt)), (selected, 0), "two quick taps");
    assert_eq!(spoken(&speech).len(), before + 1, "two quick taps: one of them Play");

    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    let selected = copy(&mut rt);
    let (x, y) = crate::settings::centre_of(&rt, "speak-popup");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.01);
    for k in 1..=10 {
        rt.pointer_move(x + 10.0 * k as f32, y + 10.0 * k as f32);
        rt.frame(0.01);
    }
    rt.pointer_up(x + 100.0, y + 100.0);
    settle(&mut rt);
    right_click(&mut rt, (x, y));
    settle(&mut rt);
    assert!(rt.popup_menu().is_none(), "a right-click opened a menu");
    assert_eq!((copy(&mut rt), button(&rt).as_deref()), (selected, Some("Stop")));
    press_button(&mut rt, click);
    assert_eq!((button(&rt).as_deref(), speech.fake.stop_count()), (Some("Play"), 1));
    press_key(&mut rt, Key::Text(" ".into()));
    assert_eq!((current(&rt), spoken(&speech).len()), (1, 1), "Space turns");
}

/// #407's behaviour 7 on a real page (the rule itself is `speak_popup`'s unit test): on iOS centred
/// under the word that was read, off its handle (#440), and still so after a rotation, with the reading
/// going on; on the Mac over the words, nearer, and following a resize, or under a word on the page's
/// top line.
#[test]
fn the_popup_follows_the_selection() {
    // Whether the popup is right over (else under) the word whose first char is at `at`.
    fn beside(rt: &Rt, word: &str, at: usize, over: bool, room: std::ops::Range<f32>) {
        let book = rt.state.book().unwrap();
        let page = &book.pages()[book.current()];
        let k = page.text[..at].chars().count();
        let rects = &page.rects[k..k + word.chars().count()];
        let [ox, oy] = testing::page_origin(rt);
        let (left, right) = (rects[0][0], rects[rects.len() - 1][0] + rects[rects.len() - 1][2]);
        let (_, [x, y, w, h]) = popup(rt).expect("the popup");
        assert!(w >= 44.0 && h >= 44.0, "a finger's size");
        assert!(
            (x + w / 2.0 - (ox + (left + right) / 2.0)).abs() < 3.0,
            "centred on {word:?}: {x}"
        );
        let (top, bottom) = (oy + rects[0][1], oy + rects[0][1] + rects[0][3]);
        let gap = if over { top - (y + h) } else { y - bottom };
        assert!(room.contains(&gap), "{gap} pt from {word:?}");
    }
    let find = |rt: &Rt, word: &str| {
        page_text(rt)
            .find(word)
            .unwrap_or_else(|| panic!("{word:?} on the page"))
    };

    let (mut rt, speech) = phone();
    let at = char_centre(&rt, find(&rt, "autumn") + 2);
    long_press(&mut rt, at);
    pick(&mut rt, "speak");
    let before = popup(&rt);
    beside(&rt, "autumn", find(&rt, "autumn"), false, 27.0..31.0);
    rt.set_viewport((844.0, 390.0), 3.0);
    rt.set_safe_area([0.0, 59.0, 21.0, 59.0]);
    settle(&mut rt);
    assert_ne!(popup(&rt), before);
    beside(&rt, "autumn", find(&rt, "autumn"), false, 27.0..31.0);
    assert_eq!((button(&rt).as_deref(), speech.fake.stop_count()), (Some("Stop"), 0));

    let (mut rt, _speech) = mac();
    speak_a_line(&mut rt);
    rt.set_viewport((1000.0, 500.0), 2.0);
    settle(&mut rt);
    let line = "Sherlock Holmes, one day in the autumn";
    beside(&rt, line, find(&rt, line), true, 5.0..12.0);

    press_key(&mut rt, Key::Right);
    let word = page_text(&rt)
        .split_whitespace()
        .find(|w| w.len() > 4 && w.chars().all(char::is_alphabetic));
    let word = word.expect("a word").to_owned();
    let at = char_centre(&rt, find(&rt, &word) + 1);
    right_click(&mut rt, at);
    pick(&mut rt, "speak");
    beside(&rt, &word, find(&rt, &word), false, 5.0..12.0);
}

/// On an iPhone and an iPad, upright and on their sides (#440): under a word on the first line, in the
/// middle and on the last line that leaves room, over one on the page's last line, and on the text of
/// a page selected whole. It's never over the folio or below it, nor where iOS's edit menu opens (44 pt
/// tall, 14 pt over the text), which has that room under the status bar on every line.
#[test]
fn the_popup_keeps_clear_of_the_menu_and_the_folio_on_ios() {
    let devices = [
        ("iPhone", PHONE, 3.0, PORTRAIT_INSETS),
        ("iPhone on its side", (844.0, 390.0), 3.0, [0.0, 59.0, 21.0, 59.0]),
        ("iPad", (834.0, 1194.0), 2.0, [24.0, 0.0, 20.0, 0.0]),
        ("iPad on its side", (1194.0, 834.0), 2.0, [24.0, 0.0, 20.0, 0.0]),
    ];
    for (device, size, scale, insets) in devices {
        let start = || {
            let (services, _speech) = testing::with_speech(Services { ios: true, ..league() });
            let mut rt = testing::headless(services, size, scale);
            rt.set_safe_area(insets);
            rt.set_titlebar_inset(0.0);
            settle(&mut rt);
            press_key(&mut rt, Key::Right);
            rt
        };
        // The tops and bottoms of the lines on the page, and a letter in the middle of each.
        let probe = start();
        let page = &probe.state.book().unwrap().pages()[current(&probe)];
        let [ox, oy] = testing::page_origin(&probe);
        let mut lines: Vec<([f32; 2], (f32, f32))> = Vec::new();
        for (c, [x, y, w, h]) in page.text.chars().zip(&page.rects) {
            if !c.is_alphabetic() {
                continue;
            }
            let (top, at) = (oy + y, (ox + x + w / 2.0, oy + y + h / 2.0));
            match lines.last_mut() {
                Some((span, letter)) if (span[0] - top).abs() < 6.0 => {
                    if (at.0 - size.0 / 2.0).abs() < (letter.0 - size.0 / 2.0).abs() {
                        *letter = at;
                    }
                }
                _ => lines.push(([top, top + h], at)),
            }
        }
        // `at` spoken, and the button: how far under the text, whose top and bottom are `span`.
        let check = |rt: &Rt, name: &str, [top, bottom]: [f32; 2]| {
            let (_, [_, y, _, h]) = popup(rt).unwrap_or_else(|| panic!("{device}, {name}: no popup"));
            let (folio, _) = rt.presented("folio").expect("the folio");
            assert!(
                y + h <= folio[1] + 0.5,
                "{device}, {name}: {y} over the folio {folio:?}"
            );
            assert!(
                top - 58.0 >= insets[0],
                "{device}, {name}: no room for the menu over {top}"
            );
            assert!(
                y + h <= top - 58.0 || y >= top - 14.0,
                "{device}, {name}: {y} by the menu"
            );
            (y - bottom, top - y - h)
        };
        let word = |line: &([f32; 2], (f32, f32)), name: &str| {
            let mut rt = start();
            long_press(&mut rt, line.1);
            pick(&mut rt, "speak");
            check(&rt, name, line.0)
        };
        let limit = probe.presented("folio").expect("the folio").0[1];
        let last_with_room = lines.iter().rev().find(|(span, _)| span[1] + 30.0 + 44.0 <= limit);
        for (name, line) in [
            ("the first line", &lines[0]),
            ("the middle", &lines[lines.len() / 2]),
            ("the last with room", last_with_room.expect("a line")),
        ] {
            let (under, _) = word(line, name);
            assert!((26.0..31.0).contains(&under), "{device}, {name}: {under} pt under");
        }
        let (_, over) = word(lines.last().expect("a line"), "the last line");
        assert!((63.0..69.0).contains(&over), "{device}, the last line: {over} pt over");

        let mut rt = start();
        let text = page.text.trim_matches(|c: char| !c.is_alphabetic());
        drag_words(&mut rt, &text[..12], &text[text.len() - 12..]);
        assert!(
            rt.selected_text().is_some_and(|t| t.len() * 10 > text.len() * 9),
            "{device}"
        );
        right_click(&mut rt, lines[lines.len() / 2].1);
        pick(&mut rt, "speak");
        let whole = [lines[0].0[0], lines[lines.len() - 1].0[1]];
        check(&rt, "the whole page", whole);
    }
}

/// #407's behaviour 8: in every theme the glyph is drawn in the theme's ink on the popover's glass,
/// at a control's 3:1 at least, and Stop and Play are told apart: Stop's square fills its top right
/// corner, Play's triangle doesn't.
#[test]
fn the_popup_shows_in_every_theme() {
    use crate::paper_and_glass::contrast;
    use crate::theme::{capture, pixel};
    let (mut rt, speech) = mac();
    speak_a_line(&mut rt);
    rt.pointer_move(2.0, 590.0);
    for theme in ook_core::Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        if button(&rt).as_deref() == Some("Play") {
            assert!(rt.accessibility_action("speak-popup", Action::Click, None));
        }
        frames(&mut rt, 60);
        let (x, y) = crate::settings::centre_of(&rt, "speak-popup");
        let stop = capture(&mut rt, "book");
        assert!(speech.fake.finish_active());
        frames(&mut rt, 60);
        let play = capture(&mut rt, "book");
        for (name, shot, corner_inked) in [("Stop", &stop, true), ("Play", &play, false)] {
            let at = |dx: f32, dy: f32| pixel(shot, 2.0, (x + dx, y + dy));
            let (ink, glass) = (at(0.0, 0.0), at(0.0, 15.0));
            assert!(contrast(ink, glass) >= 3.0, "{theme:?} {name}: {ink:?} on {glass:?}");
            assert_eq!(contrast(at(4.0, -4.0), glass) >= 3.0, corner_inked, "{theme:?} {name}");
        }
    }
}
