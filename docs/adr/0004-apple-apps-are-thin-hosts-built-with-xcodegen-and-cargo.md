# Apple apps are thin native hosts built with XcodeGen and cargo, not a Rust-side bundler

The iOS app is a hand-written Swift host (UIScene, `CADisplayLink`, touch and keyboard bridging) over Rune's `embed::LayerHost`. The Rust side is an `ook-ios` staticlib that exposes a small hand-written C ABI. An XcodeGen `project.yml` in `apps/ios` generates the Xcode project, which is gitignored. A build phase runs `cargo build` for `aarch64-apple-ios` or `aarch64-apple-ios-sim`, and Xcode does signing, entitlements, the asset catalog and installing. The macOS app is a plain Rust binary (`apps/macos`) on Rune's own `App`. A `just` recipe assembles and signs its `.app` from a checked-in `Info.plist`, an icon and the binary. Fonts and the RS stylesheet are compiled into the binary with `include_bytes!`, so neither platform has a resource path. Decided in [Decide the iOS host and packaging](https://github.com/dimaportenko/ook/issues/20).

## Considered options

- **`dx` (Dioxus CLI)**: what `ook-reader` used. We no longer use Dioxus, and `dx`'s iOS path was what forced a side-by-side Xcode 26 to work around the missing UIScene support.
- **cargo-mobile2 / xbuild**: they generate a host for winit-style apps. Rune on iOS is an embedding `LayerHost`, not a winit app, so we'd fight the generated host. Device signing and entitlements still end up in Xcode.
- **A `swiftc` script with no Xcode project** (the spike's `ios/build.sh`): good enough for the simulator. It can't do provisioning profiles, the `keychain-access-groups` entitlement or Instruments without re-implementing Xcode by hand, which is what `ook-reader`'s justfile ended up doing with `codesign` and `plutil`.
- **A committed `.xcodeproj`**: works, but its diffs are unreadable. `ook-signing` already uses XcodeGen with the same team.

## Consequences

- The Swift host is ours to keep: frame-loop pausing, system-setting forwarding, text input, document picking and accessibility (`accesskit_ios`) all live in `apps/ios`. Rune is never forked.
- Building iOS needs Xcode 27 and XcodeGen on the machine. `cargo test` for every crate still runs without either.
- Changing the FFI surface means editing the C header and the Swift caller together. It stays small on purpose: lifecycle, input, frame, settings and a few callbacks.
