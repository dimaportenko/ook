# Measuring on the iPhone

How an agent takes a slice's device numbers (frames at rest, frames stopping, launch, background, power) on the plugged-in iPhone, without the user. Slices 2 and 3 did it this way (PRs #83, #88) after the user skipped Instruments in their walk. The method and the frame definition are in `docs/measurements.md` ("Slice 2", **Method**); copy them, and record any change to them in the new section.

Wrap every command in `timeout`. The device basics (build, install, launch) are in `running-the-app.md`.

## Steps

1. **Find the device:** `xcrun devicectl list devices`. It must be unlocked, trusted and on USB. Note the model, iOS version, and whether it's charging (a charging phone reads 0 %/hr, so record impact scores only).
2. **Build the probe** in your worktree. Two halves:
   - **Taps: the committed tap probe** (`apps/ios/Ook/TapProbe.swift`). It compiles into Debug builds, and into a Release build only with the `OOK_PROBE` compilation condition; a plain Release build has none of it. It does nothing unless `OOK_PROBE` holds a plan: `;`-separated steps `<op>@<ms>[,args]`, timed from the view's load, in points. `t@ms,x,y` taps (held 80 ms), `d@ms,x1,y1,x2,y2,dur` drags a finger over `dur` ms (a scroll), `w@ms` posts a memory warning, `m@ms` logs the app's memory footprint. Each step fires from a `.strict` timer, is marked with a Points of Interest signpost, and logs `ook-probe: <ms> <step> footprint <MB>` to stderr. The touches go straight into RuneView, so they skip UIKit's gesture handling (see Traps).
   - **Timings and seeding: a throwaway Rust probe**, uncommitted, that does nothing unless its environment variables are set: `eprintln!("[PROBE] …")` around the code under test, and a data folder per run. #111's probe, for the template: in `ook-ios`'s `app()`, `OOK_PROBE_DIR=<name>` opens the library in `com.dimaportenko.ook.dev/probe/<name>` (seeded from the Mac, below), and `OOK_PROBE_CLEAN` removes `com.dimaportenko.ook.dev/probe` and exits (step 5); in `library::add`, `OOK_PROBE_IMPORT=<folder under HOME>` imports that folder's EPUBs as if picked, so a tap on Add runs a batch without the Files picker. Separate folders keep runs apart and keep the user's own books in `.dev` off screen.
   - **Make it a dev build**, so it reads the `.dev` data folder and never the user's real library (ADR-0006): add `OOK_DEV_BUILD=1` to the `env -i` list in the worktree's `apps/ios/build-rust.sh` (throwaway, like the Rust probe; `env -i` drops anything set outside). The launch stamp `ook: <commit>` on the console confirms it.
   - **Build** (Release for numbers; Debug carries the tap probe without the flag):
     ```sh
     xcodegen generate --spec apps/ios/project.yml
     xcodebuild build -quiet -project apps/ios/Ook.xcodeproj -scheme Ook -configuration Release \
       -destination id=<udid> -derivedDataPath target/xcode-probe -allowProvisioningUpdates \
       DEVELOPMENT_TEAM=F2MP7G7FM5 SWIFT_ACTIVE_COMPILATION_CONDITIONS=OOK_PROBE
     ```
     The app lands in `target/xcode-probe/Build/Products/Release-iphoneos/Ook.app` (`Debug-iphoneos` for `-configuration Debug`, without the last line). Install it with `xcrun devicectl device install app --device <udid> <app>`.
   - **Run it** with `devicectl`, which passes the environment through a `DEVICECTL_CHILD_` prefix, and `--console` streams stderr until the timeout:
     ```sh
     DEVICECTL_CHILD_OOK_PROBE_DIR=n20 DEVICECTL_CHILD_OOK_PROBE="t@1500,101,237;m@5000" \
       timeout 12 xcrun devicectl device process launch --device <udid> --terminate-existing --console com.dimaportenko.ook
     ```
     Under `xctrace record --launch` pass `--env OOK_PROBE=…` instead (no prefix); `xctrace` refuses an empty value. Its traces don't keep the app's stderr, so take `[PROBE]` timings from `--console` runs.
   - **Where things are** on a 390×844 pt iPhone in portrait: Add (44, 69), Edit and Done (352, 69), the first cover (101, 237), the second (289, 237), the first cover's delete badge in edit mode (166, 130), the dialog's Cancel (243, 470), and in a book the centre of the top margin (195, 70), the right edge (375, 422) and Close (17, 54). Check with a screenshot after any layout change.
   **Seed the libraries on the Mac** and copy them in before launching, or with Ook not running (the app holds the database open):
   ```sh
   SEED=$(mktemp -d)/probe
   cargo run -p ook-core --example import -- --data-dir "$SEED/n20" <19 corpus EPUBs>
   sleep 1.2; cargo run -p ook-core --example import -- --data-dir "$SEED/n20" fixtures/pg1661.epub  # newest, so first
   sqlite3 "$SEED/n20/library.sqlite3" 'pragma wal_checkpoint(TRUNCATE)'; rm -f "$SEED"/*/library.sqlite3-{wal,shm}
   timeout 300 xcrun devicectl device copy to --device <udid> \
     --domain-type appDataContainer --domain-identifier com.dimaportenko.ook \
     --source "$SEED" --destination "Library/Application Support/com.dimaportenko.ook.dev/probe"
   ```
   The folder's contents land in the destination (`n20/library.sqlite3`, `n20/books/<uuid>.epub` and covers). Rows hold bare names, so a moved folder opens as is. Copies of one EPUB under different file names import as separate books, for a grid of any size. Never copy into `com.dimaportenko.ook/` (no `.dev`): that's the user's real library, which a Release build without `OOK_DEV_BUILD` reads. Check with `xcrun devicectl device info files … | grep "Application Support"`. A plain dev probe build (no `OOK_PROBE_DIR`) opens `com.dimaportenko.ook.dev/` itself, which keeps the seed from #124 (`fixtures/pg1661.epub`) and may hold books of the user's own: don't screenshot those, and don't commit or upload them.
3. **Record** with `xcrun xctrace record --device <udid> --template '<name>' --no-prompt --time-limit 60s --output run.trace --env OOK_PROBE=… --launch -- <path to Ook.app>` (App Launch; Animation Hitches with `--instrument 'Points of Interest'`; Power Profiler), and read the numbers back with `xctrace export --toc`, then `--xpath '/trace-toc/run[@number="1"]/data/table[@schema="…"]'` for `metal-command-buffer-frame-assignment` (frames, with a `pid` column), `PointsOfInterestEvents` (the probe's steps), `runloop-events` (main-thread passes), `life-cycle-period` (launch phases, background) and `ProcessCPUUsage`. Rows compress repeats as `id`/`ref` pairs, so resolve each `ref` to the element with that `id`. Launch numbers come from a build whose probe stays inert.
4. **Screenshots and state** without a finger: `xcrun devicectl device capture screenshot --device <udid> --destination out.png` takes the whole screen at 1170×2532 px, status bar included, not the app only. After an app switch the status bar shows "◀ <other app>" down to about 37 pt, so compare before/after shots below 110 pt (`devicectl` screenshots come out as PNGs a few levels apart where art is redrawn: #111 saw at most 3 per channel). Background the app by launching another one with `devicectl` (Ook keeps its pid, so it resumed), and bring it back with a plain `devicectl device process launch … com.dimaportenko.ook`.
5. **Put the phone back:**
   - Remove the probe's libraries: a launch of the probe build with `DEVICECTL_CHILD_OOK_PROBE_CLEAN=1` removes `com.dimaportenko.ook.dev/probe` and exits.
   - Install a clean `main` Release build over the probe build (build it from a detached `origin/main`, whose `build-rust.sh` has no `OOK_DEV_BUILD`).
   - Check the app's container (`xcrun devicectl device info files --domain-type appDataContainer --domain-identifier com.dimaportenko.ook`): nothing of the probe's left, and no `com.dimaportenko.ook/` folder written by you. A dev or probe build never touches that folder; the user's walk starts on it.
   - Leave Ook not running. **Keep the seeded library** in `com.dimaportenko.ook.dev/`: only dev builds read that folder, and the next measuring round reuses the seed. Say in the measurements section that it's there.
   - **Never use `devicectl device copy to --remove-existing-content true` on the app's container to clear it** (see Traps).

Done when every row of the walk's measurement list has three runs (or says why not), the numbers sit in `docs/measurements.md` with device, build commit and Rune pin, and the phone runs clean `main` (the seeded dev library may stay).

## Traps

- **Install over, never uninstall.** Uninstalling can drop the phone's trust in the developer profile, and only the user can restore it, on the phone, in Settings.
- **Timer slack merges taps.** `asyncAfter`'s leeway fired two taps 2 s apart together, which made a drag selection (#88). Fire each tap from a `.strict` dispatch timer.
- **Long traces drop signposts.** In a 2-minute trace only the last ~45 s of probe signposts survived. Keep traces short, or anchor the earlier tap times on the schedule, as #88 did.
- **Synthetic taps skip UIKit's gesture handling.** Say so beside any number that depends on a real finger.
- **A `devicectl` screenshot wakes the main thread** for 10–20 ms. Keep it outside the rest windows.
- **`devicectl device copy to --remove-existing-content true` wipes far more than its destination.** In #107's review round it was pointed at `Library/Application Support/com.dimaportenko.ook.dev` with an empty source folder. It failed with `Failed to retrieve the file node … (error 7000)` after emptying the whole app container: a sibling folder in Application Support, `Documents/` and `Library/Caches` all went. Had the user's real library (`com.dimaportenko.ook/`) been there, it would have gone too. `devicectl` has no safe delete. To change a seeded library, copy over it without that flag, or have a probe build remove the folder itself.
- **`xctrace record` says "Timed out waiting for device to boot"** on an unlocked phone, often after a few `devicectl` runs. Run `xcrun devicectl device info lockState --device <udid>` and `xcrun xctrace list devices` just before each recording: in #111 that cleared it every time.
- **The launch frame doesn't present in its command buffer.** Rune presents the first frame with the layer's transaction (`presentsWithTransaction`, `rune-gpu`'s Metal `submit.rs`), so its buffer reads `has-present 0`. An empty library draws only that frame at launch: count it, or the trace seems to show no frame at all.
- **Positions carry over between runs.** A seeded book opens where the last run left it, so taps count from there, and a run of 130 turns per launch reached pg1661's last page after about 485 turns: later turns saved nothing. Use a fresh copy of the book, or another seeded library, for each long run.
- **A probe timer is a main-thread wakeup.** Don't schedule `m@` (or any step) inside a rest window.
- **Rotation:** untried. `xcrun devicectl device orientation set` exists "for devices that support it"; until it's shown to work on the iPhone, rotation stays in the user's walk.
