# The device round (#302): run sheet

For the agent that runs [#302](https://github.com/dimaportenko/ook/issues/302)'s round on the iPhone 13 Pro the moment the user lends the phone. Everything that doesn't need the phone was done in advance (2026-12-16, at `main` @ `450515b`, Rune `47afa67`):

- **The probe stack builds for the device and signs:** `xcodebuild -destination 'generic/platform=iOS'`, Debug, team F2MP7G7FM5, exit 0, `TeamIdentifier=F2MP7G7FM5`. The Release build the round uses is the same code with the `OOK_PROBE` condition.
- **It runs in the simulator** (`Ook iPhone 16 Pro`, temp probe libraries): the chat's counters print (`chat-report`, `chat-frames`, `chat-polls-per-s`, `chat-drain-gaps`), `OOK_PROBE_DRAIN_MS=50` gives 20 polls/s, `S@` prints, `T@` counts 0 `ook-chat` threads, and the cold-launch lines (below) print. The simulator can't show the display link's behaviour (it draws from timer ticks), so none of its numbers is a reading.
- **The patches that drifted are refreshed** (`probe-slice11.patch`, new `probe-slice12.patch`), and the plans below were checked against the 390 × 844 pt tap points.

The rules are `measuring-on-device.md`'s (the storage rule above all), `running-the-app.md`'s and `delegating.md`'s; this sheet is the order, the numbers and the commands.

**Rule zero.** The phone is the user's. Never uninstall, never `devicectl device copy to … --remove-existing-content`, never write `com.dimaportenko.ook/` (without `.dev`), no real key, no keychain (the probe refuses every call), no user book. Wrap every command in `timeout`.

## At a glance

| | |
|---|---|
| **Phone time** | **about 1 h 35 min** plugged in, unlocked and untouched; **1 h 50 min** with the optional E rows. The user's hands-on part is about 5 min at the start (restart, plug in, unlock, Auto-Lock) and 2 min at the end (restart). With Low Power Mode asked for (C7) it is one more minute at each end. If the clock runs short, Power's runs 2–3 (P2, P3, P5, P6) are the first to drop: −12 min. |
| **Animation Hitches traces** | **4** planned (T1, T2, K1, H1), **1 reserve** (H2), never more than **6**. Each ≤ 45 s; the planned ones are 30, 30, 18 and 26 s. |
| **Storage** | The four Hitches traces: 104 s × 0.06 GB/s = **~6.2 GB** (with the reserve ~8.0 GB). Power Profiler (6 × 75 s) and App Launch (1) traces: a few MB each on the Mac, stop at 1 GB each by the rule. Console runs cost nothing. The seeds are ~170 MB. |
| **Ask the user for** | **Before:** restart the phone (then plug it in and unlock it), and set Auto-Lock to Never (a locked phone ends a run quietly: restore it after). **Optional (C7):** Low Power Mode on for one run, off after. **After:** restart the phone. |

## 0. Before the round (the host, no phone needed)

The worktree `../ook-302-probe` (detached at `450515b`, a warm `target/`) holds the probe stack: three local commits (`7d1f7c6` #265's tree, `ac224af` slice 10, `9e43c5c` slice 11) and slice 12's patch applied in the working tree. **Never push it, never commit the working tree.** If it's gone, rebuild it (the `-3` applies, as at `450515b`; `948494a` and `6a45f9e` are local commits in the main checkout's object store, so keep them):

```sh
git fetch -q && git worktree add --detach ../ook-302-probe origin/main && cd ../ook-302-probe && cp -c -R ../ook-walk/target .
git diff 948494a 6a45f9e | git apply -3 && git add -A && git commit -qm "probe: #265 tree (local, never push)"
git apply -3 docs/agents/probe-slice10.patch && git add -A && git commit -qm "probe: s10 (local, never push)"
git apply -3 docs/agents/probe-slice11.patch && git add -A && git commit -qm "probe: s11 (local, never push)"
git apply -3 docs/agents/probe-slice12.patch          # the cold-launch lines; leave it uncommitted
```

(The patches are in `docs/agents/`; in the worktree they're at the same path.) The Release build, which the round installs:

```sh
xcodegen generate --quiet --spec apps/ios/project.yml
timeout 3000 xcodebuild build -quiet -project apps/ios/Ook.xcodeproj -scheme Ook -configuration Release \
  -destination 'generic/platform=iOS' -derivedDataPath target/xcode-probe -allowProvisioningUpdates \
  DEVELOPMENT_TEAM=F2MP7G7FM5 SWIFT_ACTIVE_COMPILATION_CONDITIONS=OOK_PROBE
```

It lands in `target/xcode-probe/Build/Products/Release-iphoneos/Ook.app`. A cold Rust build is ~15–20 min, so build it before asking for the phone, and **build the clean Debug app for the way back too** (§5, step 0): both take the same time, and neither needs the phone. The probe build reads the `.dev` library (`OOK_DEV_BUILD=1` is in its `build-rust.sh`), prints `ook: 9e43c5c-dirty` (the stamp: the probe's local commit), and **refuses every keychain call** (`[PROBE] keychain … REFUSED`; a launch must print none). Since #307 Rune's dev flags (`--snap`, `--tree`) need `--features devtools`; the probe build doesn't use them.

### The libraries

Seed on the Mac, copy once, and give **every run its own library** (a turn or a stream saves the position, and a run moves it). Names are case-insensitive on the Mac: all of these are distinct. The books are public-domain (pg1661 from `fixtures/`, the other two from the main checkout's `corpus/`); never the user's.

```sh
SEED=$(mktemp -d)/probe; I="cargo run -q -p ook-core --example import --"; C=$(cd ../ook && pwd)/corpus
mk() { local d=$SEED/$1; $I --data-dir $d $2 >/dev/null && sqlite3 $d/library.sqlite3 "INSERT INTO positions (book_id, spine_index, anchor, updated_at) VALUES ((SELECT min(id) FROM books), $3, '$4', 0); pragma wal_checkpoint(TRUNCATE);" >/dev/null && rm -f $d/library.sqlite3-wal $d/library.sqlite3-shm; }
for d in c1 c2 c3 d1 d2 d3 x1 x2 x3 lp t1 t2 k1 k2 h1 ps1 ps2 ps3 pt1 pt2 pt3 e1 e2 e3 e4 rr1 rr2 rr3 ra1 ra2 ra3 rc1 rc2 rc3 g1 g2 g3 tc1 tc2 tc3 m1 m2 m3 la1 la2 la3 lt; do
  mk $d fixtures/pg1661.epub 3 ':0'; done                                     # pg1661 at spine 3's start
for n in 1 2 3; do mk fi$n $C/pgimg-1342.epub 2 '27/0:0'; mk fw$n $C/idpf-wasteland-otf-obf.epub 0 ':0'; done   # the illustrated plate; the font-embedding book
du -sh $SEED                                                                   # ~170 MB
```

`mk`'s position row is the recipe in `measuring-on-device.md` ("A library that opens on a given chapter"); checked on the Mac at `450515b` (`positions` reads `1|2|27/0:0|0` for `fi1`). The names: `c*` #289 at 1/30 s, 200/s · `d*` 20/s · `x*` the 1/20 s control · `lp` Low Power Mode · `t1`, `t2` the two traces · `k1` the caret trace, `k2` its coordinate check · `h1` 20 turns · `ps*`/`pt*` power, streamed/still · `e1`–`e3` edge taps, `e4` the slide tail · `rr*`, `ra*`, `rc*` rule 13's three plans · `g*`, `fi*`, `fw*` first open on pg1661, the illustrated book and the font-embedding book · `tc*` the ToC · `m*` memory · `la*` cold launches · `lt` the App Launch trace.

## 1. Helpers (paste once; zsh)

```sh
cd ../ook-302-probe; mkdir -p out
xcrun devicectl list devices --json-output out/devices.json -q >/dev/null
U=$(jq -r '.result.devices[] | select(.hardwareProperties.productType=="iPhone14,2") | .identifier' out/devices.json); echo "U=$U"   # exactly one line, the iPhone 13 Pro; if not, read the Identifier column of `xcrun devicectl list devices` by eye. The phone must be unlocked and on USB
BID=com.dimaportenko.ook; APP=target/xcode-probe/Build/Products/Release-iphoneos/Ook.app

# a console run: run <name> <timeout s> <library> '<plan>' [VAR=value …]   (each VAR gets the DEVICECTL_CHILD_ prefix)
run() { local n=$1 t=$2 lib=$3 plan=$4; shift 4
  env DEVICECTL_CHILD_OOK_PROBE_DIR=$lib DEVICECTL_CHILD_OOK_PROBE="$plan" ${@/#/DEVICECTL_CHILD_} \
    timeout $t xcrun devicectl device process launch --device $U --terminate-existing --console $BID > out/$n.txt 2>&1
  { grep -q '^ook-probe' out/$n.txt && grep -q '^ook: ' out/$n.txt; } || echo "!! $n printed no probe lines: locked phone? rerun it on a fresh library"
  echo "$n: keychain REFUSED lines: $(grep -c REFUSED out/$n.txt) (launch must print none)"; }

# free space: prints "<important> <available>" in GB and appends it to out/space.log. The rule uses the second, never the first.
free() { DEVICECTL_CHILD_OOK_PROBE_DIR=zz DEVICECTL_CHILD_OOK_PROBE="S@300" timeout 12 xcrun devicectl device process launch --device $U --terminate-existing --console $BID 2>&1 \
  | sed -n 's/.*free-space important \([0-9.]*\) GB available \([0-9.]*\) GB total.*/\1 \2/p' | tail -1 | tee -a out/space.log; }
# before an Animation Hitches trace: gate <seconds>; returns 1 = skip it (available − 0.06 GB/s × seconds < 5 GB, or no reading)
gate() { AV=$(free | awk '{print $2}'); [[ -n $AV ]] || { echo "!! no S@ reading: STOP"; return 1; }; EST=$(( ${2:-0.06} * $1 ))
  printf 'available %s GB, estimate %.2f GB, floor 5 GB\n' $AV $EST; (( AV - EST >= 5 )) || { printf 'SKIP: %s - %.2f < 5 GB\n' $AV $EST; return 1; }; }
# after the trace: cost; says STOP if it cost more than 1.5 × its estimate
cost() { local b=$(free | awk '{print $2}'); local c=$(( AV - b )); printf 'cost %.2f GB (estimate %.2f): ' $c $EST
  (( c > 1.5 * EST )) && echo "OVER 1.5x: STOP recording, tell the user" || echo ok; }
# a trace of a launch: rec <name> <template> <limit s> <library> '<plan>' [VAR=value …]   (xctrace takes --env without a prefix, and refuses an empty value)
rec() { local n=$1 tpl=$2 lim=$3 lib=$4 plan=$5; shift 5
  timeout 20 xcrun devicectl device info lockState --device $U >/dev/null; timeout 30 xcrun xctrace list devices >/dev/null   # clears "Timed out waiting for device to boot"
  local e=(--env OOK_PROBE_DIR=$lib --env OOK_PROBE="$plan"); for kv in "$@"; do e+=(--env $kv); done
  local i=(); [[ $tpl == 'Animation Hitches' ]] && i=(--instrument 'Points of Interest')
  timeout $((lim+300)) xcrun xctrace record --device $U --template "$tpl" $i --no-prompt --time-limit ${lim}s --output out/$n.trace $e --launch -- $APP; }
```

**The unit of every trace** is `gate <s> && rec … && cost`. `gate` skips a trace when *available* − estimate < 5 GB; `cost` stops the round when a trace cost over 1.5 × its estimate. For the Power Profiler and App Launch traces the stop is 1 GB a trace: `gate <s> 0.016` keeps the 5 GB floor with a tiny estimate, and `cost` then reads "OVER" only past 1.5 × 0.016 × s; **also stop if a single one cost over 1 GB** (compare `cost`'s figure). Every `free` call also lands in `out/space.log`: that is the free-space table for the section.

**Traces use `--launch`, not `--attach`** (#296 attached; this keeps the first signposts and saves the attach race). The trace keeps the probe's signposts and not its stderr, so the console runs (C, D, X) give the counters and the traces (T1, T2) give the presents. Map a trace through the Ask AI tap's signpost (`tap 368,69`): the reply's first piece is the next frame.

## 2. The order

Run in this order: the console blocks first (they cost nothing, and a broken probe shows before a trace is spent), then the four Hitches traces while the most space is free, then the small Power and launch traces. `free` before and after every trace of any kind.

| # | Step | Phone time | Storage | Gate / pass |
|---|---|---|---|---|
| **S0** | **Free space after the restart**, the first thing: `free` (record both readings and the time). It is the evidence for #296's "does a restart give the traces' space back" (#271 never checked) | 0.3 min | 0 | |
| **S1** | `xcrun devicectl list devices` (model, iOS version, charging: a charging phone reads 0 %/hr, so impact scores only). Install the probe over the app: `timeout 300 xcrun devicectl device install app --device $U $APP`. Copy the seeds: `timeout 600 xcrun devicectl device copy to --device $U --domain-type appDataContainer --domain-identifier $BID --source "$SEED" --destination "Library/Application Support/com.dimaportenko.ook.dev/probe"` | 5 | ~170 MB | install needs ~130 MB |
| **K0** | The composer's frame, once (§3.2): `a@` prints it | 0.5 | 0 | |
| **C1–C3** | **#289 at 1/30 s, 200 pieces/s**, 3 console runs (§3.1) | 3 × 0.8 | 0 | ≤ 30 per 1 s window |
| **D1–D3** | the same at **20 pieces/s** | 3 × 0.8 | 0 | ~20 |
| **C4–C6** | **the control** `OOK_PROBE_DRAIN_MS=50` (1/20 s) at 200/s | 3 × 0.8 | 0 | record |
| **C7** | **Low Power Mode (60 Hz)**, one run at 200/s. Ask first. If declined: "not measured" | 0.8 + 2 the user | 0 | record |
| **L1** | **Cold launch**, 3 in-process launches (§3.4) | 3 × 0.4 | 0 | < 1 s; 0 keychain calls; 0 `ook-chat` threads |
| **R** | **Rule 13**, plans A, B, C × 3 (§3.5): rest on the library, a still page, the panel, its listbox, Settings, Settings › AI, the chat idle, a selection | 3 × (2.2 + 1 + 0.6) | 0 | 0 / 0 on every row |
| **F** | **The whole first open** on a plain, an illustrated and a font-embedding book, 3 launches each (§3.6) | 9 × 0.4 | 0 | < 300 ms |
| **E2** | **Edge tap**, 3 launches × 2 taps (§3.6); it also gives R3 | 3 × 0.8 | 0 | 516.7 ms |
| **T1** | **Hitches trace, 200/s** (`t1`), 30 s | ~4 | **1.8 GB** | `gate 30` |
| **T2** | **Hitches trace, 20/s** (`t2`), 30 s | ~4 | **1.8 GB** | `gate 30` |
| **K1** | **Hitches trace, the caret window** (`k1`), 18 s | ~4 | **1.1 GB** | `gate 18` |
| **H1** | **Hitches trace, 20 edge-tap turns** (`h1`), 26 s | ~4 | **1.6 GB** | `gate 26` |
| **P1–P3** | **Power Profiler, 60 s of a streamed reply at 200/s** (`ps*`), 3 traces of 75 s | 3 × ~4 | small, ≤ 1 GB | §3.3 |
| **P4–P6** | **Power Profiler, 60 s on a still page** (`pt*`), 3 traces of 75 s | 3 × ~4 | small, ≤ 1 GB | §3.3 |
| **L2** | **One App Launch trace** (`lt`), 15 s | ~3 | small | §3.3 |
| **E1, E3, E4** | optional, console only (§3.7) | ~15 | 0 | |
| **Z** | **Put the phone back** (§5): the walk's books, the clean Debug install, the checks | ~15 | | |
| *H2* | *reserve Hitches trace, 30 s (the control or the 60 Hz run as a trace): only if a planned trace failed to save, and only while the count (≤ 6) and the gate allow* | | 1.8 GB | `gate 30` |

**Hitches traces: 4 planned + 1 reserve = at most 5 of the 6.** Sum of the phone time: 33 min of console and set-up rows, 45 min of traces, 15 min to put it back: about 1 h 35.

## 3. The plans

Coordinates are portrait points on the 390 × 844 pt phone. Library: Add (44, 69), Edit (305, 69), the gear (353, 69), the first cover (101, 237). Book header (re-read from the headless tree at 390 × 844 and the simulator's `a@` list, `450515b`): Close (22, 69), "Aa" (288, 69), the ToC (328, 69), Ask AI (368, 69); the right edge (375, 422). Settings: back (27, 69), Reader theme (121, 113), AI (121, 158). The panel's Font picker (247, 157). A tap needs the book to be up: **leave ≥ 4 s between the cover tap and the next tap** (a tap at 3 s found the book still opening in the slow Debug simulator; Release on the phone opens in ~100 ms).

### 3.1 #289 and the chat (C1–C7, D1–D3)

The plan is #296's: open, select ~311 characters, dismiss the menu, Ask AI, a 20 s scripted reply (the simulator selected 331 chars with it).

```sh
PLAN='t@1500,101,237;H@4000,180,287,250,470,700,600;x@6000;t@6500,368,69'
for n in 1 2 3; do run c$n 45 c$n "$PLAN" OOK_PROBE_CHAT=long,200,20; done                          # C1–C3, 1/30 s
for n in 1 2 3; do run d$n 45 d$n "$PLAN" OOK_PROBE_CHAT=long,20,20; done                           # D1–D3
for n in 1 2 3; do run x$n 45 x$n "$PLAN" OOK_PROBE_CHAT=long,200,20 OOK_PROBE_DRAIN_MS=50; done   # C4–C6, the 1/20 s control
# C7: ask the user to turn Low Power Mode on, then:
run lp 45 lp "$PLAN" OOK_PROBE_CHAT=long,200,20                                                     # and ask them to turn it off
grep -h 'chat-report\|chat-windows\|chat-polls-per-s\|chat-drain-gaps\|chat-frames' out/c?.txt
```

A run needs ~35 s: the reply ends at ~27 s and the report prints at the settle. The simulator's Debug run reported at ~27 s too (`timeout 45` leaves room).

**Pass (C1–C3):** polls ≤ **30** per second **on average and in every 1 s window** at 200/s (expect 25–30 polls/s). **A window at the very start of the reply can read 31** (the first piece's frame plus the too-soon frame, which draws nothing new; #306): report it as that, with its times (`chat-polls-per-s`' first entry, `chat-draws`' `abs`), never as a silent pass or fail. Every full window after it must be ≤ 30. A window that reads 31 *only because both ends of a 1 s window caught a drain at exactly 33.3 ms* is reported as that too. Say what the drain gaps' distribution is (`chat-drain-gaps`; #290's reading was bimodal at 33.3 and 39–42 ms at 120 Hz).
**Pass (D1–D3):** about 20 polls/s and 20 presents/s, one frame per piece.
**Control (C4–C6):** the old 1/20 s drain under the new rule: expect ~20–22 polls/s and 50.0 ms gaps. Not pass/fail; it says what the workaround read.
**Record, not pass/fail:** piece → view run p50/p95/max, and with the present (p50 8.5, p95 12.7 ms at 120 Hz in #271) against 1/30 s + 1 frame = **41.7 ms** ([#290](https://github.com/dimaportenko/ook/issues/290)); the frame's CPU p95 and max, and the **share of drain frames over 16.7 ms** (`chat-frames`: drew-CPU p95/max, and count the drawing polls over 16.7 ms: a frame over it keeps the link running until the next drain) ([#291](https://github.com/dimaportenko/ook/issues/291)); that frames stop after the settle (`chat-last-draw`, then 0).
**Fails if** any full 1 s window is over 30 at 200/s on the 1/30 s drain. Then the control and the share of over-16.7 ms drain frames say why (Rune keeps the link only for a wake within 1.25 × the refresh period of the frame's own clock: ~10.4 ms at 120 Hz).
**C7 (60 Hz):** the span is ~20.8 ms, so 1/30 s should still rest. Not pass/fail unless over 30. The first-window rule is the same.
**The simulator** (timer ticks, Debug): 30.4 polls/s at the default drain, windows 27–30, gaps 33.3–34 ms; 20 polls/s and 50.3 ms gaps with `OOK_PROBE_DRAIN_MS=50`. It shows the plan and the counters work, not the display link.

### 3.2 The traces: K0, T1, T2, K1, H1

```sh
# T1: the presents at 200/s (a 6.5 s lead, a 20 s reply, the settle): 30 s ≈ 1.8 GB. T2 the same at 20/s.
gate 30 && rec t1 'Animation Hitches' 30 t1 "$PLAN" OOK_PROBE_CHAT=long,200,20 && cost
gate 30 && rec t2 'Animation Hitches' 30 t2 "$PLAN" OOK_PROBE_CHAT=long,20,20  && cost
# K0 (no storage, once, before K1): the composer's frame on the phone. Ask AI with no selection, then a@ (it turns Rune's a11y host on for the rest of that process: it is its own run)
run k2 20 k2 't@1500,101,237;t@6000,368,69;a@9500' OOK_PROBE_CHAT=md,20; grep 'id=input' out/k2.txt     # frame=x,y,w,h of the composer; tap its centre in K1
# K1: the caret window: the composer focused, the keyboard up, 10 s. 18 s ≈ 1.1 GB. (160, 752) is inside the composer on a 390 × 844 pt phone (the simulator's 874 pt screen read frame=24,771,283,22; the phone's is ~30 pt higher); use K0's centre if it differs
gate 18 && rec k1 'Animation Hitches' 18 k1 't@1500,101,237;t@4500,368,69;t@6500,160,752' OOK_PROBE_CHAT=md,20 && cost
# H1: 20 edge-tap turns 1 s apart: the hitches against #147's reading, and the 20 taps' presents (#241). 26 s ≈ 1.6 GB
H='t@1500,101,237'; for i in $(seq 1 20); do H="$H;t@$((2500 + i*1000)),375,422"; done
gate 26 && rec h1 'Animation Hitches' 26 h1 "$H" && cost
```

Reading a trace: `xcrun xctrace export --toc`, then `--xpath '/trace-toc/run[@number="1"]/data/table[@schema="…"]'` (`measuring-on-device.md` step 3).
- **T1/T2:** `metal-command-buffer-frame-assignment`, Ook's pid → presents per full 1 s window from the Ask AI tap's signpost (`PointsOfInterestEvents`). **Pass (T1): ≤ 30 in every full 1 s window** (the first may read 31, as above). T2: ~20.
- **K1:** **do the ~2.9 s wakeups present?** (#296; they were 2 wakeups at 2.87 s and 2.91 s in 2 of 3 runs, never traced.) The caret's blink presents 2 frames/s (#250); anything beside it is flagged. Window: 10 s from the composer tap's signpost (the focusing tap hitches once, 92–100 ms: leave it out of the count).
- **H1:** the hitch count and the hitch time ratio over the 20 turns, against #147 (`docs/measurements.md` l. 371–372, 467: record, flag any hitch); and each tap's first slide frame at the present against **516.7 ms** from the release (the signpost's touch-down + 80 ms): 57 of 60 were within in #265.
- Keep one `.trace` on the Mac at a time; delete each after export.

### 3.3 Power (P1–P6) and the launch trace (L2)

```sh
# P1–P3: 60 s of the streamed reply. The reply starts at ~6.5 s; the 66 s reply covers 8–68 s; limit 75 s
for n in 1 2 3; do gate 75 0.016 && rec ps$n 'Power Profiler' 75 ps$n "$PLAN" OOK_PROBE_CHAT=long,200,66; cost; done
# P4–P6: 60 s on a still page (the book open, nothing else); read 8–68 s
for n in 1 2 3; do gate 75 0.016 && rec pt$n 'Power Profiler' 75 pt$n 't@1500,101,237'; cost; done
# L2: one App Launch trace of a cold launch with the probe inert (the plan is one late free-space read)
gate 15 0.016 && rec lt 'App Launch' 15 lt 'S@12000'; cost
```

Read **Ook's CPU, GPU and display impact per second over 8–68 s, and its CPU ms over the window**, for the streamed reply against the still page (record both, #296). The phone charges on USB: impact scores only. *Droppable:* P2, P3, P5, P6 if P1 and P4 each cost over ~0.3 GB or the clock says so; say why in the section. From L2's `life-cycle-period`: process start → Foreground - Active, and the chrome font setup's samples on the launch path (slice 2's ≤ ~150 ms row, 5–10 ms then).

### 3.4 L1: the cold launch, in-process

`probe-slice12.patch` prints three lines on one clock: `ook-probe: process-start abs=… ago_ms=…` (Swift, from `sysctl`), `[PROBE] app-entered abs=…` (`ook_ios::app()`) and `[PROBE] first-view t=… abs=…` (the first view run). **Cold launch = `first-view abs` − `process-start abs`.** The present follows the first view run by up to a frame (8.3 ms at 120 Hz): say so.

```sh
for n in 1 2 3; do run la$n 15 la$n 'T@1000;S@9000'; done        # one-book libraries; the plan is inert until 1 s, then counts threads
grep -h 'process-start\|app-entered\|first-view\|ook-chat\|REFUSED' out/la?.txt
```

**Pass: < 1 s** (#265: 102–110 ms at `c329937`; its first launch after an install was 556 ms, so the round's first launch after S1's install is "first after install" and is reported as that). **0 keychain calls** (no `REFUSED` line) and **no `ook-chat` thread** at 1 s (`T@` prints `ook-chat 0`). In the simulator (Debug, a loaded Mac) the three launches read 3.9–7.2 s: its number, not the phone's.

### 3.5 Rule 13: frames at rest (R)

`q@ms,dur` counts main-thread run-loop wakeups in the window and prints their times: 0 is 0 frames and 0 passes. Start each window **at its input** and give it **16 s** (the post-idle reclaim burst comes ~10.3–10.6 s after the first input: once is a pass, a repeat is a bug). Never put an `m@`, a tap or any other step inside a window.

```sh
# Plan A: still page → panel → Font listbox → Close (the library) → Settings → Settings › AI, one window each (103 s of plan)
RA='t@1500,101,237;q@1500,16000;t@19000,288,69;q@19000,16000;t@36000,247,157;q@36000,16000;t@53000,22,69;q@53000,16000;t@70000,353,69;q@70000,16000;t@87000,121,158;q@87000,16000'
for n in 1 2 3; do run rr$n 125 rr$n "$RA"; done
# Plan B: a selection with its menu up, then the menu dismissed and the selection kept
RB='t@1500,101,237;H@4000,180,287,250,470,700,600;q@4000,16000;x@21000;q@21000,16000'
for n in 1 2 3; do run ra$n 50 ra$n "$RB"; done
# Plan C: the chat panel open and empty, the composer unfocused (Ask AI with no selection)
RC='t@1500,101,237;t@6000,368,69;q@6000,16000'
for n in 1 2 3; do run rc$n 30 rc$n "$RC" OOK_PROBE_CHAT=md,20; done
grep -h 'runloop' out/rr?.txt out/ra?.txt out/rc?.txt | cut -c1-140
```

| Row | Window | Budget |
|---|---|---|
| R1 the library (after Close) | plan A, from Close | 0 / 0 |
| R2 a still page | plan A, from the cover tap | 0 / 0 |
| R3 after an edge tap's turn | E2's second window (§3.6), from the second tap | 0 / 0 |
| R4 the reading settings panel | plan A, from "Aa" | 0 / 0 |
| R5 its Font listbox | plan A, from the picker | 0 / 0 |
| R6 Settings | plan A, from the gear | 0 / 0 |
| R7 Settings › AI | plan A, from the AI row | 0 / 0 |
| R8 the chat panel idle | plan C | 0 / 0 |
| R9 a selection shown; kept after the menu is dismissed | plan B, both windows | 0 / 0 (one reclaim burst ~10 s after is noted, not a fail) |

Each row's last wakeup is "the action's own wakeups, ~0.2–0.6 s", then 0 to the end of the 16 s window: that is a pass. Any exception is an issue, or a comment on an open one. Settings › AI's read is the probe's (`REFUSED`; the status shows *Not set*), never the keychain.

### 3.6 The first open (F) and the edge tap (E2)

```sh
for n in 1 2 3; do run g$n 15 g$n 't@1500,101,237'; run fi$n 15 fi$n 't@1500,101,237'; run fw$n 15 fw$n 't@1500,101,237'; done
grep -h 'first-open' out/g?.txt out/fi?.txt out/fw?.txt | cut -c1-260
# E2: three launches × two taps 5 s apart; a 4.5 s window from the first, 16 s from the second (R3)
E='t@1500,101,237;t@5000,375,422;q@5000,4500;t@10000,375,422;q@10000,16000'
for n in 1 2 3; do run e$n 40 e$n "$E"; done
grep -h 'touch-up\|held-end\|accept\|slide-start' out/e?.txt | cut -c1-200
```

**F pass:** the `[PROBE] first-open … total` is under **300 ms** on all three (slice 7's were 98–150 ms); `paginate`'s sub-span is the layout reading (slice 6: record, over 500 ms gets a ticket). **E2 pass:** release → the view run that starts the slide ≤ 516.7 ms − one frame (501–508 ms in #265); 0 frames drawn during the wait (`polls_while_held 2`); frames stop ≤ ~800 ms after the accept; the present within 516.7 ms is H1's 20 taps.

### 3.7 Optional, console only (~15 min): E1, E3, E4

None costs storage; each fills a "final pin" mark of the audit. Run them only if the clock allows.

```sh
for n in 1 2 3; do run tc$n 30 tc$n 't@1500,101,237;t@6000,328,69;q@6000,16000'; done                 # E1: the ToC open (slice 3's 0 / 0)
for n in 1 2 3; do run m$n 20 m$n 't@1500,101,237;m@8000;w@9000;m@11000'; done                          # E4: footprint with a book open, before / after a memory warning (slice 7 and 8's rows; Rune's idle-footprint trims since)
E3='t@1500,101,237'; for i in $(seq 1 20); do E3="$E3;t@$((2500 + i*1500)),375,422"; done
for i in $(seq 1 20); do E3="$E3;d@$((33000 + i*1500)),300,422,80,422,150"; done
run e4 80 e4 "$E3" OOK_PROBE_POLL=1                                                                      # E3: the slide tail on the app's own clock (slice 5: ≤ 2 frames); 20 tap turns then 20 swipes
```

## 4. What the section says

Write **"Slice 12. The device round at Rune `47afa67` (#302)"** in `docs/measurements.md` after the audit's section: the device (model, iOS version, charging), the build (`450515b` + the probe stack, Release, `OOK_DEV_BUILD`, stamp), the Rune pin, the free-space table from `out/space.log` (S0, and before and after every trace, with the rule applied and the cost against 1.5 × the estimate), every row above with its three runs (or why not), and the verdicts. Then flip the audit's **ROUND** rows to readings, close [#296](https://github.com/dimaportenko/ook/issues/296) with a comment pointing at the section, and comment on #290, #291, #292, #297 where a reading touches their budget. No real key, user book or keychain item may appear in it.

## 5. After the round (Z)

The phone doesn't go back to a Release build: [#304](https://github.com/dimaportenko/ook/issues/304) (the walk) and `docs/parity-signoff.md` expect, after this round, **a clean Debug build of the commit under test (`450515b`)** over the app, its stamp checked, and **the walk's books in the dev library**. So:

0. **Before the round, on the Mac** (the Debug build takes ~15–20 min cold): `git worktree add --detach ../ook-302-debug 450515b && cd ../ook-302-debug && cp -c -R ../ook-walk/target . && xcodegen generate --quiet --spec apps/ios/project.yml && timeout 3400 xcodebuild build -quiet -project apps/ios/Ook.xcodeproj -scheme Ook -configuration Debug -destination 'generic/platform=iOS' -derivedDataPath target/xcode-dev -allowProvisioningUpdates DEVELOPMENT_TEAM=F2MP7G7FM5` (the app lands in `target/xcode-dev/Build/Products/Debug-iphoneos/Ook.app`; a detached `450515b`, no `corpus` link, so the stamp reads `ook: 450515b` with no `-dirty`). If `main` has moved with a code change, ask the coordinator which commit the walk tests (docs-only commits don't change the binary).
1. **The walk's books into the dev library, with the probe build still installed** (`measuring-on-device.md`, "Books into the dev library itself"). First see which are there: with Ook not running, `xcrun devicectl device copy from --device $U --domain-type appDataContainer --domain-identifier $BID --source "Library/Application Support/com.dimaportenko.ook.dev/library.sqlite3" --destination out/dev-library.sqlite3` (read-only, one file; add `-wal` and `-shm` beside it if they exist) and `sqlite3 out/dev-library.sqlite3 'select id, title from books'`. The dev library held pg1661 (twice) and *The Time Machine* after #271. Then put the missing public-domain books of #304's "Before you start" in a folder, e.g. `walk-src/` (`fixtures/links.epub`, `fixtures/images.epub`, `fixtures/embedded-font.epub`, `corpus/pgimg-1342.epub`, `corpus/se-t-s-eliot-poetry.epub`, … whatever #304's iPhone line lists), copy it to `Library/Application Support/com.dimaportenko.ook.dev/probe/walk-src`, and launch with `DEVICECTL_CHILD_OOK_PROBE_IMPORT="Library/Application Support/com.dimaportenko.ook.dev/probe/walk-src" DEVICECTL_CHILD_OOK_PROBE="t@2000,44,69"` and **no** `OOK_PROBE_DIR` (the tap on Add imports them into `.dev` beside what's there; the console shows `import start <n>` and `import run ended`). Never copy a seeded `library.sqlite3` over `.dev`'s.
2. `DEVICECTL_CHILD_OOK_PROBE_CLEAN=1 timeout 8 xcrun devicectl device process launch --device $U --terminate-existing --console $BID` (removes `com.dimaportenko.ook.dev/probe`: the seeds, `walk-src` and `zz`).
3. **Install the clean Debug build over the probe build** (never uninstall): `timeout 300 xcrun devicectl device install app --device $U ../ook-302-debug/target/xcode-dev/Build/Products/Debug-iphoneos/Ook.app`, then `timeout 12 xcrun devicectl device process launch --device $U --terminate-existing --console $BID` and check the console's stamp: `ook: 450515b`, no `-dirty`.
4. `xcrun devicectl device info files --device $U --domain-type appDataContainer --domain-identifier $BID | grep "Application Support"`: no `probe/` folder is left, and no `com.dimaportenko.ook/` folder written by you. Leave Ook not running (`xcrun devicectl device info processes --device $U | grep Ook.app/Ook`; `… process terminate --pid`). The seeded dev library stays (say so in the section), with the walk's books now in it.
5. Ask the coordinator to have the user **restart the phone**, put Auto-Lock back and turn Low Power Mode off, and tell #304 the iPhone half is ready (its "Before you start" line is #303's to update).
6. Delete the `.trace` files on the Mac, then `git worktree remove ../ook-302-probe` and `../ook-302-debug` once the section is written.

## 6. Stop conditions

- An `S@` reading missing, or *available* − estimate < 5 GB before a Hitches trace: skip that trace and say so. A trace that cost over 1.5 × its estimate: stop recording (the console rows still run). A Power Profiler or App Launch trace over 1 GB: stop all traces.
- 6 Hitches traces spent: stop (the plan uses 4, with 1 in reserve).
- `Failed starting ktrace session`, "No space left on device", or an install failing with code 28: the phone is full. Stop recording, check that the library opens, tell the user.
- The phone locks (`FBSOpenApplicationErrorDomain` error 7): stop and ask the user. `CoreDeviceError` 4016: run it again.
