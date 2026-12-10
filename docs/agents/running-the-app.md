# Running and driving the app

How an agent sees and drives the real app, beyond the headless tests. Headless `ook_ui` tests run the app under Rune's virtual clock on the macOS host: they never touch the pasteboard, a real window, UIKit's run loop or a real screen. Slices 1 and 2 shipped bugs in exactly those places (#32: a near-invisible selection colour; #46: an iOS display link that never ticked and drew at 1×). Check them here before handing a by-hand walk to the human.

Wrap every command below in `timeout`: several of them can wait forever.

## Rune at the pinned rev

Rune's source and its own docs (`AGENTS.md`, `IOS.md`, `CHANGELOG.md`) sit in cargo's git checkout:

```sh
dirname "$(cargo metadata --format-version 1 | jq -r '.packages[] | select(.name == "rune") | .manifest_path')"
# → ~/.cargo/git/checkouts/rune-<hash>/<rev>/crates/rune ; the repo root is two levels up
```

`cargo run -p ook-macos -- --help` lists Rune's tooling flags. Search `CHANGELOG.md` for a flag to learn its script format.

## macOS

- **Run a commit by hand:** `just walk [ref]` builds and runs that commit in the `ook-walk` worktree (see `delegating.md`), opening the fixture as a loose book. Its window shows the commit in the chrome's bar (#89). `just walk [ref] --library [--fresh]` opens the library instead, over the persistent `ook-walk-data` folder beside the main checkout (`--fresh` empties it first); the library's header shows the commit too.
- **Never the real library.** Point every run at a temp or walk folder with `--data-dir DIR`; with no path `ook-macos` opens the library in it. Seed it with `cargo run -p ook-core --example import -- --data-dir DIR fixtures/pg1661.epub …` (the example refuses to run without `--data-dir`).
- **Look:** `cargo run -p ook-macos -- --snap out.png --scene book --settle fixtures/pg1661.epub [--spine 3]` renders headless to a PNG and prints Rune's frame stats (`at-rest frames 0`). The library scenes render the library in `--data-dir`: `--snap out.png --scene library --data-dir DIR` (or `library-empty`).
- **Drive a real window:** `--window-script input.json` replays a `--script` input file (presses, drags, keys, `Command` chords) in a real window on the wall clock, and prints `rune-script-done` or `rune-script-error`. Slice 1's #28–#30 deferred their key, click and drag checks to the human; PR #39 later drove them this way and found the copy path working and the margin-drag gap.
- **Wait for the page before input.** Since Rune `dc94252` the headless host runs idle frames several times faster, so a `--script` step at a fixed `t` can land on the loading screen before the layout worker has laid the page out, and do nothing. Start a script that presses or wheels on the book with `{"t": 0.4, "type": "move", "key": "page-0", "wait_s": 5}`: headless, it waits up to 5 s for the page to mount (a window script ignores `wait_s`).
- **Trackpad and wheel scripts (#146):** `apps/macos/scripts/trackpad-swipe-and-coast.json` is a phased swipe of 60 pt, its lift, then a coast of 40 `momentum` events; pass is one page on. `apps/macos/scripts/wheel-quiet-by-event-time.json` is four plain wheel events of 40 pt, each with its own `time`: the second comes 300 ms later on the script's clock but 20 ms later on the events' own (one roll: no turn), the third 180 ms after that on the events' clock (past the 160 ms quiet: a turn), the fourth 300 ms on the script's clock but 20 ms on the events' (no turn); pass is two pages on. Read by the script's clock instead, it turns three. Headless: `cargo run -p ook-macos -- --scene book --script apps/macos/scripts/<file> --at 3 --tree OUT.json --data-dir "$(mktemp -d)" fixtures/pg1661.epub --spine 3`, then look for `Page 2 of 16` (the swipe) or `Page 3 of 16` (the wheel) in `OUT.json`. In a real window, the same with `--window-script apps/macos/scripts/<file>` in place of `--scene book --script … --at 3 --tree OUT.json`, and read the folio.
- **Clipboard:** after a scripted drag and ⌘C, read it with `pbpaste`.
- **Moving the window from code isn't a title-bar drag.** `AppHandle::set_position` moves the window synchronously, between events; a real drag runs AppKit's drag loop, whose move reports can arrive after the mouse-up. #78 was found by the user's drag, and PR #81's probe could only move the window from code, so its ordering risk stays unchecked. Headless tests move the window with Rune's `Runtime::set_window_origin` (since #114), which covers the `on_screen_layout` wiring but not the drag loop's ordering, so a title-bar drag stays in the user's walk.
- **Ook.app:** `just bundle-macos` builds `target/bundle/Ook.app` (release, no commit stamp), signed with the team F2MP7G7FM5 Apple Development identity and not sandboxed (#105). Run it with `open -n target/bundle/Ook.app [--args <epub>]`: the frame autosave is saved under the bundle id, so `defaults read com.dimaportenko.ook "NSWindow Frame ook-main"` shows it (a bare `cargo run` binary saves under `ook-macos` instead). To move and resize a real window by script: `osascript -e 'tell application "System Events" to tell (first process whose name is "ook-macos") to set position of window 1 to {120, 80}'` (and `set size …`). That moves it from code, not by a title-bar drag.
- **The open panel (Add, #107):** a window script presses Add (`{"type": "click", "key": "library-add"}`) but can't answer the native panel (`a window does not replay FileDialogFiles`). With the panel up, `osascript -e 'tell application "System Events" to tell process "ook-macos"' -e 'set frontmost to true' -e 'keystroke "a" using command down' -e 'keystroke return' -e 'end tell'` picks every enabled file in the folder it shows and presses Open. The panel opens on the user's own folders (Downloads, or the last one picked): point it at a scratch folder before a screenshot (#107 used a throwaway, uncommitted `directory` in `library::add`'s `FileDialogOptions`), and crop out the sidebar, whose Favorites are the user's. A panel on screen is in the user's way: keep such runs few and short.
- **The window script can't replay a resize** (`a window does not replay Resize`), and pointer input in a scripted window does nothing until the first key arrives (#67). Send a key first.

## iOS simulator

- Boot **`Ook iPhone 16 Pro`** (iOS 27.2): `xcrun simctl boot "Ook iPhone 16 Pro"`, then `xcrun simctl bootstatus "Ook iPhone 16 Pro" -b`. The simulators were reinstalled after slice 4, and the stock devices listed from before that fail with "cannot be located on disk"; leave them, and don't delete or erase devices you didn't create. Shut it down when you're done.
- Build with `just check-ios`; the app lands in `target/xcode/Build/Products/Debug-iphonesimulator/Ook.app`.
- `xcrun simctl install booted <app>`, then a plain `xcrun simctl launch booted com.dimaportenko.ook`. `--console-pty` never returns: it hung a run for 15 minutes.
- Screenshot with `xcrun simctl io booted screenshot out.png`.
- **Tap with `idb`** (`idb ui tap --udid <udid> <x> <y>`, `idb ui swipe …`, in points): it sends touches, as a finger does. Under Xcode 27 it looks for SimulatorKit where Xcode 26 kept it, so run each `idb` command with `DEVELOPER_DIR=/Applications/Xcode-26.6.0.app/Contents/Developer` in its environment (per command; never `xcode-select`). If a command failed before that, run `idb kill` first: a tap that failed once may leave a touch behind (PR #100 saw a stray selection after one).
- Rotate with a throwaway, uncommitted `windowScene.requestGeometryUpdate(.iOS(interfaceOrientations: .landscapeRight))`: `simctl` has no rotate command and `osascript` can't send keystrokes here.
- Leave Simulator's preferences alone (`defaults write com.apple.iphonesimulator …`): a run that edited them had to restore from a backup.
- **The simulator is not the device.** Rune's simulator builds fall back to timer ticks when the display link stays silent, so a link that never fires still draws there. Anything touching the iOS host (Swift, `ook-ios`, display link, scale, safe areas) gets a by-hand device check in its PR's by-hand list.

## iPhone (device)

- **Build** a Debug build (it shows the commit stamp and reads the `.dev` data folder):
  ```sh
  xcodegen generate --spec apps/ios/project.yml
  xcodebuild build -quiet -project apps/ios/Ook.xcodeproj -scheme Ook -configuration Debug -destination id=<udid> \
    -derivedDataPath target/xcode-dev -allowProvisioningUpdates DEVELOPMENT_TEAM=F2MP7G7FM5
  ```
  The app lands in `target/xcode-dev/Build/Products/Debug-iphoneos/Ook.app`. Install it with `xcrun devicectl device install app --device <udid> <app>` (over the old one; never uninstall), and run it with `timeout 12 xcrun devicectl device process launch --device <udid> --terminate-existing --console com.dimaportenko.ook`: it streams `eprintln!` output until the timeout.
- **Environment variables** reach the app through `devicectl`'s `DEVICECTL_CHILD_` prefix: `DEVICECTL_CHILD_OOK_PROBE=… xcrun devicectl device process launch …` sets `OOK_PROBE`.
- **Tap without a finger:** `idb` lists simulators only and `devicectl` has no tap, so the device takes taps, drags and memory warnings from the committed tap probe (`apps/ios/Ook/TapProbe.swift`, in Debug builds): `DEVICECTL_CHILD_OOK_PROBE="t@1500,101,237"` taps the first cover 1.5 s after launch. Its plan format and the screen's coordinates are in `measuring-on-device.md`, step 2. They aren't a finger: they skip UIKit's gesture handling.
- **Screenshots:** `xcrun devicectl device capture screenshot --device <udid> --destination out.png` takes the whole screen, status bar included. Never commit or upload one showing the user's own books.
- Temporary `[DEBUG]`-tagged `eprintln!`s are the quickest trace; remove them before committing.
- **Device numbers** (frames at rest, frames stopping, launch, power) are an agent's job, not the user's: see `measuring-on-device.md`.

## Long runs

A cold `just check-ios` takes ~9 min and a cold workspace build several more. Each worktree's `target/` grows to 3–27 GB: remove your worktree when you're done (see `delegating.md`). A laptop restart kills background runs, so after one, rerun in the foreground and read the result rather than waiting on a background notification.
