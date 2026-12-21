//! Speak (slice 16, #385): the selection menu's item that reads the selection aloud, through
//! Rune's `speech` (`AVSpeechSynthesizer` on both platforms). While a passage is being read, the
//! item is Stop Speaking, the only control (decision 3).
//!
//! - **The handle is made at the first Speak** (decision 9), from [`Services::speech`]: Rune's
//!   `Speech::new` makes the synthesizer and lists every installed voice on the main thread, so
//!   launch, the library and opening a book never make one. It's kept until the app ends.
//! - **No waker** (decision 10): Rune's `Speech` would wake the app on every word boundary, and
//!   nothing on screen depends on speech, so reading a passage draws no frames. [`poll`] drains
//!   its events whenever the app polls anyway.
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
//! - **Nothing of a passage is logged** (decision 13): only errors.
//!
//! [`Services::speech`]: crate::Services::speech

use std::sync::Arc;

use rune::{SelectionMenuContext, Speech, SpeechEvent, SpeechOptions};

use crate::State;

/// Makes the synthesizer (decision 9): `Speech::new` in the apps ([`system`]), `Speech::fake`
/// over a test's `FakeSpeech` (`testing::with_speech`). Called once, at the first Speak.
pub type SpeechFactory = Arc<dyn Fn() -> Speech + Send + Sync>;

/// The apps' [`SpeechFactory`]: the system's synthesizer, with no waker (decision 10).
pub fn system() -> SpeechFactory {
    Arc::new(Speech::new)
}

/// The synthesizer, once made (at the first Speak).
#[derive(Default)]
pub(crate) struct Speaking {
    speech: Option<Speech>,
}

impl Speaking {
    /// Whether a passage is being read (Rune's `is_active`: speaking or paused).
    pub(crate) fn is_active(&self) -> bool {
        self.speech.as_ref().is_some_and(Speech::is_active)
    }
}

/// Reads `ctx`'s text aloud, what Copy copies (decision 2), making the synthesizer if this is the
/// first Speak. In the default voice: the passage's language is #387's.
pub(crate) fn speak(s: &mut State, ctx: &SelectionMenuContext) {
    let speech = s.speaking.speech.get_or_insert_with(|| (s.services.speech)());
    speech.speak(ctx.text(), &SpeechOptions::new());
}

/// Stops the passage being read, if one is: Stop Speaking, the selection going or changing, Close.
/// With none, Rune's `stop` reaches no synthesizer.
pub(crate) fn stop(s: &mut State) {
    if let Some(speech) = &s.speaking.speech {
        speech.stop();
    }
}

/// Drains the synthesizer's events, when the app polls anyway (no waker, decision 10): a failed
/// passage is logged once, with its error and never its text (decision 13). Never changes the
/// view.
pub(crate) fn poll(s: &mut State) {
    let Some(speech) = &s.speaking.speech else { return };
    for event in speech.take_events() {
        if let SpeechEvent::Failed { error, .. } = event {
            log::warn!("Speak failed: {error}");
        }
    }
}
