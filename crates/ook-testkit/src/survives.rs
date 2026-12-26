//! A readable red for a stack overflow (#427), which aborts the process and every test in it.

use std::process::Command;

/// Runs `body` in a process of its own, on a thread with `stack` bytes of stack, and fails with
/// what that process said if it didn't live to finish it. `test` is the calling test's own path
/// (`nesting::a_deep_chapter`): this test binary is run again for that one test.
pub fn survives(test: &str, stack: usize, body: impl FnOnce() + Send + 'static) {
    const CHILD: &str = "OOK_SURVIVES";
    if std::env::var(CHILD).is_ok_and(|t| t == test) {
        let thread = std::thread::Builder::new().stack_size(stack).spawn(body);
        if let Err(panic) = thread.expect("a thread").join() {
            std::panic::resume_unwind(panic);
        }
        return;
    }
    let child = Command::new(std::env::current_exe().expect("this test binary"))
        .args([test, "--exact", "--nocapture"])
        .env(CHILD, test)
        .output()
        .expect("the test binary runs again");
    let (out, err) = (
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
    assert!(
        child.status.success(),
        "the app would have closed or failed ({}):\n{}",
        child.status,
        err.trim()
    );
    assert!(out.contains("1 passed"), "no test is called {test}: {out}");
}
