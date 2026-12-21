//! The `app` binary's one logger: [`capture_logs`] reads back what a closure logs.

use std::cell::RefCell;

/// What `f` logs on this thread, at every level, one line per record (`LEVEL message`). The
/// binary's one logger keeps records only for a thread inside `capture_logs`, so tests running in
/// parallel never see each other's, and what a worker thread logs isn't kept.
pub(crate) fn capture_logs(f: impl FnOnce()) -> Vec<String> {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&Capture).expect("no other logger in the test binary");
        log::set_max_level(log::LevelFilter::Trace);
    });
    CAPTURED.set(Some(Vec::new()));
    f();
    CAPTURED.take().unwrap_or_default()
}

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
