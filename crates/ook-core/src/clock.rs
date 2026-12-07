//! The wall clock, for the apps only: the library takes `now` as an argument (unix seconds), so
//! tests pass their own and never read this (CODING_STANDARDS "Reliable").

/// Seconds since the Unix epoch, or 0 if the clock is before it.
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}
