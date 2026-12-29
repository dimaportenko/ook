//! Speak's audio session on iOS (slice 16, decision 11, #389): `AVAudioSession.sharedInstance()`
//! set to `.playback` / `.spokenAudio`, ducking other audio, just before a Speak, and let go with
//! `.notifyOthersOnDeactivation` when the reading stops or ends, so ducked music comes back up.
//!
//! `setActive` blocks (~0.58 s to deactivate, #410), so `ook_ui::SerialSession` calls
//! [`activate`](ook_ui::SpeechSession::activate) and `deactivate` from its worker thread, one at a
//! time. A deactivation runs under a background task ([`BackgroundTask`]), so leaving the app
//! doesn't suspend it half done.
//!
//! Without this a passage plays in the default `.soloAmbient` session: the Silent switch mutes it,
//! and it stops other audio. **`rune-speech` can hold a session itself** (anomalyco/rune#11546, read at
//! `f45386f`), and Ook turns that off (`SpeechAudioSession::Unmanaged`, #440), so there's one owner.
//! Three things would be lost with Rune's. Drop this module, `Services::speech_session` and
//! `ook-ui`'s `audio_session` once it has them:
//! - a background task round the deactivation as the app is left;
//! - ducking music and pausing a podcast at once (its policies do one or the other);
//! - an error when iOS refuses a call (it drops them).
//!
//! **No headless test reaches it** (`CODING_STANDARDS.md`, hosts): `ook-ui`'s tests count the
//! calls and order them through `testing::with_speech`, and the sound is #391's walk, iPhone steps
//! 2 (heard with the Silent switch on), 3 (music ducked, and back up after) and 6 (silence after
//! the Home Screen).

#![allow(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};

use block2::RcBlock;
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

/// `UIBackgroundTaskInvalid`.
const NO_TASK: usize = 0;
/// Written by the expiration handler, which has ended the task.
const EXPIRED: usize = usize::MAX;

/// `UIApplication.sharedApplication`, as [`BackgroundTask::begin`] read it on the UI thread:
/// ending a task is safe on any thread, asking for the application isn't.
static APPLICATION: AtomicPtr<AnyObject> = AtomicPtr::new(std::ptr::null_mut());

/// A `UIApplication` background task, ended when dropped or when iOS says time is up.
struct BackgroundTask(Arc<AtomicUsize>);

#[allow(
    clippy::disallowed_macros,
    reason = "`msg_send!` expands to `concat!`, not to hide a path (#96)"
)]
impl BackgroundTask {
    /// Begins one. On the UI thread only, and before the app is suspended.
    fn begin() -> Option<BackgroundTask> {
        autoreleasepool(|_| {
            let class = AnyClass::get(c"UIApplication")?;
            // SAFETY: on the UI thread, `sharedApplication` returns the process-lifetime
            // singleton, or nil.
            let app: *mut AnyObject = unsafe { msg_send![class, sharedApplication] };
            APPLICATION.store(app, Ordering::Release);
            // SAFETY: `app` is that singleton, or null.
            let app = unsafe { app.as_ref() }?;
            let task = Arc::new(AtomicUsize::new(NO_TASK));
            let expiring = task.clone();
            let expired = RcBlock::new(move || end_task(expiring.swap(EXPIRED, Ordering::AcqRel)));
            let name = NSString::from_str("ook.speak-session");
            // SAFETY: the selector matches UIKit's; UIKit copies the handler.
            let id: usize =
                unsafe { msg_send![app, beginBackgroundTaskWithName: &*name, expirationHandler: &*expired] };
            // The handler may have run already: then there's nothing to keep.
            if task
                .compare_exchange(NO_TASK, id, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                end_task(id);
            }
            Some(BackgroundTask(task))
        })
    }
}

impl Drop for BackgroundTask {
    fn drop(&mut self) {
        end_task(self.0.swap(NO_TASK, Ordering::AcqRel));
    }
}

/// Ends the background task `id`, if it is one.
#[allow(
    clippy::disallowed_macros,
    reason = "`msg_send!` expands to `concat!`, not to hide a path (#96)"
)]
fn end_task(id: usize) {
    if id == NO_TASK || id == EXPIRED {
        return;
    }
    // SAFETY: the pointer is null or the process-lifetime singleton.
    if let Some(app) = unsafe { APPLICATION.load(Ordering::Acquire).as_ref() } {
        // SAFETY: `endBackgroundTask:` takes the identifier begun above, once, from any thread.
        autoreleasepool(|_| unsafe {
            let _: () = msg_send![app, endBackgroundTask: id];
        });
    }
}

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
            // `setCategory:mode:options:error:` and `setActive:error:`. Off the main thread:
            // `AVAudioSession` isn't main-thread-only, its header asks that the blocking
            // `setActive:` not run where a long block matters, and one worker makes every call,
            // so no two are ever under way.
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

    fn keep_alive(&self) -> Option<ook_ui::KeepAlive> {
        BackgroundTask::begin().map(|task| Box::new(task) as ook_ui::KeepAlive)
    }

    fn deactivate(&self) {
        with_session(|session| {
            // SAFETY: as above, `setActive:withOptions:error:`, on the same one worker.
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
