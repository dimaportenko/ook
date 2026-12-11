# Measuring on the iPhone

How an agent takes a slice's device numbers (frames at rest, frames stopping, launch, background, power) on the plugged-in iPhone, without the user. Slices 2 and 3 did it this way (PRs #83, #88) after the user skipped Instruments in their walk. The method and the frame definition are in `docs/measurements.md` ("Slice 2", **Method**); copy them, and record any change to them in the new section.

Wrap every command in `timeout`. The device basics (build, install, launch) are in `running-the-app.md`.

## Steps

1. **Find the device:** `xcrun devicectl list devices`. It must be unlocked, trusted and on USB. Note the model, iOS version, and whether it's charging (a charging phone reads 0 %/hr, so record impact scores only).
2. **Build the probe** in your worktree:
   - **Taps:** the committed tap probe (`apps/ios/Ook/TapProbe.swift`). It compiles into Debug builds, and into a Release build only with the `OOK_PROBE` compilation condition; a plain Release build has none of it. It does nothing unless `OOK_PROBE` holds a plan: `;`-separated steps `<op>@<ms>[,args]`, timed from the view's load, in points. `t@ms,x,y` taps (held 80 ms), `d@ms,x1,y1,x2,y2,dur` drags a finger over `dur` ms (a scroll), `w@ms` posts a memory warning, `m@ms` logs the app's memory footprint. Each step fires from a `.strict` timer, is marked with a Points of Interest signpost, and logs `ook-probe: <ms> <step> footprint <MB>` to stderr. The touches go straight into RuneView, so they skip UIKit's gesture handling (see Traps).
   - **Timings and seeding:** the Rust probe, checked in as `docs/agents/probe-rust.patch` and applied with `git apply docs/agents/probe-rust.patch` in the measuring worktree only (never commit the result; a plain build has none of it). It does nothing unless its environment variables are set, and prints `[PROBE] …` lines around the code under test (`save_us`, `decode_ms`, `stage_ms`, art landing, the import's start and end). In `ook-ios`'s `app()`, `OOK_PROBE_DIR=<name>` opens the library in `com.dimaportenko.ook.dev/probe/<name>` (seeded from the Mac, below), and `OOK_PROBE_CLEAN` removes `com.dimaportenko.ook.dev/probe` and exits (step 5); in `library::add`, `OOK_PROBE_IMPORT=<folder under HOME>` imports that folder's EPUBs as if picked, so a tap on Add runs a batch without the Files picker. Add timers of your own beside these for new rows. Separate folders keep runs apart and keep the user's own books in `.dev` off screen.
   - **Dev build:** the patch also adds `OOK_DEV_BUILD=1` to the `env -i` list in `apps/ios/build-rust.sh`, so the build reads the `.dev` data folder and never the user's real library (ADR-0006; `env -i` drops anything set outside). The launch stamp `ook: <commit>` on the console confirms it.
   - **Build:** Release for numbers; Debug carries the tap probe without the flag:
     ```sh
     xcodegen generate --spec apps/ios/project.yml
     xcodebuild build -quiet -project apps/ios/Ook.xcodeproj -scheme Ook -configuration Release \
       -destination id=<udid> -derivedDataPath target/xcode-probe -allowProvisioningUpdates \
       DEVELOPMENT_TEAM=F2MP7G7FM5 SWIFT_ACTIVE_COMPILATION_CONDITIONS=OOK_PROBE
     ```
     The app lands in `target/xcode-probe/Build/Products/Release-iphoneos/Ook.app` (`Debug-iphoneos` for `-configuration Debug`, without the last line). Install it with `xcrun devicectl device install app --device <udid> <app>`.
   - **Run:** with `devicectl`, which passes the environment through a `DEVICECTL_CHILD_` prefix, and `--console` streams stderr until the timeout:
     ```sh
     DEVICECTL_CHILD_OOK_PROBE_DIR=n20 DEVICECTL_CHILD_OOK_PROBE="t@1500,101,237;m@5000" \
       timeout 12 xcrun devicectl device process launch --device <udid> --terminate-existing --console com.dimaportenko.ook
     ```
     Under `xctrace record --launch` pass `--env OOK_PROBE=…` instead (no prefix); `xctrace` refuses an empty value. Its traces don't keep the app's stderr, so take `[PROBE]` timings from `--console` runs.
   - **Where things are:** on a 390×844 pt iPhone in portrait: Add (44, 69), Edit and Done (352, 69), the first cover (101, 237), the second (289, 237), the first cover's delete badge in edit mode (166, 130), the dialog's Cancel (243, 470), and in a book the centre of the top margin (195, 70), the right edge (375, 422) and Close (17, 54). Check with a screenshot after any layout change.
   **Swipes** (#139, 390 pt phone): `d@…,300,422,80,422,150` turns forward, `d@…,80,422,300,422,150` back, and `d@…,300,422,270,422,600` cancels (released at about −54 pt/s, no turn). The probe moves every 8 ms, so a 150 ms drag lifts at 144 ms: time from there. A forward swipe is released at about 1500 pt/s with the strip 208 pt from rest (the 220 pt of travel less what the strip hasn't followed; the exact 12 pt wasn't traced). The turn then rebases the offset by one page width, 390 pt, to keep the pixels still: 208 − 390 = −182 pt, and the spring runs from there to 0. So `strip.rs`'s console line reads `release from 207.78` and then `slide pages -1 from -182.22`.
   **Seed the libraries on the Mac** and copy them in before launching, or with Ook not running (the app holds the database open). #111's sets, from the corpus (`just corpus` fetches it; in a worktree, symlink the main checkout's `corpus/` and remove the link afterwards):
   ```sh
   SEED=$(mktemp -d)/probe; I="cargo run -q -p ook-core --example import --"
   LIST=($(ls corpus/*.epub | grep -v -e pg-1661 -e idpf | head -40))   # pg-100 … se-mary-shelley-frankenstein
   $I --data-dir "$SEED/n20" $LIST[1,18] corpus/idpf-hefty-water.epub      # 19 corpus books, one coverless
   mkdir -p "$SEED/dups"; for f in $LIST[1,4]; do cp "$f" "$SEED/dups/dup-${f:t}"; done
   $I --data-dir "$SEED/n45" $LIST "$SEED"/dups/*.epub                     # 44 books
   sleep 1.2                                                               # pg1661 newest, so first
   for d in n20 n45 n1; do $I --data-dir "$SEED/$d" fixtures/pg1661.epub; done
   mkdir -p "$SEED/batch-src"; cp $LIST[31,40] "$SEED/batch-src/"          # 10 books, 30 MB; pgimg-1342 is 23.7 MB
   rm -rf "$SEED/dups"
   for d in n20 n45 n1; do
     sqlite3 "$SEED/$d/library.sqlite3" 'pragma wal_checkpoint(TRUNCATE)'
     rm -f "$SEED/$d/library.sqlite3-wal" "$SEED/$d/library.sqlite3-shm"
   done
   timeout 300 xcrun devicectl device copy to --device <udid> \
     --domain-type appDataContainer --domain-identifier com.dimaportenko.ook \
     --source "$SEED" --destination "Library/Application Support/com.dimaportenko.ook.dev/probe"
   ```
   (zsh: `$LIST[1,18]` is the first 18 entries.)
   **A library that opens on a given chapter** (#161, for the first layout after a cold launch): import one book, then store a position at the chapter's start, and a cover tap at 1.5 s (`t@1500,101,237`) opens there:
   ```sh
   $I --data-dir "$SEED/e1" corpus/se-t-s-eliot-poetry.epub
   sqlite3 "$SEED/e1/library.sqlite3" "INSERT INTO positions (book_id, spine_index, anchor, updated_at) VALUES ((SELECT min(id) FROM books), 2, ':0', 0); pragma wal_checkpoint(TRUNCATE);"
   rm -f "$SEED/e1/library.sqlite3-wal" "$SEED/e1/library.sqlite3-shm"
   ```
   The spine index counts `itemref`s in the OPF from 0. A run moves the stored position (a turn saves it), so seed one library per run. To reseed, copy in a new name rather than over an old one: an old `-wal` left on the phone beside a new `library.sqlite3` would be replayed into it.
   **Layout time** (#161): a throwaway line in `book.rs`'s `lay_out`, with `Instant` around `engine.paginate(…)` only, printing `[PROBE] paginate {href} spine {i} pages {n} ms {x}` (and the `viewport`, to confirm 390 × 763 pt). `lay_out` calls `engine.blocks(…)` first, once per chapter, for the heading levels: time it apart, since it parses and cascades the document again.
   **The accessibility list** (#67, #161): a throwaway tap-probe step `a@ms` that prints `view.accessibilityElements`: identifier, label, value, traits, and `accessibilityFrameInContainerSpace` (see Traps).
   **Books into the dev library itself** (the walk's iPhone half, #161): copy the EPUBs into a probe folder (`probe/walk-src`), then launch the probe build with `DEVICECTL_CHILD_OOK_PROBE_IMPORT="Library/Application Support/com.dimaportenko.ook.dev/probe/walk-src"`, `DEVICECTL_CHILD_OOK_PROBE="t@2000,44,69"` and no `OOK_PROBE_DIR`: the tap on Add imports them into `com.dimaportenko.ook.dev/` alongside what's there, and the console shows `import start <n>` and `import run ended`. Never copy a seeded `library.sqlite3` over that folder's: it holds the user's own dev books. `OOK_PROBE_IMPORT=Library/Application Support/com.dimaportenko.ook.dev/probe/batch-src` points Add at the batch; import it into an empty `b<n>` folder each run.
   The folder's contents land in the destination (`n20/library.sqlite3`, `n20/books/<uuid>.epub` and covers). Rows hold bare names, so a moved folder opens as is. Copies of one EPUB under different file names import as separate books, for a grid of any size. Never copy into `com.dimaportenko.ook/` (no `.dev`): that's the user's real library, which a Release build without `OOK_DEV_BUILD` reads. Check with `xcrun devicectl device info files … | grep "Application Support"`. A plain dev probe build (no `OOK_PROBE_DIR`) opens `com.dimaportenko.ook.dev/` itself, which keeps the seed from #124 (`fixtures/pg1661.epub`) and may hold books of the user's own: don't screenshot those, and don't commit or upload them.
3. **Record** with `xcrun xctrace record --device <udid> --template '<name>' --no-prompt --time-limit 60s --output run.trace --env OOK_PROBE=… --launch -- <path to Ook.app>` (App Launch; Animation Hitches with `--instrument 'Points of Interest'`; Power Profiler), and read the numbers back with `xctrace export --toc`, then `--xpath '/trace-toc/run[@number="1"]/data/table[@schema="…"]'` for `metal-command-buffer-frame-assignment` (frames, with a `pid` column), `PointsOfInterestEvents` (the probe's steps), `runloop-events` (main-thread passes), `life-cycle-period` (launch phases, background) and `ProcessCPUUsage`. Rows compress repeats as `id`/`ref` pairs, so resolve each `ref` to the element with that `id`. Launch numbers come from a build whose probe stays inert.
4. **Screenshots and state** without a finger: `xcrun devicectl device capture screenshot --device <udid> --destination out.png` takes the whole screen at 1170×2532 px, status bar included, not the app only. After an app switch the status bar shows "◀ <other app>" down to about 37 pt, so compare before/after shots below 110 pt (`devicectl` screenshots come out as PNGs a few levels apart where art is redrawn: #111 saw at most 3 per channel). Background the app by launching another one with `devicectl` (Ook keeps its pid, so it resumed), and bring it back with a plain `devicectl device process launch … com.dimaportenko.ook`.
5. **Put the phone back:**
   - Remove the probe's libraries: a launch of the probe build with `DEVICECTL_CHILD_OOK_PROBE_CLEAN=1` removes `com.dimaportenko.ook.dev/probe` and exits.
   - Install a clean `main` Release build over the probe build (build it from a detached `origin/main`, whose `build-rust.sh` has no `OOK_DEV_BUILD`). When the slice's walk comes next, install a clean **Debug** build of the commit under test instead (`running-the-app.md`, iPhone): the walk needs its commit stamp, and it reads the `.dev` library the walk's books are in (#161). Check the stamp on the console: `ook: <commit>`, with no `-dirty`. An untracked file in the worktree, such as the `corpus` link, makes it `-dirty`, so remove the link first.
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
- **Traces fill the phone's storage.** In #139, after six Power Profiler and three Animation Hitches traces of about a minute each, the next Animation Hitches traces stopped saving ("Recording failed with errors", or a save that never finished), short ones kept a few signposts and no frames, Ook's library read "No space left on device (os error 28)", and `devicectl device install` failed with `NSPOSIXErrorDomain` code 28. Ook's container held a few MB; the phone had had little room to start with. No host command reads the phone's free space: `xcrun devicectl device info details` gives only `internalStorageCapacity`, and libimobiledevice's `ideviceinfo -q com.apple.disk_usage` isn't installed here, so it's untried. So **before a round, ask the user to check Settings › General › iPhone Storage** and have at least 5 GB free: a 60 s Animation Hitches trace was 264–327 MB on the Mac (a Power Profiler one, 5–6 MB), and #139's six saved ones came to about 1.7 GB, before the failed attempts' partial data. The 5 GB is a margin and not a measurement: the phone's own working size while recording wasn't measured. Treat a trace that fails to save as this, stop recording, and check the library screen for the error. Once the user had freed space, the same build's traces saved again.
- **A trace saves slowly.** A 60 s Animation Hitches trace can take minutes to save from the device. Two limits apply and they aren't the same: `xctrace record --time-limit 60s` ends the recording, and the shell's `timeout` around the whole `xctrace` command has to cover that plus the save. Use the time limit plus 300 s for `timeout`, or the save is killed and the run lost (#139's `rec.sh` used `+ 90` first, and three traces were lost).
- **`accessibilityFrame` reads zero with VoiceOver off.** Rune sets each element's `accessibilityFrameInContainerSpace`; with no assistive technology running, `accessibilityFrame` read `{0, 0, 0, 0}` for every element (#161). Read the container-space frame, which is in RuneView's points.
- **A `devicectl` launch can fail with `CoreDeviceError` 4016** ("not able to fulfill the requested usage assertion requirements") right after other `devicectl` work, on an unlocked phone. Run it again: in #161 the next launch worked. A locked phone fails differently (`Locked`, "could not be, unlocked"): stop and ask the user.
- **Is Ook still running?** `xcrun devicectl device info processes --device <udid> | grep Ook.app/Ook` gives its pid, and `xcrun devicectl device process terminate --device <udid> --pid <pid>` ends it. A `--console` launch that `timeout` ends left Ook not running in #161.
- **Rotation:** untried. `xcrun devicectl device orientation set` exists "for devices that support it"; until it's shown to work on the iPhone, rotation stays in the user's walk.
