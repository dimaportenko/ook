# Apple apps are thin native hosts built with XcodeGen and cargo, not a Rust-side bundler

The iOS app is a thin Swift UIScene host that embeds Rune's own UIKit `RuneView` (made by `rune::ios::view_app`) as the scene's only content view. `RuneView` does the platform work: the `CADisplayLink` and its pause at rest, the app lifecycle, touch, safe-area and keyboard insets, `UITextInput`, selection handles and the edit menu, and the VoiceOver bridge. The Rust side is an `ook-ios` staticlib that exposes a small hand-written C ABI, mainly a call that returns the `RuneView`. An XcodeGen `project.yml` in `apps/ios` generates the Xcode project, which is gitignored. A build phase runs `cargo build` for `aarch64-apple-ios` or `aarch64-apple-ios-sim`, and Xcode does signing, entitlements, the asset catalog and installing. The macOS app is a plain Rust binary (`apps/macos`) on Rune's own `App`. A `just` recipe assembles and signs its `.app` from a checked-in `Info.plist`, an icon and the binary. Fonts and the RS stylesheet are compiled into the binary with `include_bytes!`, so neither platform has a resource path. Decided in [Decide the iOS host and packaging](https://github.com/dimaportenko/ook/issues/20). The switch from `LayerHost` to `RuneView` was decided in [Revisit the iOS host now that Rune ships RuneView](https://github.com/dimaportenko/ook/issues/24).

## Considered options

- **`dx` (Dioxus CLI)**: what `ook-reader` used. We no longer use Dioxus, and `dx`'s iOS path was what forced a side-by-side Xcode 26 to work around the missing UIScene support.
- **cargo-mobile2 / xbuild**: they generate a host for winit-style apps. Rune on iOS isn't a winit app, so we'd fight the generated host. Device signing and entitlements still end up in Xcode.
- **A `swiftc` script with no Xcode project** (the spike's `ios/build.sh`): good enough for the simulator. It can't do provisioning profiles, the `keychain-access-groups` entitlement or Instruments without re-implementing Xcode by hand, which is what `ook-reader`'s justfile ended up doing with `codesign` and `plutil`.
- **A committed `.xcodeproj`**: works, but its diffs are unreadable. `ook-signing` already uses XcodeGen with the same team.
- **Our own Swift host over `rune::embed::LayerHost`** (the first choice, 2026-12-04): we would own the display link, lifecycle, `UITextInput`, selection handles and an `accesskit_ios` bridge. Rune then shipped `RuneView`, which already does all of that. With `LayerHost`, VoiceOver sees nothing on iOS ([Spike VoiceOver reading of a paginated page](https://github.com/dimaportenko/ook/issues/23)).
- **`rune::run` / `App::run` on iOS** (Rune makes the `UIApplicationMain` and scene delegate itself): even thinner. We didn't pick it because only the embedded `view_app` path was tried in the simulator, and our own scene keeps a place for a wrapper view around `RuneView` (for example, read-all page turns after parity).

## Consequences

- The Swift host is a scene delegate and one view controller that adds the `RuneView`. Everything else is Rust. Rune is never forked. If `RuneView` lacks something, we file an issue with Rune or wrap the view; we never re-implement it.
- iOS behaviour now follows Rune's `dev`. Bumping Rune means re-checking the per-slice by-hand checks on iOS (frames at rest, VoiceOver, text input).
- Building iOS needs Xcode 27 and XcodeGen on the machine. `cargo test` for every crate still runs without either.
- Changing the FFI surface means editing the C header and the Swift caller together. It stays very small: create the view, plus a few callbacks.
