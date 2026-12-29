# Running and driving the app

How an agent sees and drives the real app, beyond the headless tests. Headless `ook_ui` tests run the app under Rune's virtual clock on the macOS host: they never touch the pasteboard, a real window, UIKit's run loop or a real screen. Slices 1 and 2 shipped bugs in exactly those places (#32: a near-invisible selection colour; #46: an iOS display link that never ticked and drew at 1×). Check them here before handing a by-hand walk to the human.

Wrap every command below in `timeout`: several of them can wait forever.

## Rune at the pinned rev

Rune's source and its own docs (`AGENTS.md`, `IOS.md`, `CHANGELOG.md`) sit in cargo's git checkout:

```sh
dirname "$(cargo metadata --format-version 1 | jq -r '.packages[] | select(.name == "rune") | .manifest_path')"
# → ~/.cargo/git/checkouts/rune-<hash>/<rev>/crates/rune ; the repo root is two levels up
```

`cargo run -p ook-macos --features devtools -- --help` lists Rune's tooling flags. Every flag below (`--snap`, `--tree`, `--script`, `--window-script`) needs `--features devtools` and a debug build: since #307 the apps' normal builds don't link Rune's `devtools` or `cpu-boot` (~1.1 MiB), and without them `ook-macos` says `unknown flag --snap`. The headless tests get both from `ook-ui`'s dev-dependencies. Search `CHANGELOG.md` for a flag to learn its script format.

## macOS

- **Run a commit by hand:** `just walk [ref]` builds and runs that commit in the `ook-walk` worktree (see `delegating.md`), opening the fixture as a loose book. Its window shows the commit in the chrome's bar (#89). `just walk [ref] --library [--fresh]` opens the library instead, over the persistent `ook-walk-data` folder beside the main checkout (`--fresh` empties it first); the library's header shows the commit too.
- **Never the real library.** Point every run at a temp or walk folder with `--data-dir DIR`; with no path `ook-macos` opens the library in it. Seed it with `cargo run -p ook-core --example import -- --data-dir DIR fixtures/pg1661.epub …` (the example refuses to run without `--data-dir`).
- **Slice 13's agent-owned Mac window (the user's decision, on #318).** Headless `--snap` draws on Rune's CPU painter, so it can't show the GPU's backdrop blur. For slice 13's glass (and only that work), an agent may open **short runs of its own dev-build window**, with these limits:
  - **The build and the data:** `cargo run -p ook-macos --features devtools -- --data-dir "$DIR" [--window-script FILE] fixtures/<book>.epub`, with `DIR="$(mktemp -d)"` seeded from `fixtures/` by the import example (`cargo run -p ook-core --example import -- --data-dir "$DIR" fixtures/pg1661.epub …`). **Never `../ook-walk-data`**, never the user's library or `~/Library/Application Support/com.dimaportenko.ook*`. Never `Ook.app`, `just bundle-macos`'s output or `open -n`.
  - **Never press Add** (or run a script that clicks `library-add`): it opens a native file panel.
  - **Don't open Settings › AI or the chat panel in your own window.** A real dev window uses `Credentials::system()`, the login keychain (ADR-0007), and those screens query it. Take them from the simulator with a made-up key (below), or leave them to the walk. Never a chat send, never a real key.
  - **Short:** one scenario per run, at most 60 s, the window closed at the end (the killer below, or ⌘Q by script).
  - **Capture only your own window.** Build first, run the binary itself (not `cargo run`, so `$!` is the app's own PID), and look up the window ID for that PID only. Never search by process name (`pgrep`): it could find the user's own window.
    ```sh
    cargo build -p ook-macos --features devtools
    target/debug/ook-macos --data-dir "$DIR" [--window-script FILE] fixtures/<book>.epub &
    PID=$!                   # the app's own PID (under `timeout 60 … &`, `$!` would be timeout's)
    ( sleep 60; kill "$PID" 2>/dev/null ) &   # the 60 s limit
    sleep 10                 # wait for the window to appear
    WID=$(osascript -l JavaScript -e 'ObjC.import("CoreGraphics"); function run(a){var p=parseInt(a[0]);return ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly,0))).filter(w=>w.kCGWindowOwnerPID===p&&w.kCGWindowLayer===0).map(w=>w.kCGWindowNumber).join("\n")}' "$PID" | head -1)
    screencapture -l "$WID" -o out.png
    kill "$PID"              # close the window
    ```
    (`-o` leaves out the window's shadow.) Check that `out.png` shows only the app before committing it. Public-domain fixtures only on screen; never commit or upload a screenshot that shows one of the user's own books.
  - **`screencapture -l` needs Screen Recording permission for the terminal.** If the capture is blank or fails, stop and tell the coordinator. Never change system permissions.
  - Leave the window's autosaved frame and every `defaults` key alone (a bare `cargo run` saves under `ook-macos`).
  The simulator's screenshots are interim evidence too. Neither replaces the device check (`CODING_STANDARDS.md`, hosts) nor the user's walk.
- **Look:** `cargo run -p ook-macos --features devtools -- --snap out.png --scene book --settle fixtures/pg1661.epub [--spine 3]` renders headless to a PNG and prints Rune's frame stats (`at-rest frames 0`). `--scene book-scrubber` (`-sepia`, `-night`) shows the scrubber over the page (#362), `--scene book-scrubber-drag` (same suffixes) with its preview bubble (#364). The library scenes render the library in `--data-dir`: `cargo run -p ook-macos --features devtools -- --snap out.png --scene library --data-dir DIR` (or `library-empty`).
- **The Settings screen (#206):** `cargo run -p ook-macos --features devtools -- --snap out.png --scene settings --settle --data-dir DIR --size 900x700` (wide: sidebar and the Reader theme) or `--size 390x844` (narrow: the list of sections); `--scene settings-reader-theme`, `--scene settings-ai` and `--scene settings-acknowledgements` open a section (`settings-ai` shows *Not set*: a headless run gets Rune's memory store, never the keychain, ADR-0007; its prompt template is the one in `--data-dir`'s library). The third-party notices it shows are `crates/ook-ui/NOTICES.txt`, regenerated by `just notices` (needs `cargo install cargo-about --locked --features cli --version 0.9.3` and the network) whenever `Cargo.lock`, a bundled font or a hyphenation language changes; `crates/ook-ui/tests/app/notices.rs` is the fast guard that fails until you do.
- **The reading settings panel's This book group (#249):** `cargo run -p ook-macos --features devtools -- --snap out.png --scene library-book-panel --settle --data-dir DIR --size 900x1000` opens `--data-dir`'s first book on its first page with the panel open (`library-book-panel-night` under Night, in memory). The `book-panel` scene opens a loose book, which has no This book group.
- **The chat panel (#266):** no `--snap` scene, since a reply needs the scripted provider (`ook-ai`'s `testing`), which the apps never link. Its PNGs come from one ignored headless test, every state wide (800×600 at 2×) and narrow (390×844 at 3×) in each theme (#325): empty, missing key, unavailable store, Thinking, streaming, stopped, failed, settled, the long Markdown reply (`openai/markdown.sse`) and the model picker open, then the long reply at Sans 150 % / 180 %: `OOK_CHAT_SNAPS=DIR cargo test -p ook-ui --test app -- --ignored --exact chat::snap_chat_panel`. It replays recorded replies, sends nothing, and draws on the CPU, whose blur isn't the GPU's: the picker's listbox's blur is the simulator's to show. A real reply is only ever the user's (`just walk <PR> --library` with their own key in Settings › AI). An agent never sends one, and the unsigned simulator build's chat says *Secret store unavailable* (see "The chat in the simulator" below).
- **The bullets "Drive a real window", "Ook.app" and "The open panel" below are for the user, or for slice 13's own-window exception above, and nothing else** (`delegating.md`, "Real windows and file panels"). Otherwise an agent doesn't open a real window of the app or a native file panel.
- **Drive a real window:** `--window-script input.json` replays a `--script` input file (presses, drags, keys, `Command` chords) in a real window on the wall clock, and prints `rune-script-done` or `rune-script-error`. Slice 1's #28–#30 deferred their key, click and drag checks to the human; PR #39 later drove them this way and found the copy path working and the margin-drag gap.
- **Wait for the page before input.** Since Rune `dc94252` the headless host runs idle frames several times faster, so a `--script` step at a fixed `t` can land on the loading screen before the layout worker has laid the page out, and do nothing. Start a script that presses or wheels on the book with `{"t": 0.4, "type": "move", "key": "page-0", "wait_s": 5}`: headless, it waits up to 5 s for the page to mount (a window script ignores `wait_s`).
- **Trackpad and wheel scripts (#146):** `apps/macos/scripts/trackpad-swipe-and-coast.json` is a phased swipe of 60 pt, its lift, then a coast of 40 `momentum` events; pass is one page on. `apps/macos/scripts/wheel-quiet-by-event-time.json` is four plain wheel events of 40 pt, each with its own `time`: the second comes 300 ms later on the script's clock but 20 ms later on the events' own (one roll: no turn), the third 180 ms after that on the events' clock (past the 160 ms quiet: a turn), the fourth 300 ms on the script's clock but 20 ms on the events' (no turn); pass is two pages on. Read by the script's clock instead, it turns three. Headless: `cargo run -p ook-macos --features devtools -- --scene book --script apps/macos/scripts/<file> --at 3 --tree OUT.json --data-dir "$(mktemp -d)" fixtures/pg1661.epub --spine 3`, then look for `Page 2 of 16` (the swipe) or `Page 3 of 16` (the wheel) in `OUT.json`. In a real window, the same with `--window-script apps/macos/scripts/<file>` in place of `--scene book --script … --at 3 --tree OUT.json`, and read the folio.
- **Clipboard:** after a scripted drag and ⌘C, read it with `pbpaste`.
- **Moving the window from code isn't a title-bar drag.** `AppHandle::set_position` moves the window synchronously, between events; a real drag runs AppKit's drag loop, whose move reports can arrive after the mouse-up. #78 was found by the user's drag, and PR #81's probe could only move the window from code, so its ordering risk stays unchecked. Headless tests move the window with Rune's `Runtime::set_window_origin` (since #114), which covers the `on_screen_layout` wiring but not the drag loop's ordering, so a title-bar drag stays in the user's walk.
- **Ook.app:** `just bundle-macos` builds `target/bundle/Ook.app` (the `dist` profile, stripped, no commit stamp; see "Shipped builds" below), signed with the team F2MP7G7FM5 Apple Development identity and not sandboxed (#105). Run it with `open -n target/bundle/Ook.app [--args <epub>]`: the frame autosave is saved under the bundle id, so `defaults read com.dimaportenko.ook "NSWindow Frame ook-main"` shows it (a bare `cargo run` binary saves under `ook-macos` instead). To move and resize a real window by script: `osascript -e 'tell application "System Events" to tell (first process whose name is "ook-macos") to set position of window 1 to {120, 80}'` (and `set size …`). That moves it from code, not by a title-bar drag.
- **The open panel (Add, #107).** Not under slice 13's exception: a window script presses Add (`{"type": "click", "key": "library-add"}`) but can't answer the native panel (`a window does not replay FileDialogFiles`). With the panel up, `osascript -e 'tell application "System Events" to tell process "ook-macos"' -e 'set frontmost to true' -e 'keystroke "a" using command down' -e 'keystroke return' -e 'end tell'` picks every enabled file in the folder it shows and presses Open. The panel opens on the user's own folders (Downloads, or the last one picked): point it at a scratch folder before a screenshot (#107 used a throwaway, uncommitted `directory` in `library::add`'s `FileDialogOptions`), and crop out the sidebar, whose Favorites are the user's. A panel on screen is in the user's way: keep such runs few and short.
- **The window script can't replay a resize** (`a window does not replay Resize`), and pointer input in a scripted window does nothing until the first key arrives (#67). Send a key first.

## Shipped builds and their crash reports

`just bundle-macos` and the Xcode **Release** configuration build cargo's `dist` profile (`Cargo.toml`: fat LTO, one codegen unit) and strip the binary. A clean one takes ~6 min on an M1 Pro, and **a one-crate edit rebuilds in 4–5 min**, so `just perf`, `just corpus` and `just walk` stay on `release` (`just perf dist` and `just corpus dist` run the shipped profile).

**Regenerate an existing Xcode project** (`xcodegen generate --spec apps/ios/project.yml`) before a Release build: an old `Ook.xcodeproj` carries its own copy of the old build script and settings, and would still ship an unstripped `release` build with no dSYM, without saying so.

**Symbols:** `just bundle-macos` and an Xcode Release build for a device zip their dSYM to `ook-dsyms/<platform>/<date>-<commit>-<uuid>.zip` (~60 MB each; `macos`, `ios-iphoneos`) **beside the main checkout**, also when a worktree built it, and print the path (`scripts/save-dsym.sh`). A simulator build's isn't kept. The newest 10 per platform stay, and `cargo clean` and `just tidy` don't touch the folder. **Copy out the dSYM of an installed build that 10 newer ones would push out**, or its crash reports can't be read. Without it a report has only addresses; a panic message still names its file and line.

**Reading a crash report** (`~/Library/Logs/DiagnosticReports/*.ips`, or the phone's `systemCrashLogs`, see `measuring-on-device.md`): each entry in `usedImages` has a `uuid` and a load address (`base`). Unzip the file whose name ends in that UUID into a new folder, then give `atos` the addresses (`base` + a frame's `imageOffset`, **minus 4 for every frame but the innermost**: those are return addresses, and after a call that never returns, one points into the next function):

```sh
ditto -x -k <file>.zip <folder>
xcrun atos -i -arch arm64 -o <folder>/Contents/Resources/DWARF/* -l <base> <address>…
```

## iOS simulator

- Boot **`Ook iPhone 16 Pro`** (iOS 27.2): `xcrun simctl boot "Ook iPhone 16 Pro"`, then `xcrun simctl bootstatus "Ook iPhone 16 Pro" -b`. The simulators were reinstalled after slice 4, and the stock devices listed from before that fail with "cannot be located on disk"; leave them, and don't delete or erase devices you didn't create. Shut it down when you're done.
- Build with `just check-ios`; the app lands in `target/xcode/Build/Products/Debug-iphonesimulator/Ook.app`.
- **The chat in the simulator (#269, #284):** the unsigned `just check-ios` build has no keychain, so its chat shows only *Secret store unavailable*, in place of the conversation and the composer (the spec's behaviour, not a bug). For any chat check there (the panel, the composer above the keyboard, the swipe, the a11y tree), build the signed Debug simulator app with `just sim-signed` (it lands in `target/xcode-signed/Build/Products/Debug-iphonesimulator/Ook.app`). The keychain works in a signed simulator build (#244's simulator keychain round trip, `docs/measurements.md`). In the simulator's Settings › AI, save a made-up key such as `sk-test`. The chat then shows the composer. **Never press Send** (or Ask AI with a passage) there: with a made-up key it goes to the real provider and fails, and with a real key it's a real request, which is only ever the user's. The panel's states (empty, typing, the note after Forget) need no send. Forget the key when you're done.
- `xcrun simctl install booted <app>`, then a plain `xcrun simctl launch booted com.dimaportenko.ook`. `--console-pty` never returns: it hung a run for 15 minutes.
- Screenshot with `xcrun simctl io booted screenshot out.png`.
- **Tap with `idb`** (`idb ui tap --udid <udid> <x> <y>`, `idb ui swipe …`, in points): it sends touches, as a finger does. Under Xcode 27 it looks for SimulatorKit where Xcode 26 kept it, so run each `idb` command with `DEVELOPER_DIR=/Applications/Xcode-26.6.0.app/Contents/Developer` in its environment (per command; never `xcode-select`). The companion keeps the Xcode it started under: after Xcode 27.3 (#271) an `idb` started without it saw the booted simulator as *Shutdown*, and taps failed for want of SimulatorKit until `idb kill`, then every `idb` command with that `DEVELOPER_DIR`. `idb ui describe-all` (the accessibility tree, UIKit's edit menu included) works either way. Since Rune `f45386f` (#440) it lists a labelled area (the page, the chat, a panel) without what's inside, which is there for VoiceOver: read those with `idb ui describe-point <x> <y>`. If a command failed before that, run `idb kill` first: a tap that failed once may leave a touch behind (PR #100 saw a stray selection after one).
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
