// The ook-ios C ABI (apps/ios/ook-ios/src/lib.rs), used as the Swift bridging header.
// Keep it in step with the Rust side (ADR-0004).

// The RuneView (a UIView *, +1 retained) showing the reader. Call on the main thread.
void *_Nonnull ook_ios_new_view(void);
