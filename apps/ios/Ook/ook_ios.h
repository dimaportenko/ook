// The ook-ios C ABI (apps/ios/ook-ios/src/lib.rs), used as the Swift bridging header.
// Keep it in step with the Rust side (ADR-0004).

#include <stdbool.h>
#include <stdint.h>

// The RuneView (a UIView *, +1 retained) showing the reader. Call on the main thread.
void *_Nonnull ook_ios_new_view(void);

// Rune's own, linked in through ook-ios (Rune's `RuneView.h` at the pinned rev, which Ook doesn't
// import as a module): the per-screen system chrome the app last asked for (#203: the status
// bar's style follows the theme). `status_bar_style` is a `UIStatusBarStyle` raw value: 0
// default, 1 light content, 3 dark content. Keep it in step with Rune's header on a bump.
typedef struct RuneIosSystemChrome {
    uint32_t orientation_mask;
    bool has_orientations;
    bool status_bar_hidden;
    int32_t status_bar_style;
    bool home_indicator_auto_hidden;
    uint32_t deferred_system_gesture_edges;
} RuneIosSystemChrome;

// The system chrome `view` (a RuneView) holds. Call on the main thread.
RuneIosSystemChrome rune_ios_view_system_chrome(void *_Nonnull view);
