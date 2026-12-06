# Measuring on the iPhone

How an agent takes a slice's device numbers (frames at rest, frames stopping, launch, background, power) on the plugged-in iPhone, without the user. Slices 2 and 3 did it this way (PRs #83, #88) after the user skipped Instruments in their walk. The method and the frame definition are in `docs/measurements.md` ("Slice 2", **Method**); copy them, and record any change to them in the new section.

Wrap every command in `timeout`. The device basics (build, install, launch) are in `running-the-app.md`.

## Steps

1. **Find the device:** `xcrun devicectl list devices`. It must be unlocked, trusted and on USB. Note the model, iOS version, and whether it's charging (a charging phone reads 0 %/hr, so record impact scores only).
2. **Build the probe** in a throwaway worktree: Release, with temporary probe code that does nothing unless its environment variable is set. The probe from #83 is the template:
   - `OOK_SPINE=n` opens the book at spine n.
   - `OOK_PROBE` fires synthetic one-finger taps (a `UITouch` subclass reporting point, phase and timestamp) straight into RuneView's `touchesBegan`/`touchesEnded`, held 80 ms, each marked with a Points of Interest signpost.
   - Tap in the margins: a synthetic tap on text leaves a selection a real tap doesn't.
3. **Record** with `xcrun xctrace record --device <id> --template '<name>' --launch -- <app>` (App Launch, Animation Hitches plus Points of Interest, Power Profiler), and read the numbers back with `xctrace export`. Launch numbers come from a clean build, not the probe build.
4. **Screenshots and state** without a finger: `xcrun devicectl device capture screenshot`; background the app by launching another one with `devicectl` (Ook keeps its pid, so it resumed).
5. **Put the phone back:** install a clean `main` Release build over the probe build, check the app's Documents for files the probe left (`xcrun devicectl device info files --domain-type appDataContainer --domain-identifier com.dimaportenko.ook`) and remove them, and leave Ook not running.

Done when every row of the walk's measurement list has three runs (or says why not), the numbers sit in `docs/measurements.md` with device, build commit and Rune pin, and the phone runs clean `main`.

## Traps

- **Install over, never uninstall.** Uninstalling can drop the phone's trust in the developer profile, and only the user can restore it, on the phone, in Settings.
- **Timer slack merges taps.** `asyncAfter`'s leeway fired two taps 2 s apart together, which made a drag selection (#88). Fire each tap from a `.strict` dispatch timer.
- **Long traces drop signposts.** In a 2-minute trace only the last ~45 s of probe signposts survived. Keep traces short, or anchor the earlier tap times on the schedule, as #88 did.
- **Synthetic taps skip UIKit's gesture handling.** Say so beside any number that depends on a real finger.
- **A `devicectl` screenshot wakes the main thread** for 10–20 ms. Keep it outside the rest windows.
- **Rotation:** untried. `xcrun devicectl device orientation set` exists "for devices that support it"; until it's shown to work on the iPhone, rotation stays in the user's walk.
