//! Speak's audio session on iOS (slice 16, decision 11, #389): `AVAudioSession.sharedInstance()`
//! set to `.playback` / `.spokenAudio`, ducking other audio, just before a Speak, and let go with
//! `.notifyOthersOnDeactivation` when the reading stops or ends, so ducked music comes back up.
//!
//! `rune-speech` never touches the session at `47afa67`, so without this a passage plays in the
//! default `.soloAmbient` session: the Silent switch mutes it, and it stops other audio. Rune
//! issue (drafted in #389, waiting for the user's OK): `rune-speech` should hold this lease itself
//! while an utterance is active, as `rune-media`'s `audio/ios.rs` does for playback. Drop this
//! module, and `Services::speech_session`, once it does.
//!
//! **No headless test reaches it** (`CODING_STANDARDS.md`, hosts): `ook-ui`'s tests count the
//! calls through `testing::with_speech`, and the sound is #391's walk, iPhone steps 2 (heard with
//! the Silent switch on), 3 (music ducked, and back up after) and 6 (silence after the Home
//! Screen).

#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::msg_send;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::{NSError, NSString};

/// `AVAudioSessionCategoryOptionDuckOthers`.
const DUCK_OTHERS: usize = 0x2;
/// `AVAudioSessionCategoryOptionInterruptSpokenAudioAndMixWithOthers`: a podcast pauses rather
/// than being ducked under the voice.
const INTERRUPT_SPOKEN_AUDIO_AND_MIX_WITH_OTHERS: usize = 0x11;
/// `AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation`.
const NOTIFY_OTHERS_ON_DEACTIVATION: usize = 1;
/// `AVAudioSessionErrorCodeIsBusy`: the session was deactivated while the voice's audio was still
/// winding down. iOS 8 to 25 return it and deactivate anyway; iOS 26 no longer returns it.
const IS_BUSY: isize = u32::from_be_bytes(*b"!act") as isize;

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVAudioSessionCategoryPlayback: &'static NSString;
    static AVAudioSessionModeSpokenAudio: &'static NSString;
}

/// Whether a session call has failed: the first failure is logged, the rest aren't.
static FAILED: AtomicBool = AtomicBool::new(false);

/// The app's `AVAudioSession`, for [`ook_ui::Services::speech_session`].
pub struct AudioSession;

#[allow(
    clippy::disallowed_macros,
    reason = "`msg_send!` expands to `concat!`, not to hide a path (#96)"
)]
impl ook_ui::SpeechSession for AudioSession {
    fn activate(&self) {
        with_session(|session| {
            // SAFETY: `session` is `AVAudioSession.sharedInstance`, the category and mode are
            // AVFoundation's immutable `NSString` constants, and the selectors match AVFAudio's
            // `setCategory:mode:options:error:` and `setActive:error:`.
            unsafe {
                let set: Result<(), Retained<NSError>> = msg_send![
                    session,
                    setCategory: AVAudioSessionCategoryPlayback,
                    mode: AVAudioSessionModeSpokenAudio,
                    options: DUCK_OTHERS | INTERRUPT_SPOKEN_AUDIO_AND_MIX_WITH_OTHERS,
                    error: _
                ];
                set.map_err(|e| ("setCategory", e))?;
                let active: Result<(), Retained<NSError>> = msg_send![session, setActive: Bool::YES, error: _];
                active.map_err(|e| ("setActive", e))
            }
        });
    }

    fn deactivate(&self) {
        with_session(|session| {
            // SAFETY: as above, `setActive:withOptions:error:`.
            let res: Result<(), Retained<NSError>> = unsafe {
                msg_send![
                    session,
                    setActive: Bool::NO,
                    withOptions: NOTIFY_OTHERS_ON_DEACTIVATION,
                    error: _
                ]
            };
            match res {
                // Harmless right after `stopSpeaking`, and it would use up the one logged failure.
                Err(e) if e.code() == IS_BUSY => Ok(()),
                res => res.map_err(|e| ("setActive(false)", e)),
            }
        });
    }
}

/// Logs the first failure only: the call and the error, nothing of a passage (decision 13).
fn log_once(what: &str, error: impl std::fmt::Display) {
    if !FAILED.swap(true, Ordering::Relaxed) {
        log::warn!("Speak's audio session: {what} failed: {error}");
    }
}

/// Runs `call` on the shared session, logging its failure ([`log_once`]).
#[allow(
    clippy::disallowed_macros,
    reason = "`msg_send!` expands to `concat!`, not to hide a path (#96)"
)]
fn with_session(call: impl FnOnce(&AnyObject) -> Result<(), (&'static str, Retained<NSError>)>) {
    autoreleasepool(|_| {
        let Some(class) = AnyClass::get(c"AVAudioSession") else {
            log_once("AVAudioSession", "no such class");
            return;
        };
        // SAFETY: `sharedInstance` returns the process-lifetime singleton.
        let session: Retained<AnyObject> = unsafe { msg_send![class, sharedInstance] };
        if let Err((what, error)) = call(&session) {
            log_once(what, error.localizedDescription());
        }
    });
}
