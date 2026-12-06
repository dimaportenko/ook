//! The build stamp's two decisions as pure functions (#89), shared by `build.rs` (which
//! `#[path]`-includes this file) and the unit tests below, so `just check` and CI protect
//! "release builds stay clean".

/// Whether this build shows the commit: a debug build, or any build made with `OOK_DEV_BUILD`
/// set to something other than empty or `0` (`just walk` sets it, to build `--release` and still
/// show the commit). `profile` is cargo's `PROFILE`.
pub fn is_dev_build(profile: Option<&str>, dev_env: Option<&str>) -> bool {
    profile == Some("debug") || dev_env.is_some_and(|v| !v.is_empty() && v != "0")
}

/// The stamp: `<commit>[-dirty]`, or `unknown` when git gave no commit.
pub fn stamp(commit: Option<&str>, dirty: bool) -> String {
    match commit.filter(|c| !c.is_empty()) {
        Some(c) if dirty => format!("{c}-dirty"),
        Some(c) => c.to_string(),
        None => "unknown".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_builds_are_dev_builds() {
        assert!(is_dev_build(Some("debug"), None));
    }

    #[test]
    fn release_builds_are_clean_unless_asked() {
        assert!(!is_dev_build(Some("release"), None));
        assert!(!is_dev_build(None, None));
        for off in ["", "0"] {
            assert!(!is_dev_build(Some("release"), Some(off)), "OOK_DEV_BUILD={off:?}");
        }
        for on in ["1", "yes"] {
            assert!(is_dev_build(Some("release"), Some(on)), "OOK_DEV_BUILD={on:?}");
        }
    }

    #[test]
    fn stamp_is_commit_dirty_or_unknown() {
        assert_eq!(stamp(Some("abc1234"), false), "abc1234");
        assert_eq!(stamp(Some("abc1234"), true), "abc1234-dirty");
        assert_eq!(stamp(None, false), "unknown");
        assert_eq!(stamp(None, true), "unknown");
        assert_eq!(stamp(Some(""), false), "unknown");
    }
}
