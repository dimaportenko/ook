# Measuring on the iPhone

How an agent takes a slice's device numbers (frames at rest, frames stopping, launch, background, power) on the plugged-in iPhone, without the user. Slices 2 and 3 did it this way (PRs #83, #88) after the user skipped Instruments in their walk. The method and the frame definition are in `docs/measurements.md` ("Slice 2", **Method**); copy them, and record any change to them in the new section.

Wrap every command in `timeout`. The device basics (build, install, launch) are in `running-the-app.md`.

## Steps

1. **Find the device:** `xcrun devicectl list devices`. It must be unlocked, trusted and on USB. Note the model, iOS version, and whether it's charging (a charging phone reads 0 %/hr, so record impact scores only).
2. **Build the probe** in a throwaway worktree: Release, with temporary probe code that does nothing unless its environment variable is set. Make it a **dev build**, so it reads the `.dev` data folder and never the user's real library (ADR-0006): add `OOK_DEV_BUILD=1` to the `env -i` list in the worktree's `apps/ios/build-rust.sh` (throwaway, like the probe code; `env -i` drops anything set outside). The launch stamp `ook: <commit>` on the console confirms it. The probe from #83 is the template, with one change since #107 (the app opens on the library and compiles no book in):
   - `OOK_OPEN` opens the library's first book at launch, in place of #83's `OOK_SPINE`: in `setup`, after the waker is kept, open what a press on the first cover opens (`library::open_book(s, s.library_books()[0].id, …)` takes a `Tx`, so call the same `Book::open` with that book's managed copy). A synthetic tap on the first cover works too: on a 390×844 pt phone in portrait it's at about (101, 235) pt; check with a screenshot that the book opened.
   - `OOK_PROBE` fires synthetic one-finger taps (a `UITouch` subclass reporting point, phase and timestamp) straight into RuneView's `touchesBegan`/`touchesEnded`, held 80 ms, each marked with a Points of Interest signpost.
   - Tap in the margins: a synthetic tap on text leaves a selection a real tap doesn't.
   **Put a book on the phone** before recording. The library starts empty and Add needs a finger, so seed it on the Mac and copy it into the container's dev folder (checked on the iPhone 13 Pro in #107's review round: the copy lands where the Debug app reads):
   ```sh
   SEED=$(mktemp -d)/seed
   cargo run -p ook-core --example import -- --data-dir "$SEED" fixtures/pg1661.epub
   timeout 120 xcrun devicectl device copy to --device <id> \
     --domain-type appDataContainer --domain-identifier com.dimaportenko.ook \
     --source "$SEED" --destination "Library/Application Support/com.dimaportenko.ook.dev"
   ```
   The folder's contents land in `com.dimaportenko.ook.dev/` (`library.sqlite3`, `books/<uuid>.epub`, its cover). Rows hold bare names, so the moved folder opens as is. Never copy into `com.dimaportenko.ook/` (no `.dev`): that's the user's real library, which a Release build reads. Check with `xcrun devicectl device info files … | grep "Application Support"`. Copy before launching, or with Ook not running: the app holds the database open.
3. **Record** with `xcrun xctrace record --device <id> --template '<name>' --launch -- <app>` (App Launch, Animation Hitches plus Points of Interest, Power Profiler), and read the numbers back with `xctrace export`. Launch numbers come from a clean build, not the probe build.
4. **Screenshots and state** without a finger: `xcrun devicectl device capture screenshot`; background the app by launching another one with `devicectl` (Ook keeps its pid, so it resumed).
5. **Put the phone back:** install a clean `main` Release build over the probe build, check the app's container for files the probe left (`xcrun devicectl device info files --domain-type appDataContainer --domain-identifier com.dimaportenko.ook`) and remove them, and leave Ook not running. **Keep the seeded library** in `com.dimaportenko.ook.dev/`: only dev builds read that folder, the Release build left on the phone reads the real one, and the next measuring round reuses the seed. Say in the measurements section that it's there. **Never use `devicectl device copy to --remove-existing-content true` on the app's container to clear it** (see Traps).

Done when every row of the walk's measurement list has three runs (or says why not), the numbers sit in `docs/measurements.md` with device, build commit and Rune pin, and the phone runs clean `main` (the seeded dev library may stay).

## Traps

- **Install over, never uninstall.** Uninstalling can drop the phone's trust in the developer profile, and only the user can restore it, on the phone, in Settings.
- **Timer slack merges taps.** `asyncAfter`'s leeway fired two taps 2 s apart together, which made a drag selection (#88). Fire each tap from a `.strict` dispatch timer.
- **Long traces drop signposts.** In a 2-minute trace only the last ~45 s of probe signposts survived. Keep traces short, or anchor the earlier tap times on the schedule, as #88 did.
- **Synthetic taps skip UIKit's gesture handling.** Say so beside any number that depends on a real finger.
- **A `devicectl` screenshot wakes the main thread** for 10–20 ms. Keep it outside the rest windows.
- **`devicectl device copy to --remove-existing-content true` wipes far more than its destination.** In #107's review round it was pointed at `Library/Application Support/com.dimaportenko.ook.dev` with an empty source folder. It failed with `Failed to retrieve the file node … (error 7000)` after emptying the whole app container: a sibling folder in Application Support, `Documents/` and `Library/Caches` all went. Had the user's real library (`com.dimaportenko.ook/`) been there, it would have gone too. `devicectl` has no safe delete. To change a seeded library, copy over it without that flag, or have a probe build remove the folder itself.
- **Rotation:** untried. `xcrun devicectl device orientation set` exists "for devices that support it"; until it's shown to work on the iPhone, rotation stays in the user's walk.
