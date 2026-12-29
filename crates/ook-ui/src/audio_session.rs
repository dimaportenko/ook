//! The order of Speak's audio session calls (#410). iOS's `setActive(false)` blocks its caller for
//! ~0.58 s, and `setActive(true)` blocks too, so one serial worker thread makes every call, and the
//! UI thread only says what it wishes. Nothing here is Rune's or iOS's: the calls themselves are
//! behind [`SpeechSession`] (`ook-ios`'s `AVAudioSession`, a test's counter).
//!
//! **The latest wish wins** ([`Order`]). A Speak or Play cancels a deactivation that hasn't started:
//! the session is still active, so the passage is read at once. With one running, the activation
//! follows it on the worker. **The UI thread waits for no call** (#411: an activation takes 5–23 ms
//! on the iPhone, of a 16.7 ms budget): unless the session is active already,
//! [`SerialSession::activate`] returns at once with "not yet", and the worker wakes the app once it
//! is. Only then is the synthesizer given the passage (`speak::poll`), so a running deactivation
//! can't stop it.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// The platform's audio session around Speak (slice 16, decision 11): the iOS app's
/// `AVAudioSession` (`ook-ios`), so a passage is heard with the Silent switch on and other audio
/// ducks. The Mac has none. Every call but [`keep_alive`](Self::keep_alive) is made on
/// [`SerialSession`]'s worker thread, one at a time.
pub trait SpeechSession: Send + Sync {
    /// Sets and activates the session. May block.
    fn activate(&self);
    /// Deactivates the session, telling other audio it may resume (iOS's
    /// `NotifyOthersOnDeactivation`). May block.
    fn deactivate(&self);
    /// Taken on the UI thread when a deactivation is wished, and dropped once the session has
    /// settled: what lets the deactivation finish if the app is leaving (iOS's background task).
    fn keep_alive(&self) -> Option<KeepAlive> {
        None
    }
}

/// How long a test waits for the worker, or the worker for a test, before failing.
#[cfg(feature = "testing")]
pub(crate) const STUCK: std::time::Duration = std::time::Duration::from_secs(10);

/// [`SpeechSession::keep_alive`]'s guard: dropping it lets the app be suspended.
pub type KeepAlive = Box<dyn Send>;

/// Called on the worker once a session that wasn't active at [`SerialSession::activate`] is: the
/// app's waker.
type Ready = Arc<dyn Fn() + Send + Sync>;

/// What's wished, what the session is, and what's running. One call at a time, and only ever the
/// one that gets the session from what it is to what's wished now.
#[derive(Debug, Default)]
struct Order {
    wanted: bool,
    /// What the last call that ended left the session as.
    active: bool,
    /// The call under way: `true` for `activate`.
    running: Option<bool>,
}

impl Order {
    /// True when the session is active already, with nothing running: a deactivation not yet started
    /// is off.
    fn want_active(&mut self) -> bool {
        self.wanted = true;
        self.is_ready()
    }

    /// True when this wish leaves a deactivation to make.
    fn want_inactive(&mut self) -> bool {
        std::mem::take(&mut self.wanted) && (self.active || self.running.is_some())
    }

    /// The call to make now, if one is due: `true` for `activate`.
    fn begin(&mut self) -> Option<bool> {
        if self.running.is_some() || self.wanted == self.active {
            return None;
        }
        self.running = Some(self.wanted);
        self.running
    }

    fn finish(&mut self) {
        if let Some(active) = self.running.take() {
            self.active = active;
        }
    }

    /// Active, and staying so.
    fn is_ready(&self) -> bool {
        self.running.is_none() && self.wanted && self.active
    }

    /// Nothing running and nothing due.
    #[cfg(feature = "testing")]
    fn is_settled(&self) -> bool {
        self.running.is_none() && self.wanted == self.active
    }
}

#[derive(Default)]
struct Inner {
    order: Order,
    /// The last [`SerialSession::activate`]'s waker. A release leaves it: the session is next active
    /// for a later `activate`, which leaves its own. (The worker may have taken it just before the
    /// release: that costs one spare poll, which finds nothing to read.)
    ready: Option<Ready>,
    keep: Option<KeepAlive>,
    spawned: bool,
    /// Whether the worker is waking the app, for [`SerialSession::settle`].
    #[cfg(feature = "testing")]
    waking: bool,
    /// The last [`SerialSession`] is gone: the worker makes what's due, then ends.
    closed: bool,
}

struct Shared {
    session: Arc<dyn SpeechSession>,
    inner: Mutex<Inner>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn work(&self) {
        user_initiated_qos();
        let mut inner = self.lock();
        loop {
            if let Some(activate) = inner.order.begin() {
                drop(inner);
                if activate {
                    self.session.activate();
                } else {
                    self.session.deactivate();
                }
                inner = self.lock();
                inner.order.finish();
                if inner.order.is_ready()
                    && let Some(ready) = inner.ready.take()
                {
                    #[cfg(feature = "testing")]
                    {
                        inner.waking = true;
                    }
                    drop(inner);
                    ready();
                    inner = self.lock();
                    #[cfg(feature = "testing")]
                    {
                        inner.waking = false;
                    }
                }
                self.changed.notify_all();
                continue;
            }
            // Settled: the app may be suspended. Dropped under the lock, so a waiter that sees no
            // guard sees it ended.
            inner.keep = None;
            self.changed.notify_all();
            if inner.closed {
                return;
            }
            inner = self.changed.wait(inner).unwrap_or_else(|e| e.into_inner());
        }
    }
}

struct Handle(Arc<Shared>);

/// Whether a wish waits for the worker, asked at each one.
#[cfg(feature = "testing")]
type InStep = Arc<dyn Fn() -> bool + Send + Sync>;

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.lock().closed = true;
        self.0.changed.notify_all();
    }
}

/// A [`SpeechSession`] whose calls one worker thread makes, in the order the wishes leave. The
/// thread starts at the first [`activate`](Self::activate), never at launch.
#[derive(Clone)]
pub struct SerialSession {
    handle: Arc<Handle>,
    #[cfg(feature = "testing")]
    in_step: Option<InStep>,
}

impl SerialSession {
    pub fn new(session: Arc<dyn SpeechSession>) -> SerialSession {
        SerialSession {
            handle: Arc::new(Handle(Arc::new(Shared {
                session,
                inner: Mutex::default(),
                changed: Condvar::new(),
            }))),
            #[cfg(feature = "testing")]
            in_step: None,
        }
    }

    /// For tests: whenever `wait` says so, [`activate`](Self::activate) and
    /// [`release`](Self::release) return only once the worker is done, so what a test does next
    /// doesn't depend on when the worker ran.
    #[cfg(feature = "testing")]
    pub(crate) fn in_step(mut self, wait: impl Fn() -> bool + Send + Sync + 'static) -> SerialSession {
        self.in_step = Some(Arc::new(wait));
        self
    }

    fn shared(&self) -> &Arc<Shared> {
        &self.handle.0
    }

    /// Wishes the session active, without waiting. True when it is already. Else false, and `ready`
    /// is called once it's active and still wished so.
    ///
    /// Also true if the worker thread can't start, though no call is made then and the session
    /// stays inactive: the passage is read in the platform's default session.
    pub(crate) fn activate(&self, ready: Option<Ready>) -> bool {
        let shared = self.shared();
        let mut inner = shared.lock();
        if inner.order.want_active() {
            return true;
        }
        if !inner.spawned {
            let worker = shared.clone();
            let spawned = std::thread::Builder::new()
                .name("ook-speech-session".into())
                .spawn(move || worker.work());
            if let Err(e) = spawned {
                log::warn!("Speak's audio session: no worker thread: {e}");
                inner.order = Order::default();
                return true;
            }
            inner.spawned = true;
        }
        inner.ready = ready;
        shared.changed.notify_all();
        drop(inner);
        #[cfg(feature = "testing")]
        self.keep_step();
        false
    }

    /// For tests: waits for the worker, if they asked for that ([`in_step`](Self::in_step)).
    #[cfg(feature = "testing")]
    fn keep_step(&self) {
        if self.in_step.as_ref().is_some_and(|wait| wait()) {
            self.settle();
        }
    }

    /// Wishes the session inactive, without waiting. Nothing if it's wished so already.
    pub(crate) fn release(&self) {
        let shared = self.shared();
        if !shared.lock().order.wanted {
            return;
        }
        // Before the worker can start on it, and outside the lock: it's the platform's call.
        let keep = shared.session.keep_alive();
        let mut inner = shared.lock();
        if inner.order.want_inactive() {
            inner.keep = keep;
            shared.changed.notify_all();
        }
        drop(inner);
        #[cfg(feature = "testing")]
        self.keep_step();
    }

    /// Whether a passage may be read: the session is active and staying so, or there's no worker to
    /// activate it (its thread couldn't start), so nothing to wait for.
    pub(crate) fn is_ready(&self) -> bool {
        let inner = self.shared().lock();
        !inner.spawned || inner.order.is_ready()
    }

    /// Waits for the worker to have made every call due, woken the app and dropped its guard.
    #[cfg(feature = "testing")]
    pub(crate) fn settle(&self) {
        let shared = self.shared();
        let (inner, waited) = shared
            .changed
            .wait_timeout_while(shared.lock(), STUCK, |inner| {
                !inner.order.is_settled() || inner.waking || inner.keep.is_some()
            })
            .unwrap_or_else(|e| e.into_inner());
        assert!(
            !waited.timed_out(),
            "the session's worker is stuck: {:?}, guard held: {}",
            inner.order,
            inner.keep.is_some()
        );
    }
}

/// The reader waits for this worker to activate before a passage is heard, so it runs at the UI
/// thread's urgency.
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn user_initiated_qos() {
    // SAFETY: sets the calling thread's own QoS class; no pointers are passed.
    let failed = unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0) };
    if failed != 0 {
        log::warn!("Speak's audio session runs at its default QoS: error {failed}");
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn user_initiated_qos() {}

#[cfg(test)]
mod tests {
    use super::Order;

    /// A released wish wakes nobody, neither as the running call ends nor at a later activation asked
    /// for with no waker.
    #[test]
    fn a_released_wait_wakes_nobody_later() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::mpsc::{Receiver, Sender, channel};
        use std::sync::{Arc, Mutex};

        /// Says when its deactivation starts, then waits to be told to end it; says when it's
        /// dropped, which is after the worker has ended.
        struct Held(Sender<&'static str>, Mutex<Receiver<()>>);
        impl super::SpeechSession for Held {
            fn activate(&self) {}
            fn deactivate(&self) {
                let _ = self.0.send("deactivating");
                let _ = self.1.lock().unwrap().recv_timeout(super::STUCK);
            }
        }
        impl Drop for Held {
            fn drop(&mut self) {
                let _ = self.0.send("dropped");
            }
        }

        let (says, said) = channel();
        let (go, held) = channel();
        let session = super::SerialSession::new(Arc::new(Held(says, Mutex::new(held))));
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        let ready: super::Ready = Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        activated(&session);
        session.release();
        assert_eq!(said.recv_timeout(super::STUCK), Ok("deactivating"));
        assert!(!session.activate(Some(ready.clone())), "a deactivation is running");
        session.release();
        go.send(()).unwrap();
        session.settle();
        activated(&session);
        drop(session);
        assert_eq!(said.recv_timeout(super::STUCK), Ok("dropped"));
        assert_eq!(wakes.load(Ordering::Relaxed), 0);
    }

    /// The platform's guard is taken on the calling thread before the worker is told to
    /// deactivate: iOS may suspend an app whose background task begins too late.
    #[test]
    fn the_guard_is_taken_before_the_worker_is_told() {
        use std::sync::{Arc, Mutex, OnceLock, Weak};
        use std::thread::{ThreadId, current};

        #[derive(Default)]
        struct Guards {
            shared: OnceLock<Weak<super::Shared>>,
            seen: Mutex<Vec<(bool, ThreadId)>>,
        }
        impl super::SpeechSession for Guards {
            fn activate(&self) {}
            fn deactivate(&self) {}
            fn keep_alive(&self) -> Option<super::KeepAlive> {
                let shared = self.shared.get().and_then(Weak::upgrade).unwrap();
                // The worker deactivates only once nothing wishes the session active.
                let untold = shared.lock().order.wanted;
                self.seen.lock().unwrap().push((untold, current().id()));
                None
            }
        }
        let guards = Arc::new(Guards::default());
        let session = super::SerialSession::new(guards.clone());
        guards.shared.set(Arc::downgrade(session.shared())).unwrap();
        activated(&session);
        session.release();
        assert_eq!(*guards.seen.lock().unwrap(), [(true, current().id())]);
    }

    /// The worker ends with its last handle, after making the call still due.
    #[test]
    fn a_dropped_session_is_still_let_go() {
        use std::sync::Arc;
        use std::sync::mpsc::{Sender, channel};

        struct Says(Sender<&'static str>);
        impl super::SpeechSession for Says {
            fn activate(&self) {
                let _ = self.0.send("activate");
            }
            fn deactivate(&self) {
                let _ = self.0.send("deactivate");
            }
        }
        impl Drop for Says {
            fn drop(&mut self) {
                let _ = self.0.send("dropped");
            }
        }
        let (tx, said) = channel();
        let session = super::SerialSession::new(Arc::new(Says(tx)));
        activated(&session);
        session.release();
        drop(session);
        for expected in ["activate", "deactivate", "dropped"] {
            assert_eq!(said.recv_timeout(std::time::Duration::from_secs(10)), Ok(expected));
        }
    }

    /// Wishes `session` active, and waits for its worker to have activated it.
    fn activated(session: &super::SerialSession) {
        assert!(!session.activate(None), "not waited for");
        session.settle();
        assert!(session.is_ready());
    }

    /// With no worker nobody would ever say the session is active, so nothing waits for it.
    #[test]
    fn with_no_worker_nothing_waits() {
        struct Never;
        impl super::SpeechSession for Never {
            fn activate(&self) {}
            fn deactivate(&self) {}
        }
        assert!(super::SerialSession::new(std::sync::Arc::new(Never)).is_ready());
    }

    /// An `Order` with its session active and nothing running.
    fn active() -> Order {
        let mut order = Order::default();
        assert!(!order.want_active());
        assert_eq!(order.begin(), Some(true));
        order.finish();
        assert!(order.is_ready());
        order
    }

    #[test]
    fn a_speak_cancels_a_deactivation_not_yet_started() {
        let mut order = active();
        assert!(order.want_inactive());
        assert!(order.want_active());
        assert_eq!(order.begin(), None, "no call is left");
    }

    #[test]
    fn a_running_deactivation_is_followed_by_the_activation() {
        let mut order = active();
        assert!(order.want_inactive());
        assert_eq!(order.begin(), Some(false));
        assert!(!order.want_active());
        assert_eq!(order.begin(), None, "one call at a time");
        order.finish();
        assert!(!order.is_ready(), "deactivated");
        assert_eq!(order.begin(), Some(true));
        assert!(!order.is_ready(), "still activating");
        assert_eq!(order.begin(), None, "one activation");
        order.finish();
        assert!(order.is_ready());
    }

    #[test]
    fn a_stop_while_waiting_leaves_the_session_inactive() {
        let mut order = active();
        order.want_inactive();
        order.begin();
        order.want_active();
        assert!(order.want_inactive());
        order.finish();
        assert_eq!(order.begin(), None);
        assert!(!order.active);
    }

    #[test]
    fn a_stop_during_an_activation_deactivates_after_it() {
        let mut order = Order::default();
        order.want_active();
        order.begin();
        assert!(order.want_inactive());
        order.finish();
        assert!(!order.is_ready());
        assert_eq!(order.begin(), Some(false));
    }

    /// The reader waits on the worker, so it runs at the UI thread's QoS, read back from the system.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_session_s_worker_runs_at_user_initiated_qos() {
        use std::sync::{Arc, Mutex};

        struct Reads(Mutex<Option<u32>>);
        impl super::SpeechSession for Reads {
            fn activate(&self) {
                let mut class = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
                let mut priority = 0;
                // SAFETY: reads the calling thread's own QoS into two locals.
                let read = unsafe { libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, &mut priority) };
                assert_eq!(read, 0);
                *self.0.lock().unwrap() = Some(class as u32);
            }
            fn deactivate(&self) {}
        }
        let reads = Arc::new(Reads(Mutex::new(None)));
        activated(&super::SerialSession::new(reads.clone()));
        let class = *reads.0.lock().unwrap();
        assert_eq!(class, Some(libc::qos_class_t::QOS_CLASS_USER_INITIATED as u32));
    }
}
