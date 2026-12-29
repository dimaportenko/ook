//! Speak (slice 16, #385): the selection menu's item that reads the selection aloud, through
//! Rune's `speech` (`AVSpeechSynthesizer` on both platforms). While a passage is being read, the
//! item is Stop Speaking, and a popup beside the selection (`speak_popup`, #407) has a button that
//! stops it, then reads the same passage again (decision 3, as #407 changed it).
//!
//! - **The passage is kept while its selection stands** (#407): its text and its languages, so
//!   Play reads the same again. There's a popup exactly while there's a passage: every way a
//!   selection goes ends in [`dismiss`]. Stop, Stop Speaking, leaving the app and the reading's own
//!   end only stop the reading, and leave Play.
//! - **The handle is made at the first Speak** (decision 9), from [`Services::speech`]: launch, the
//!   library and opening a book never make one. It's kept until the app ends. Rune's `Speech::new`
//!   makes the synthesizer on the UI thread (~1.5 ms on the iPhone) and lists the installed voices,
//!   ~0.15 s there, on a thread of its own (#411, #440).
//! - **The first passage waits for that list** (#440): until it's in, Rune has no voices, and the
//!   system's default would read any language. The popup shows Stop meanwhile, and the list's own
//!   wake reads the passage. If it isn't in after [`VOICES_WAIT`] the default voice reads anyway:
//!   Rune says nothing when a listing dies.
//! - **One wake, when the reading ends** (decision 10): Rune's `Speech` calls its waker on every
//!   word boundary, and nothing on screen depends on the words, so the waker passes a call on only
//!   once nothing is being read ([`wake_at_the_end`]). Reading a passage draws no frames; its end
//!   wakes one [`poll`], which lets the audio session go and has the view run once, for the popup's
//!   Stop to turn to Play. A call or an alarm that interrupts it is an end too (#440), whether Rune
//!   reports it as interrupted or, when iOS pauses the voice first, as paused: the voice is left so,
//!   and the popup would say Stop over silence. Ook never pauses a reading itself ([`is_held`]).
//! - **A reading belongs to its selection** (decision 4): it stops when the selection it was read
//!   from goes or changes, as the page's `on_selection_change` hears it, and when the book closes
//!   ([`closed`]). A book opens only from the library, after Close, so another book opening stops
//!   it too.
//!
//!   Any change heard while a passage is read is one: nothing reports the selection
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
//!   Only `ook-ios` sets one; `ook-ui` holds no iOS code. **Ook owns the session, not Rune**
//!   (#440): Rune's own (`SpeechAudioSession`) is off in every passage's options. It can't both duck
//!   music and pause a podcast, holds no background task while it lets the session go as the app is
//!   left, and drops iOS's errors.
//! - **The UI thread doesn't wait for the session** (#410, #411): a worker makes the calls
//!   (`audio_session`). A Speak or Play shows Stop and Stop Speaking at once, and the passage goes
//!   to the synthesizer in the [`poll`] the worker wakes once the session is active. A stop before
//!   then reads nothing.
//!
//! [`Services::speech`]: crate::Services::speech
//! [`Services::speech_session`]: crate::Services::speech_session

use std::sync::Arc;

use ook_core::voice::{self, Quality, Voice};
use rune::{
    SelectionMenuContext, Speech, SpeechAudioSession, SpeechEvent, SpeechOptions, SpeechVoiceQuality, Tx, Waker,
};

use crate::State;
use crate::wake::Wake;

/// Makes the synthesizer (decision 9): `Speech::new` in the apps ([`system`]), `Speech::fake`
/// over a test's `FakeSpeech` (`testing::with_speech`). Called once, at the first Speak.
pub type SpeechFactory = Arc<dyn Fn() -> Speech + Send + Sync>;

/// How long the first passage waits for the installed voices, in seconds: far over what the listing
/// takes (~0.15 s on the iPhone), as it only ends a wait for a list that will never come.
const VOICES_WAIT: f64 = 5.0;

/// The apps' [`SpeechFactory`]: the system's synthesizer. [`read`] gives it its waker.
pub fn system() -> SpeechFactory {
    Arc::new(Speech::new)
}

/// The synthesizer, once made (at the first Speak).
#[derive(Default)]
pub(crate) struct Speaking {
    speech: Option<Arc<Speech>>,
    /// The passage is still to be read: once the audio session is active (#410) and the voices are
    /// listed (#440).
    waiting: bool,
    /// When a waiting passage stops waiting for the voices: [`Wake::VoicesLate`], while it's armed.
    voices_due: Option<f64>,
    /// [`read`] ran since the last [`poll`], so a wait starts over, even with an earlier passage's
    /// still armed: one stopped in the same frame.
    new_wait: bool,
    /// The voices didn't come in [`VOICES_WAIT`]: no later passage waits for them.
    voices_late: bool,
    /// Whether this book's "no voice for these languages" line is logged (once per book).
    logged_unvoiced: bool,
    /// The passage last read, while the selection it was read from stands (#407).
    passage: Option<Passage>,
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
    /// once the audio session is active and the voices are listed.
    pub(crate) fn is_active(&self) -> bool {
        self.waiting || self.speech.as_ref().is_some_and(|speech| speech.is_active())
    }

    /// Whether a passage can be read in its language's voice, or the wait for one is over.
    fn has_voices(&self) -> bool {
        self.voices_late || self.speech.as_ref().is_some_and(|speech| speech.voices_loaded())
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
/// logged once per book (`logged`), with the tags and never the text, unless the voices never came
/// ([`poll`] logged that). Rune's audio session is off: Ook's is the only one.
fn options_for(speech: &Speech, languages: &[String], logged: &mut bool) -> SpeechOptions {
    // Rune lists the voices once, for the handle, and caches them (no `refresh_voices`), so a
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
    let options = SpeechOptions::new().audio_session(SpeechAudioSession::Unmanaged);
    if let Some(id) = voice::voice_for(&wanted, &voices) {
        return options.voice(id);
    }
    if speech.voices_loaded() && !std::mem::replace(logged, true) {
        log::info!("Speak: no installed voice for {wanted:?}: the system's default reads it");
    }
    options
}

/// Reads the passage from its start: Speak, and the popup's Play. The first one makes the
/// synthesizer. It waits for [`poll`] until the audio session is active (#410) and the voices are
/// listed (#440).
fn read(s: &mut State) {
    let Some(passage) = &mut s.speaking.passage else {
        return;
    };
    passage.reading = true;
    s.speaking.speech.get_or_insert_with(|| {
        let speech = Arc::new((s.services.speech)());
        if let Some(wake) = s.wake.clone() {
            wake_at_the_end(&speech, wake);
        }
        speech
    });
    let session = s.services.speech_session.as_ref();
    let active = session.is_none_or(|session| session.activate(s.wake.clone()));
    s.speaking.waiting = !(active && s.speaking.has_voices());
    s.speaking.new_wait = true;
    if !s.speaking.waiting {
        say(s);
    }
}

/// Gives the synthesizer the passage.
fn say(s: &mut State) {
    if let (Some(passage), Some(speech)) = (&s.speaking.passage, &s.speaking.speech) {
        let options = options_for(speech, &passage.languages, &mut s.speaking.logged_unvoiced);
        speech.speak(&passage.text, &options);
    }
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

/// Whether the system holds the voice in the middle of a passage: a call or an alarm. Rune reports
/// whichever it hears first, the synthesizer's pause or the audio session's interruption, and drops the
/// other.
fn is_held(speech: &Speech) -> bool {
    speech.is_paused() || speech.is_interrupted()
}

/// Has `speech` wake the app when a reading ends (decision 10) or is held ([`is_held`]), and when the voices
/// are listed (#440). Rune calls the waker on every event, word boundaries included, outside its lock
/// and after clearing a passage that ended, so a call with one still being read is dropped. A list
/// that was in before this set the waker wakes nothing: the pick's own frame polls after it. `Weak`,
/// since `speech` owns the waker.
fn wake_at_the_end(speech: &Arc<Speech>, wake: Waker) {
    let weak = Arc::downgrade(speech);
    speech.set_waker(Arc::new(move || {
        if weak
            .upgrade()
            .is_some_and(|speech| !speech.is_active() || is_held(&speech))
        {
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
    s.speaking.waiting = false;
    if let Some(speech) = &s.speaking.speech {
        speech.stop();
    }
    release(s);
}

/// Drains the synthesizer's events: a failed passage is logged once, with its error and never its
/// text (decision 13). A passage waiting for the audio session and the voices is read once both are
/// there, or the session is and the wait for the voices is over (logged once). One the
/// system holds ([`is_held`]) is stopped, so it can't go on by itself afterwards. With nothing being read, however it ended (Rune's `Finished` or `Failed`, or `Cancelled`
/// if iOS cancels it), lets the audio session go. True when that turns the popup's Stop into Play:
/// the view runs once.
pub(crate) fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    for event in s.speaking.speech.iter().flat_map(|speech| speech.take_events()) {
        if let SpeechEvent::Failed { error, .. } = event {
            log::warn!("Speak failed: {error}");
        }
    }
    if s.speaking.speech.as_ref().is_some_and(|speech| is_held(speech)) {
        stop(s);
    }
    await_voices(s, clock, tx);
    let session = s.services.speech_session.as_ref();
    if s.speaking.waiting && s.speaking.has_voices() && session.is_none_or(|session| session.is_ready()) {
        s.speaking.waiting = false;
        say(s);
    }
    if s.speaking.is_active() {
        return false;
    }
    release(s);
    let passage = s.speaking.passage.as_mut();
    passage.is_some_and(|passage| std::mem::take(&mut passage.reading))
}

/// Bounds a waiting passage's wait for the voices ([`VOICES_WAIT`] from its first poll) with a wake,
/// armed only while there's such a wait.
fn await_voices(s: &mut State, clock: f64, tx: &mut Tx) {
    let speaking = &mut s.speaking;
    let new_wait = std::mem::take(&mut speaking.new_wait);
    if speaking.waiting && !speaking.has_voices() {
        let due = speaking.voices_due.filter(|_| !new_wait).unwrap_or_else(|| {
            tx.wake_at_key(Wake::VoicesLate.key(), clock + VOICES_WAIT);
            clock + VOICES_WAIT
        });
        speaking.voices_due = Some(due);
        if clock < due {
            return;
        }
        log::warn!("Speak: no list of voices after {VOICES_WAIT} s: the system's default reads");
        speaking.voices_late = true;
    }
    if speaking.voices_due.take().is_some() {
        tx.cancel_wake(Wake::VoicesLate.key());
    }
}

/// Wishes the audio session inactive: nothing unless a Speak activated it.
fn release(s: &State) {
    if let Some(session) = &s.services.speech_session {
        session.release();
    }
}
