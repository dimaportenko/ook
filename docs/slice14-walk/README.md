# Slice 14's walk captures (#365, for #367)

**The PNGs aren't in the repo** (the user's call on #349: no screenshots in history). `docs/slice14-walk/*.png` is gitignored. Regenerate the set with `docs/slice14-walk/regenerate.sh` (below) and keep it there. This folder holds only this README and two scripts.

Headless `--snap` captures of `1cb6595` (main after #372, the last slice-14 build ticket), Rune `47afa67`. Each shows the build stamp. They're the native look to compare with the walk by eye. **They aren't pixel baselines, and no test reads them.**

- **Drawn on the CPU.** `--snap` uses Rune's CPU painter, so the blur under the scrubber's group and bubble is the CPU's version, not the Metal one. The GPU blur was looked at in the simulator (`docs/measurements.md`, "Slice 14 (without the phone)"); the Mac's is the walk's (#367).
- **The book:** *War and Peace* (`corpus/pg-2600.epub`, public domain, 367 spine items) at spine 100, as a loose book. A snap's clock never lets the counter land, so the folio reads the chapter part (`6 left in chapter`) and the scrubber is by chapter: the bubble shows the chapter twice. The counted look (`1929 of 2982 · 7 left in chapter`, `Page 1543 of 2982`) is in the simulator shots and the walk.
- **Scenes:** `book` (scrubber hidden), `book-scrubber` (shown) and `book-scrubber-drag` (shown, thumb dragged to the middle: the bubble), each with `-sepia` and `-night`.

## The set (30 PNGs)

| Capture | Names |
|---|---|
| Mac, 1280 × 900 at 1×, each theme (`day`, `sepia`, `night`) | `mac-<theme>-hidden`, `mac-<theme>-shown`, `mac-<theme>-drag` |
| Phone, 390 × 844 at 2×, each theme | `phone-<theme>-hidden`, `phone-<theme>-shown`, `phone-<theme>-drag` |
| Compact landscape, 844 × 390 at 2×, each theme | `landscape-<theme>-shown`, `landscape-<theme>-drag` |
| Reduce Transparency (`--prefer reduce-transparency`) | `rt-mac-day-shown`, `rt-phone-night-shown`, `rt-phone-night-drag` |
| Increase Contrast (`--prefer increase-contrast`) | `ic-mac-day-shown`, `ic-phone-night-drag` |
| After a scrub jump (a `--script`: the folio, then the track at 85 %) | `mac-day-after-jump` |

Every scene was run with `--settle` and read `at-rest frames 0`. The script run reads the frames a real window wouldn't draw as "at-rest", because a script forces every frame: its `animating frames` is the reading: 47 for the folio click alone and 36 for show + jump, the same at 3 s and at 8 s. That's a script forcing 60 fps on a virtual clock (47 frames = 0.78 s), so it's a headless reading; #366's device reading is what counts. No snap measures the counted-and-shown case: a scene's clock never lets the counter land (the headless tests `counting_draws_no_frames_until_it_lands` and `the_scrubber_rests_at_0_frames` cover it, and #366 the device).

## Regenerating the set

```sh
git worktree add --detach ../ook-snap 1cb6595   # or whichever commit is under test; a dirty tree stamps the build `-dirty`
ln -s ../ook/corpus ../ook-snap/corpus           # `just corpus` once in the main checkout
../ook-snap/docs/slice14-walk/regenerate.sh      # writes the 30 PNGs into docs/slice14-walk/, ignored by git
```

The script is headless (no window, no key, no keychain), builds `ook-macos --features devtools` in debug (a heavy build: don't run it beside another), and prints each capture's `at-rest frames`.

## The simulator shots (not scripted)

Interim evidence, kept locally as `sim-*.png` in this folder (also ignored): the Debug simulator app (`just check-ios`), `Ook iPhone 16 Pro` (402 × 874 pt), its dev library (public-domain books; *War and Peace* added with the `import` example into the app's `com.dimaportenko.ook.dev` folder). The theme is the `settings` row's `theme`; Reduce Transparency is `SIMCTL_CHILD_RUNE_REDUCE_TRANSPARENCY=1`. The taps and the thumb's drag come from the committed tap probe (`SIMCTL_CHILD_OOK_PROBE`, `docs/agents/measuring-on-device.md`), whose touches go straight into Rune's view; `idb ui tap` also works in portrait. Landscape needs a throwaway, uncommitted `requestGeometryUpdate(.iOS(interfaceOrientations: .landscapeRight))` in `SceneDelegate.swift` (the simulator has no rotate command). Shut the simulator down after.

## Seeding the walk's library

`docs/slice14-walk/seed-library.sh ../ook-walk-data` adds twelve public-domain books to a data folder: *War and Peace* and Shakespeare's complete works (the long ones), *Moby Dick*, *Crime and Punishment*, *Pride and Prejudice*, the illustrated *Pride and Prejudice*, Eliot's *Poetry*, and the fixtures (*Sherlock Holmes*, *The Time Machine*, *Images*, *Links*, *Embedded fonts*). It's additive: it never empties the folder, and a book already there keeps its row. `just walk <ref> --library --fresh` empties it first, which is the user's call.
