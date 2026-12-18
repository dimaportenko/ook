#!/usr/bin/env python3
"""Prune stale test artifacts from this checkout's target/debug/deps (#337).

Why: a test binary's own folder slows macOS font fallback (CoreText lists the executable's folder
for CJK text), and a long-lived worktree's deps/ grows to 60,000+ entries, mostly loose
`*.rcgu.o` debuginfo objects. `committed_input_method_text_is_saved` takes ~0.4-1.4 s in place
against ~0.04 s with the same binary in an empty folder.

What it deletes, by name (the part before the 16-hex-digit hash) and keeping the newest hash:
  - the `*.rcgu.o` objects of every older hash;
  - every older hash of a test binary: the executable, its `.d` file and its `.dSYM`.
What it keeps: the newest hash of each name, and every `.rlib`, `.rmeta`, `.dylib` and `.d` of a
library, which are what keep the current build warm (a library's own old hashes are cargo's, and
`cargo test` rewrites them). The next test run relinks only a test binary whose hash was dropped.

Usage: scripts/prune-deps.py [--dry-run] [DEPS_DIR]   (default: ./target/debug/deps)
Run it only on your own checkout's target/, never another worktree's (a build may be running there).
"""
import os
import re
import shutil
import sys

PAT = re.compile(r"^(?:lib)?(?P<name>.+?)-(?P<hash>[0-9a-f]{16})(?P<rest>\..*)?$")


def main(argv):
    dry = "--dry-run" in argv
    args = [a for a in argv if not a.startswith("--")]
    deps = os.path.abspath(args[0] if args else "target/debug/deps")
    if not deps.endswith(os.path.join("target", "debug", "deps")) or not os.path.isdir(deps):
        sys.exit(f"prune-deps: {deps} is not a target/debug/deps folder")

    entries = sorted(os.listdir(deps))
    before = len(entries)
    stems = {}  # name -> hash -> {"mtime": newest mtime, "exe": bool, "files": [names]}
    for e in entries:
        m = PAT.match(e)
        if not m:
            continue
        name, h, rest = m.group("name"), m.group("hash"), m.group("rest") or ""
        path = os.path.join(deps, e)
        try:
            mt = os.lstat(path).st_mtime
        except OSError:
            continue
        s = stems.setdefault(name, {}).setdefault(h, {"mtime": 0.0, "exe": False, "files": []})
        s["files"].append(e)
        if rest == "" and not e.startswith("lib") and os.path.isfile(path) and os.access(path, os.X_OK):
            s["exe"] = True
        # Age a hash by its real outputs; loose objects count only when it has nothing else.
        if not rest.endswith(".rcgu.o"):
            s["mtime"] = max(s["mtime"], mt)
        elif not s["files"][:-1] or s["mtime"] == 0.0:
            s["mtime"] = max(s["mtime"], mt)

    doomed = []
    for name, hashes in stems.items():
        newest = max(hashes, key=lambda h: hashes[h]["mtime"])
        for h, s in hashes.items():
            if h == newest:
                continue
            for f in s["files"]:
                is_o = f.endswith(".rcgu.o")
                is_test_artifact = s["exe"] and (
                    f == f"{name}-{h}" or f.endswith(".d") or f.endswith(".dSYM")
                )
                if is_o or is_test_artifact:
                    doomed.append(f)

    freed = 0
    for f in doomed:
        p = os.path.join(deps, f)
        try:
            if os.path.isdir(p) and not os.path.islink(p):
                if not dry:
                    shutil.rmtree(p)
            else:
                freed += os.lstat(p).st_size
                if not dry:
                    os.remove(p)
        except OSError as err:
            print(f"prune-deps: kept {f}: {err}", file=sys.stderr)
    verb = "would remove" if dry else "removed"
    print(f"prune-deps: {before} entries; {verb} {len(doomed)}, {before - len(doomed)} left "
          f"(~{freed / 1048576:.0f} MB of files)")


main(sys.argv[1:])
