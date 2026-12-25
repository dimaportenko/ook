//! Running what recurses as deeply as a book makes it on a stack that's big enough (#427). A stack
//! overflow closes the app, and `catch_unwind` can't catch one.
//!
//! Ook's own walkers have a limit of their own. A dependency's don't, so before one reads a file
//! its depth is bounded from above, by counts that don't depend on how it reads the file, and it
//! runs [`on`] a stack of that many frames. The memory is reserved, and used only as deep as the
//! file really goes.

use std::io;

/// The largest stack reserved. A file that could need more is refused.
pub const MAX: usize = 256 << 20;

/// Runs `f` on a thread of its own with `bytes` of stack, and waits for it. Whatever `f` built that
/// is as deep has to be dropped in it. A panic in `f` goes on in the caller; the error is the
/// system's, when it has no such stack to give.
pub fn on<T: Send>(bytes: usize, f: impl FnOnce() -> T + Send) -> io::Result<T> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("ook-deep".into())
            .stack_size(bytes)
            .spawn_scoped(scope, f)?;
        Ok(thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })
}
