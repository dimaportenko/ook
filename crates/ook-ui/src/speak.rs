//! Speak (slice 16, #385): the selection menu's item that reads the selection aloud, through
//! Rune's `speech` (`AVSpeechSynthesizer` on both platforms). While a passage is being read, the
//! item is Stop Speaking, and a popup beside the selection (`speak_popup`, #407) has a button that
//! stops it, then reads the same passage again (decision 3, as #407 changed it).
//!
//! - **The passage is kept while its selection stands** (#407): its text and its languages, so
//!   Play reads the same again. There's a popup exactly while there's a passage: every way a
//!   selection goes ends in [`dismiss`]. Stop, Stop Speaking, leaving the app and the reading's own
//!   end only stop the reading, and leave Play.
//! - **The handle is made at the first Speak** (decision 9), from [`Services::speech`]: Rune's
//!   `Speech::new` makes the synthesizer and lists every installed voice on the main thread, so
//!   launch, the library and opening a book never make one. It's kept until the app ends.
//! - **The popup shows first** (#411): that listing holds the UI thread for ~0.15 s on the iPhone,
//!   whatever thread asks for it, so the pick only notes the passage. The popup is drawn whole in
//!   the pick's own frame, and a [`poll`] at a later clock makes the handle. A stop before then
//!   makes none. Known limit: a frame iOS had no drawable for is polled but never shown, and Rune
//!   doesn't tell the app, so the listing can still come before the popup is on screen. Drop this
//!   once Rune lists the voices off the main thread.
//! - **One wake, when the reading ends** (decision 10): Rune's `Speech` calls its waker on every
//!   word boundary, and nothing on screen depends on the words, so the waker passes a call on only
//!   once nothing is being read ([`wake_at_the_end`]). Reading a passage draws no frames; its end
//!   wakes one [`poll`], which lets the audio session go and has the view run once, for the popup's
//!   Stop to turn to Play.
//! - **A reading belongs to its selection** (decision 4): it stops when the selection it was read
//!   from goes or changes, as the page's `on_selection_change` hears it, and when the book closes
//!   ([`closed`]). A book opens only from the library, after Close, so another book opening stops
//!   it too.
//!
//!   Any change heard while a passage is read is one: at `6069225` nothing reports the selection
//!   unchanged after Speak (the pick itself, ⌘C, a right-click or a second long press on the same
//!   words, a resize, a focus change: each was tried, #386; the popup's button: #407). Rune's one
//!   same-selection report, at a drag's release, comes after a drag that already changed it. So
//!   nothing of the selection at Speak is kept. On iOS a second long press within a handle's reach
//!   (on a short word, all of it) moves the handle, so it's a change.
//! - **Also stopped** (#388): by Ask AI itself (`chat::ask_about`: the stage hears nothing while
//!   the panel is open), by a surface the keys open over a selection that stands (`poll` in
//!   `lib.rs`, #407), and on iOS by leaving the app (`on_visibility`; Control Center or a
//!   banner over Ook doesn't, and the Mac's reading goes on). A swipe with a selection does
//!   nothing (ADR-0005 rule 5), and a resize or rotation keeps the selection: neither stops a
//!   reading.
//! - **Nothing of a passage is logged** (decision 13): only errors.
//! - **The audio session** (decision 11, #389): [`Services::speech_session`] is wished active just
//!   before a Speak, and inactive when Ook stops the reading itself ([`stop`]) and in the first
//!   [`poll`] that finds nothing being read: it finished, failed, or was cancelled by the system.
//!   Only `ook-ios` sets one; `ook-ui` holds no iOS code.
//! - **The UI thread doesn't wait for the session** (#410, #411): a worker makes the calls
//!   (`audio_session`). A Speak or Play shows Stop and Stop Speaking at once, and the passage goes
//!   to the synthesizer in the [`poll`] the worker wakes once the session is active. A stop before
//!   then reads nothing.
//!
//! [`Services::speech`]: crate::Services::speech
//! [`Services::speech_session`]: crate::Services::speech_session

use std::sync::Arc;

use ook_core::voice::{self, Quality, Voice};
use rune::{SelectionMenuContext, Speech, SpeechEvent, SpeechOptions, SpeechVoiceQuality, Tx, Waker};

use crate::State;
use crate::wake::Wake;

/// Makes the synthesizer (decision 9): `Speech::new` in the apps ([`system`]), `Speech::fake`
/// over a test's `FakeSpeech` (`testing::with_speech`). Called once, at the first Speak.
pub type SpeechFactory = Arc<dyn Fn() -> Speech + Send + Sync>;

/// The apps' [`SpeechFactory`]: the system's synthesizer. [`say`] gives it its waker.
pub fn system() -> SpeechFactory {
    Arc::new(Speech::new)
}

/// The synthesizer, once made (at the first Speak).
#[derive(Default)]
pub(crate) struct Speaking {
    speech: Option<Arc<Speech>>,
    /// The passage is still to be read: once the audio session is active (#410), and the
    /// synthesizer made (#411).
    waiting: Option<Wait>,
    /// Whether this book's "no voice for these languages" line is logged (once per book).
    logged_unvoiced: bool,
    /// The passage last read, while the selection it was read from stands (#407).
    passage: Option<Passage>,
}

/// A passage waiting to be read.
#[derive(Default)]
struct Wait {
    /// The clock of its first [`poll`], which is that of the frame that shows the popup's Stop. The
    /// synthesizer is made only at a later one: Rune may poll twice in a frame, at the same clock.
    shown: Option<f64>,
}

/// A passage as Speak read it, for the popup's Play to read again.
struct Passage {
    text: String,
    /// The languages it's in, innermost first, then the book's: what its voice is picked by.
    languages: Vec<String>,
    /// Whether the popup's button is Stop: from a reading's start until its Stop is pressed, or the
    /// [`poll`] that finds it over, however it ended.
    reading: bool,
}

impl Speaking {
    /// Whether a passage is being read (Rune's `is_active`: speaking or paused), or is about to be,
    /// once the audio session is active and the synthesizer made.
    pub(crate) fn is_active(&self) -> bool {
        self.waiting.is_some() || self.speech.as_ref().is_some_and(|speech| speech.is_active())
    }

    /// Whether the synthesizer is still to be made.
    pub(crate) fn is_unmade(&self) -> bool {
        self.speech.is_none()
    }

    /// The popup: `None` with none, else whether its button is Stop.
    pub(crate) fn popup(&self) -> Option<bool> {
        self.passage.as_ref().map(|passage| passage.reading)
    }
}

/// Reads `ctx`'s text aloud, what Copy copies (decision 2), in the voice for the passage's language
/// (decision 7, #387): the selection's languages innermost out, then the book's `dc:language`.
pub(crate) fn speak(s: &mut State, ctx: &SelectionMenuContext) {
    // The selection the menu was built for, the one `ctx.text()` reads (never `tx`'s, which a
    // right-click on another word may already have changed). It carries the book's `dc:language`.
    let languages = match (ctx.selection(), &s.book) {
        (Some(selection), Some(book)) => book.selection_languages(selection),
        _ => Vec::new(),
    };
    s.speaking.passage = Some(Passage {
        text: ctx.text().to_owned(),
        languages,
        reading: false,
    });
    read(s);
}

/// The options that read a passage in `languages` in its voice: the one [`voice::voice_for`] picks
/// of those `speech` lists. It's passed as an id, never `language(tag)`, which Rune would fall back
/// from silently. With none found no voice is set, and the system's default reads it; that is
/// logged once per book (`logged`), with the tags and never the text.
fn options_for(speech: &Speech, languages: &[String], logged: &mut bool) -> SpeechOptions {
    // Rune lists the voices when it makes the handle and caches them (no `refresh_voices`), so a
    // voice installed mid-session isn't used until the app is relaunched.
    let installed = speech.voices();
    let voices: Vec<Voice> = installed
        .iter()
        .map(|v| Voice {
            id: &v.id,
            language: &v.language,
            quality: match v.quality {
                SpeechVoiceQuality::Premium => Quality::Premium,
                SpeechVoiceQuality::Enhanced => Quality::Enhanced,
                _ => Quality::Standard,
            },
            is_default: v.is_default,
        })
        .collect();
    let wanted: Vec<&str> = languages.iter().map(String::as_str).collect();
    let options = SpeechOptions::new();
    if let Some(id) = voice::voice_for(&wanted, &voices) {
        return options.voice(id);
    }
    if !std::mem::replace(logged, true) {
        log::info!("Speak: no installed voice for {wanted:?}: the system's default reads it");
    }
    options
}

/// Reads the passage from its start: Speak, and the popup's Play. It waits for [`poll`] until the
/// audio session is active (#410) and, the first time, for the synthesizer to be made (#411).
fn read(s: &mut State) {
    let Some(passage) = &mut s.speaking.passage else {
        return;
    };
    passage.reading = true;
    let session = s.services.speech_session.as_ref();
    let active = session.is_none_or(|session| session.activate(s.wake.clone()));
    if active && !s.speaking.is_unmade() {
        s.speaking.waiting = None;
        say(s);
    } else {
        s.speaking.waiting = Some(Wait::default());
    }
}

/// Gives the synthesizer the passage, making it if this is the first one read.
fn say(s: &mut State) {
    let Some(passage) = &s.speaking.passage else { return };
    let speech = s.speaking.speech.get_or_insert_with(|| {
        let speech = Arc::new((s.services.speech)());
        if let Some(wake) = s.wake.clone() {
            wake_at_the_end(&speech, wake);
        }
        speech
    });
    let options = options_for(speech, &passage.languages, &mut s.speaking.logged_unvoiced);
    speech.speak(&passage.text, &options);
}

/// The popup's button, pressed: Stop or Play, whichever it showed. (A reading that ended in the
/// frame of the press isn't started again: the button still said Stop.)
pub(crate) fn toggle(s: &mut State) {
    if s.speaking.popup() == Some(true) {
        stop(s);
        // Not left to the next `poll`: a second press in this frame is Play's.
        if let Some(passage) = &mut s.speaking.passage {
            passage.reading = false;
        }
    } else {
        read(s);
    }
}

/// The passage's selection went or changed, or something opened over it: the reading stops and the
/// popup goes. Nothing with no popup.
pub(crate) fn dismiss(s: &mut State) {
    if s.speaking.passage.is_some() {
        stop(s);
        s.speaking.passage = None;
    }
}

/// Has `speech` wake the app when a reading ends (decision 10): Rune calls the waker on every event,
/// word boundaries included, outside its lock and after clearing a passage that ended, so a call
/// with one still active is dropped. `Weak`, since `speech` owns the waker.
fn wake_at_the_end(speech: &Arc<Speech>, wake: Waker) {
    let weak = Arc::downgrade(speech);
    speech.set_waker(Arc::new(move || {
        if weak.upgrade().is_some_and(|speech| !speech.is_active()) {
            wake();
        }
    }));
}

/// The book closed: its reading stops, its passage isn't kept, and the next book may log its own
/// once-a-book line.
pub(crate) fn closed(s: &mut State) {
    dismiss(s);
    s.speaking.logged_unvoiced = false;
}

/// Stops the passage being read, if one is, or waiting to be: Stop Speaking, the popup's Stop,
/// leaving the app on iOS, and [`dismiss`]. The popup stays, and the next [`poll`] turns it to
/// Play, as it does when a reading ends (for one stopped as the app was left, that's on coming
/// back). Every stop goes through here. With none, Rune's `stop` reaches no synthesizer. Lets the
/// audio session go here rather than in [`poll`]: leaving the app may bring no poll after it.
pub(crate) fn stop(s: &mut State) {
    s.speaking.waiting = None;
    if let Some(speech) = &s.speaking.speech {
        speech.stop();
    }
    release(s);
}

/// Drains the synthesizer's events: a failed passage is logged once, with its error and never its
/// text (decision 13). A passage waiting for the audio session is read once it's active. The first
/// one also makes the synthesizer, and never in the frame that shows the popup: Rune polls before
/// it runs the view, and again if the frame's input ran a handler, so this asks for a frame at a
/// later clock (#411; it can't tell whether iOS showed the popup's: the known limit in the module's
/// docs). With nothing being read, however it ended (Rune's `Finished` or `Failed`, or `Cancelled` if
/// iOS cancels it), lets the audio session go. True when that turns the popup's Stop into Play: the
/// view runs once.
///
/// Workaround: `rune-speech` doesn't manage the iOS session at `6069225`. anomalyco/rune#11546 asks
/// it to hold one while an utterance is active. Drop the session here, `audio_session` and
/// `ook-ios`'s once Rune does.
pub(crate) fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    for event in s.speaking.speech.iter().flat_map(|speech| speech.take_events()) {
        if let SpeechEvent::Failed { error, .. } = event {
            log::warn!("Speak failed: {error}");
        }
    }
    if let Some(wait) = &mut s.speaking.waiting {
        let shown = *wait.shown.get_or_insert(clock);
        let session = s.services.speech_session.as_ref();
        if s.speaking.speech.is_none() && clock <= shown {
            tx.wake_at_key(Wake::MakeSpeech.key(), clock);
        } else if session.is_none_or(|session| session.is_ready()) {
            s.speaking.waiting = None;
            say(s);
        }
    }
    if s.speaking.is_active() {
        return false;
    }
    release(s);
    let passage = s.speaking.passage.as_mut();
    passage.is_some_and(|passage| std::mem::take(&mut passage.reading))
}

/// Wishes the audio session inactive: nothing unless a Speak activated it.
fn release(s: &State) {
    if let Some(session) = &s.services.speech_session {
        session.release();
    }
}
