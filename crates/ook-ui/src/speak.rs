//! Speak (slice 16, #385): the selection menu's item that reads the selection aloud, through
//! Rune's `speech` (`AVSpeechSynthesizer` on both platforms). While a passage is being read, the
//! item is Stop Speaking, the only control (decision 3).
//!
//! - **The handle is made at the first Speak** (decision 9), from [`Services::speech`]: Rune's
//!   `Speech::new` makes the synthesizer and lists every installed voice on the main thread, so
//!   launch, the library and opening a book never make one. It's kept until the app ends.
//! - **One wake, when the reading ends** (decision 10): Rune's `Speech` calls its waker on every
//!   word boundary, and nothing on screen depends on speech, so the waker passes a call on only
//!   once nothing is being read ([`wake_at_the_end`]). Reading a passage draws no frames; its end
//!   wakes one [`poll`], which lets the audio session go.
//! - **A reading belongs to its selection** (decision 4): it stops when the selection it was read
//!   from goes or changes, as the page's `on_selection_change` hears it, and when the book closes
//!   ([`stop`]). A book opens only from the library, after Close, so another book opening stops
//!   it too.
//!
//!   Any change heard while a passage is read is one: at `47afa67` nothing reports the selection
//!   unchanged after Speak (the pick itself, ⌘C, a right-click or a second long press on the same
//!   words, a resize, a focus change: each was tried, #386). Rune's one same-selection report, at a
//!   drag's release, comes after a drag that already changed it. So nothing of the selection at
//!   Speak is kept.
//! - **Also stopped** (#388): by Ask AI itself (`chat::ask_about`: the stage hears nothing while
//!   the panel is open), and on iOS by leaving the app (`on_visibility`; Control Center or a
//!   banner over Ook doesn't, and the Mac's reading goes on). A swipe with a selection does
//!   nothing (ADR-0005 rule 5), and a resize or rotation keeps the selection: neither stops a
//!   reading.
//! - **Nothing of a passage is logged** (decision 13): only errors.
//! - **The audio session** (decision 11, #389): [`Services::speech_session`] is activated just
//!   before a Speak when it isn't already, and deactivated when Ook stops the reading itself
//!   ([`stop`]) and in the first [`poll`] that finds nothing being read: it finished, failed, or
//!   was cancelled by the system. Only `ook-ios` sets one; `ook-ui` holds no iOS code.
//!
//! [`Services::speech`]: crate::Services::speech
//! [`Services::speech_session`]: crate::Services::speech_session

use std::sync::Arc;

use ook_core::voice::{self, Quality, Voice};
use rune::{SelectionMenuContext, Speech, SpeechEvent, SpeechOptions, SpeechVoiceQuality, Tx, Waker};

use crate::State;

/// Makes the synthesizer (decision 9): `Speech::new` in the apps ([`system`]), `Speech::fake`
/// over a test's `FakeSpeech` (`testing::with_speech`). Called once, at the first Speak.
pub type SpeechFactory = Arc<dyn Fn() -> Speech + Send + Sync>;

/// The apps' [`SpeechFactory`]: the system's synthesizer. [`speak`] gives it its waker.
pub fn system() -> SpeechFactory {
    Arc::new(Speech::new)
}

/// The platform's audio session around Speak (decision 11): the iOS app's `AVAudioSession`
/// (`ook-ios`), so a passage is heard with the Silent switch on and other audio ducks. `None` on
/// the Mac, which has no session, and in tests unless one counts it (`testing::with_speech`).
pub trait SpeechSession: Send + Sync {
    /// Sets and activates the session. Called on the UI thread just before a Speak, when the
    /// session isn't already active.
    fn activate(&self);
    /// Deactivates the session, telling other audio it may resume (iOS's
    /// `NotifyOthersOnDeactivation`). Called once after each [`activate`](Self::activate), when
    /// the reading has stopped or ended.
    fn deactivate(&self);
}

/// The synthesizer, once made (at the first Speak).
#[derive(Default)]
pub(crate) struct Speaking {
    speech: Option<Arc<Speech>>,
    /// Whether [`SpeechSession::activate`] ran with no `deactivate` since.
    session_active: bool,
    /// Whether this book's "no voice for these languages" line is logged (once per book).
    logged_unvoiced: bool,
    /// PROTOTYPE: the passage last read, while the selection it was read from stands: the popup
    /// beside it shows, and its Play reads it again.
    passage: Option<Passage>,
    /// PROTOTYPE: whether the popup's button is Stop. Set by a Speak, unset by a stop and by the
    /// [`poll`] that hears the reading end.
    reading: bool,
}

/// A passage as it was read: its text, and the voice picked for it.
struct Passage {
    text: String,
    options: SpeechOptions,
}

impl Speaking {
    /// Whether a passage is being read (Rune's `is_active`: speaking or paused).
    pub(crate) fn is_active(&self) -> bool {
        self.speech.as_ref().is_some_and(|speech| speech.is_active())
    }

    /// What the popup shows: `None` with no passage, else whether it's being read.
    pub(crate) fn popup(&self) -> Option<bool> {
        self.passage.as_ref().map(|_| self.reading)
    }
}

/// Reads `ctx`'s text aloud, what Copy copies (decision 2), making the synthesizer if this is the
/// first Speak, in the voice for the passage's language (decision 7, #387): the selection's
/// languages innermost out, then the book's `dc:language`, through [`voice::voice_for`] over the
/// installed voices (read at each Speak). The voice is passed as an id, never `language(tag)`,
/// which Rune would fall back from silently. With none found no voice is set, and the system's
/// default reads it; that is logged once per book, with the tags and never the text.
pub(crate) fn speak(s: &mut State, ctx: &SelectionMenuContext) {
    // The selection the menu was built for, the one `ctx.text()` reads (never `tx`'s, which a
    // right-click on another word may already have changed). It carries the book's `dc:language`.
    let tags: Vec<String> = match (ctx.selection(), &s.book) {
        (Some(selection), Some(book)) => book.selection_languages(selection),
        _ => Vec::new(),
    };
    let speech = s.speaking.speech.get_or_insert_with(|| {
        let speech = Arc::new((s.services.speech)());
        if let Some(wake) = s.wake.clone() {
            wake_at_the_end(&speech, wake);
        }
        speech
    });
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
    let wanted: Vec<&str> = tags.iter().map(String::as_str).collect();
    let mut options = SpeechOptions::new();
    match voice::voice_for(&wanted, &voices) {
        Some(id) => options = options.voice(id),
        None if !s.speaking.logged_unvoiced => {
            s.speaking.logged_unvoiced = true;
            log::info!("Speak: no installed voice for {wanted:?}: the system's default reads it");
        }
        None => {}
    }
    s.speaking.passage = Some(Passage {
        text: ctx.text().to_owned(),
        options,
    });
    read(s);
}

/// Reads the popup's passage, from its start: a Speak, or the popup's Play.
fn read(s: &mut State) {
    let (Some(speech), Some(passage)) = (&s.speaking.speech, &s.speaking.passage) else {
        return;
    };
    // Once per reading: a Speak over a passage still being read (none is offered: the menu says
    // Stop Speaking then) would otherwise activate twice.
    if !s.speaking.session_active {
        if let Some(session) = &s.services.speech_session {
            session.activate();
        }
        s.speaking.session_active = true;
    }
    speech.speak(&passage.text, &passage.options);
    s.speaking.reading = true;
}

/// The popup's button: Stop while its passage is being read, else Play, as the button showed it (a
/// reading that ended just before the tap isn't started again by it).
pub(crate) fn toggle(s: &mut State, _tx: &mut Tx) {
    if s.speaking.reading {
        stop(s);
    } else {
        read(s);
    }
}

/// The reading stops and the popup goes: its selection went or changed, Ask AI, a surface opened,
/// Close. Whether a popup was there.
pub(crate) fn dismiss(s: &mut State) -> bool {
    stop(s);
    s.speaking.passage.take().is_some()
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

/// The book closed: its reading stops, and its once-a-book log line is spent anew for the next.
pub(crate) fn closed(s: &mut State) {
    dismiss(s);
    s.speaking.logged_unvoiced = false;
}

/// Stops the passage being read, if one is: Stop Speaking, the selection going or changing, Ask AI,
/// Close, leaving the app on iOS. Every stop goes through here. With none, Rune's `stop` reaches no
/// synthesizer. Deactivates the audio session if a Speak activated it, here rather than in [`poll`]:
/// leaving the app may bring no poll after it.
pub(crate) fn stop(s: &mut State) {
    if let Some(speech) = &s.speaking.speech {
        speech.stop();
    }
    s.speaking.reading = false;
    deactivate(s);
}

/// Drains the synthesizer's events: a failed passage is logged once, with its error and never its
/// text (decision 13). With nothing being read, however it ended (Rune's `Finished` or `Failed`,
/// or `Cancelled` if iOS cancels it), lets the audio session go. True when that turns the popup's
/// Stop into Play: the view runs once.
///
/// Workaround: `rune-speech` doesn't manage the iOS session at `47afa67`. anomalyco/rune#11546 asks
/// it to hold one while an utterance is active. Drop the session here and in `ook-ios` once Rune
/// does.
pub(crate) fn poll(s: &mut State) -> bool {
    let Some(speech) = &s.speaking.speech else { return false };
    for event in speech.take_events() {
        if let SpeechEvent::Failed { error, .. } = event {
            log::warn!("Speak failed: {error}");
        }
    }
    if speech.is_active() {
        return false;
    }
    deactivate(s);
    std::mem::take(&mut s.speaking.reading) && s.speaking.passage.is_some()
}

/// Deactivates the audio session, if a Speak activated it.
fn deactivate(s: &mut State) {
    if std::mem::take(&mut s.speaking.session_active)
        && let Some(session) = &s.services.speech_session
    {
        session.deactivate();
    }
}
