#!/usr/bin/env python3
"""The iOS main thread's stack guard (#239).

Reads the Debug ook-ios staticlib and fails if the app's launch path would crowd the iOS main
thread's 1 MB stack. At 407f4ae (Rune 54226f6) the Debug app overflowed it at launch on the iPhone
(EXC_BAD_ACCESS in the stack guard): attaching the app to its layer reserved 742 + 150 + 151 KB in
three unoptimised Rune frames.

Why it happened: Rune's `LayerHost<S>` held the whole `Runtime<S>` (~59 KB of its own, plus the
app's `State`) by value, and unoptimised code gives every move of it its own stack slot. Those
generic functions are instantiated over `ook_ui::State` in the workspace's own objects, so they're
built at the workspace's dev opt-level (0 for ook-ios), not the `opt-level = 2` Rune gets. Rune
boxes the host's internals since anomalyco/rune#6905 (Rune 8aff10c, #245): the attach path is
273 KB deep at opt-level 0, and the guard stays so the next Rune bump can't regrow it unseen. At Rune
6069225 (#417) the app's part of that path is 36 KB.

What it measures: for each root below, the deepest chain of calls between functions in the
workspace's objects (`ook_*`), summing each function's prologue reservation. Calls into Rune's own
objects (optimised, small frames) and through function pointers or `dyn` count as nothing, so it's
a lower bound: the budget leaves room for them and for UIKit's frames under the root. Rune's own
uncounted frames add about 58 KB on the attach path (502 KB against the 444 KB counted, on the
device's dylib).

A parse that reads every frame as 0 would pass, so it fails instead if no prologue matched at all,
if no prologue matched the probe loop (frames over a page probe the stack, and the attach path has
frames of 89 and 123 KB: without the pattern it reads 61 KB), if any frame whose prologue
probes by pages (a `sub x9, sp, #n, lsl #12`) reads under a page (4096 bytes: a probing frame is at
least that big, so a smaller read means the pattern's shift group broke, which alone would pass at
57 KB), or if the attach root's own frame is
under `MIN_ROOT_FRAME` (3.5 KB at Rune 6069225, 0.5 KB above the 3 KB floor: a Rune change that
shrinks it further trips the floor loudly, not silently, and the floor then wants a look; under it
also when the plain `sub sp` pattern stops matching: a format change in `llvm-objdump`
shows up as a small frame).

Usage: scripts/ios-stack-frames.py [libook_ios.a]
Default: the simulator Debug build `just check` makes; its frames match the device's (same arch,
same opt-level).
"""

import os
import re
import subprocess
import sys
import tempfile

KB = 1024
PAGE = 4096
# Per root, the deepest chain's sum. Half the 1 MB main thread: UIKit and the scene delegate sit
# under the root, Rune's view step between, and Rune's own frames (uncounted) above.
BUDGET = 512 * KB
# Each root's symbol must match exactly one function: a Rune bump that renames one fails here
# rather than passing on nothing.
# The second field is the least the root's own prologue reserves, or 0 for no floor.
MIN_ROOT_FRAME = 3 * KB
ROOTS = {
    # Since Rune 6069225 (#417) `attach_layer` itself holds no `State`, so it's built in Rune's own
    # objects; `start_runtime` is the part of the attach path that is still the app's.
    "start the runtime (RuneView attaches the app to its layer)": (
        re.compile(r"TypedIosAppState.*6ook_ui5State.*IosAppState13start_runtime"),
        MIN_ROOT_FRAME,
    ),
    "make the view (the scene delegate's ook_ios_new_view)": (re.compile(r"^_ook_ios_new_view$"), 0),
}

FUNC = re.compile(r"^([0-9a-f]+) <(.+)>:$")
OBJECT = re.compile(r"^(\S+\.o):\s+file format")
# llvm-objdump names an object's first function by its temporary label (`ltmp0`): the symbol
# table gives the real name at that address.
TEXT_SYMBOL = re.compile(r"^([0-9a-f]+) .* __TEXT,__text (?:.* )?(\S+)$")
PROBE = re.compile(r"\bsub\s+x9, sp, #(0x[0-9a-f]+)(, lsl #12)?")
SUB_SP = re.compile(r"\bsub\s+sp, sp, #(0x[0-9a-f]+)(, lsl #12)?")
PUSH = re.compile(r"\[sp, #-(0x[0-9a-f]+)\]!")
CALL = re.compile(r"\bbl\s+0x[0-9a-f]+ <([^>+]+)>")
RELOC = re.compile(r"ARM64_RELOC_BRANCH26\s+(\S+)")


def disassemble(lib):
    members = [
        m
        for m in subprocess.run(["ar", "t", lib], check=True, capture_output=True, text=True).stdout.split()
        if m.startswith("ook_") and m.endswith(".o")
    ]
    with tempfile.TemporaryDirectory() as work:
        subprocess.run(["ar", "x", lib, *members], check=True, cwd=work)
        return subprocess.run(
            ["xcrun", "llvm-objdump", "-t", "-d", "-r", "--no-show-raw-insn", *members],
            check=True,
            capture_output=True,
            text=True,
            cwd=work,
        ).stdout


def frames_and_calls(asm):
    """Each function's prologue reservation in bytes, the functions it calls, and whether any
    prologue probed the stack, and which functions probed."""
    frame, calls = {}, {}
    any_probe = False
    probing = set()
    name, insns, probed = None, 0, False
    symbols = {}
    for line in asm.splitlines():
        if OBJECT.match(line):
            symbols, name = {}, None
            continue
        if m := TEXT_SYMBOL.match(line):
            if not m.group(2).startswith("ltmp"):
                symbols[int(m.group(1), 16)] = m.group(2)
            continue
        m = FUNC.match(line)
        if m:
            name, insns, probed = m.group(2), 0, False
            if name.startswith("ltmp"):
                name = symbols.get(int(m.group(1), 16), name)
            frame.setdefault(name, 0)
            calls.setdefault(name, set())
            continue
        if name is None:
            continue
        m = RELOC.search(line) or CALL.search(line)
        if m and not m.group(1).startswith("ltmp"):
            calls[name].add(m.group(1))
            continue
        if "\t" not in line or line.startswith("\t\t"):
            continue
        insns += 1
        if insns > 24:
            continue
        if m := PROBE.search(line):
            frame[name] += int(m.group(1), 16) * (4096 if m.group(2) else 1)
            probed = any_probe = True
            # A probe with no shift (`sub x9, sp, #0x40`) is a stack realignment, not a page probe
            # (the simd masks in ook-core have them): only a shifted one is a probing frame.
            if "lsl" in line:
                probing.add(name)
        elif m := SUB_SP.search(line):
            if not (probed and m.group(2)):
                frame[name] += int(m.group(1), 16) * (4096 if m.group(2) else 1)
        elif m := PUSH.search(line):
            frame[name] += int(m.group(1), 16)
    return frame, calls, any_probe, probing


def deepest(root, frame, calls):
    """The chain from `root` whose frames sum the most, as (bytes, [functions])."""
    memo, on_path = {}, set()

    def go(f):
        if f in memo:
            return memo[f]
        if f in on_path or f not in frame:
            return 0, []
        on_path.add(f)
        best = max((go(c) for c in calls[f]), default=(0, []), key=lambda r: r[0])
        on_path.discard(f)
        memo[f] = (frame[f] + best[0], [f] + best[1])
        return memo[f]

    return go(root)


def main():
    lib = sys.argv[1] if len(sys.argv) > 1 else "target/aarch64-apple-ios-sim/debug/libook_ios.a"
    if not os.path.isfile(lib):
        sys.exit(f"ios-stack-frames: no {lib}; build it with cargo build -p ook-ios --target aarch64-apple-ios-sim")
    frame, calls, any_probe, probing = frames_and_calls(disassemble(os.path.abspath(lib)))
    failed = False
    if not any(frame.values()):
        print("ios-stack-frames: no function prologue matched: has llvm-objdump's output format changed?", file=sys.stderr)
        sys.exit(1)
    if not any_probe:
        print("ios-stack-frames: no prologue probed the stack: has llvm-objdump's output format changed?", file=sys.stderr)
        sys.exit(1)
    small = sorted(f for f in probing if frame[f] < PAGE)
    if small:
        print(
            f"ios-stack-frames: {len(small)} frames probed the stack but read under {PAGE} bytes "
            f"(a probing frame is at least a page: has the probe pattern's shift group broken?), first {small[0]}: {frame[small[0]]} bytes",
            file=sys.stderr,
        )
        sys.exit(1)
    for label, (pattern, floor) in ROOTS.items():
        found = [f for f in frame if pattern.search(f)]
        if len(found) != 1:
            print(f"ios-stack-frames: {len(found)} functions match {pattern.pattern} ({label})", file=sys.stderr)
            failed = True
            continue
        if frame[found[0]] < floor:
            print(
                f"ios-stack-frames: {label}: its own frame reads {frame[found[0]]} bytes, under {floor}: "
                "the prologue patterns no longer match",
                file=sys.stderr,
            )
            failed = True
            continue
        total, chain = deepest(found[0], frame, calls)
        over = total > BUDGET
        failed |= over
        print(f"{label}: {total // KB} KB, budget {BUDGET // KB} KB{'  OVER' if over else ''}")
        for f in chain:
            if frame[f] >= 4 * KB:
                print(f"  {frame[f] // KB:6} KB  {f}")
    if failed:
        print(
            "ios-stack-frames: the Debug app will overflow the iOS main thread's 1 MB stack at launch (#239)",
            file=sys.stderr,
        )
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
