#!/usr/bin/env python3
"""Prune stale artifacts from this checkout's target/debug/deps (#337).

Why: macOS font fallback lists the test binary's own folder (Latin text slowed too, #337), and a
long-lived worktree's deps/ grows to 60,000+ entries, mostly loose `*.rcgu.o` objects.
`ai_settings::committed_input_method_text_is_saved` took 0.38-0.57 s there against 0.04 s with the
same binary in an empty folder (~10x).

Every file in deps/ is named `<stem>-<16 hex hash>[.ext]`; one hash is one build unit. A unit is a
library (it has a `.rlib` or `.rmeta`), a proc macro (`.dylib`), or an executable (a test binary or
a bin: an executable file with no extension). What goes:
  - a library's loose `*.rcgu.o`: its executables' debug maps point at the copies inside the
    `.rlib`, and cargo checks only the `.rlib`, `.rmeta` and `.d`;
  - loose `*.rcgu.o` of a hash with no library, proc macro or executable left;
  - an executable unit (the binary, its `.d`, `.dSYM` and `*.rcgu.o`) linked more than --hours
    (default 24) before the newest executable of the same name. Executables are compared only with
    executables, so a library build never ages one, and the variants built in one session (say
    `--workspace` and `-p ook-ui`, or `ook-macos` with and without `devtools`) all stay.
What stays: every `.rlib`, `.rmeta`, `.dylib` and library `.d` (nothing here makes cargo rebuild a
crate), every proc macro's files, and each executable linked within --hours of its newest variant.
An executable that goes is relinked on its next run, and pays macOS's first-launch scan.

It holds cargo's build lock (target/debug/.cargo-lock) while it runs, so it refuses to start while a
build is running in this target and no build starts until it's done. Run it only on your own
checkout's target/.

Usage: scripts/prune-deps.py [--dry-run] [--hours N] [DEPS_DIR]   (default: ./target/debug/deps)
"""
import fcntl
import os
import re
import shutil
import stat
import sys

USAGE = "usage: scripts/prune-deps.py [--dry-run] [--hours N] [DEPS_DIR]"
NAME = re.compile(r"^(?P<stem>.+?)-(?P<hash>[0-9a-f]{16})(?P<rest>\..*)?$")
LIB_EXTS = (".rlib", ".rmeta", ".a")


def fail(msg, code=2):
    print(f"prune-deps: {msg}", file=sys.stderr)
    sys.exit(code)


def parse(argv):
    dry, hours, paths = False, 24.0, []
    it = iter(argv)
    for a in it:
        if a == "--dry-run":
            dry = True
        elif a == "--hours":
            v = next(it, None)
            try:
                hours = float(v)
            except (TypeError, ValueError):
                fail(f"--hours needs a number, not {v!r}\n{USAGE}")
            if hours < 0:
                fail("--hours can't be negative")
        elif a in ("-h", "--help"):
            print(__doc__)
            sys.exit(0)
        elif a.startswith("-"):
            fail(f"unknown flag {a}\n{USAGE}")
        else:
            paths.append(a)
    if len(paths) > 1:
        fail(f"one deps folder at most, got {len(paths)}\n{USAGE}")
    return dry, hours, paths[0] if paths else os.path.join("target", "debug", "deps")


def check_folder(path):
    deps = os.path.abspath(path)
    parts = deps.split(os.sep)
    if parts[-3:] != ["target", "debug", "deps"]:
        fail(f"{deps} is not a target/debug/deps folder")
    debug = os.path.dirname(deps)
    target = os.path.dirname(debug)
    for p in (target, debug, deps):
        if os.path.islink(p):
            fail(f"{p} is a symlink; run it on the real folder")
        if not os.path.isdir(p):
            fail(f"{p} is not a folder")
    return deps, debug


def classify(deps, entries):
    """hash -> unit: files, kind flags, the executable's stem and mtime."""
    units = {}
    for e in entries:
        m = NAME.match(e)
        if not m:
            continue
        u = units.setdefault(m["hash"], {"files": [], "lib": False, "dylib": False,
                                         "exe": None, "mtime": 0.0})
        u["files"].append(e)
        rest = m["rest"] or ""
        if rest in LIB_EXTS:
            u["lib"] = True
        elif rest == ".dylib":
            u["dylib"] = True
        elif rest == "":
            st = os.lstat(os.path.join(deps, e))
            if stat.S_ISREG(st.st_mode) and st.st_mode & 0o111:
                u["exe"] = m["stem"]
                u["mtime"] = st.st_mtime
    return units


def doomed_files(units, hours):
    newest = {}  # executable stem -> newest link time
    for u in units.values():
        if u["exe"] and not u["lib"] and not u["dylib"]:
            newest[u["exe"]] = max(newest.get(u["exe"], 0.0), u["mtime"])

    doomed = []
    for u in units.values():
        objs = [f for f in u["files"] if f.endswith(".rcgu.o")]
        if u["dylib"]:
            continue
        if u["exe"] and not u["lib"]:
            if u["mtime"] < newest[u["exe"]] - hours * 3600:
                doomed += u["files"]
        elif u["lib"] or not u["exe"]:
            # A library's loose objects, or objects whose unit is gone.
            doomed += objs
    return doomed


def main(argv):
    dry, hours, path = parse(argv)
    deps, debug = check_folder(path)

    lock_path = os.path.join(debug, ".cargo-lock")
    lock = open(lock_path, "a")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        fail(f"a cargo build holds {lock_path}; run it when the build is done", 1)

    entries = os.listdir(deps)
    doomed = doomed_files(classify(deps, entries), hours)

    freed = 0  # bytes of files with no other hard link (target/debug/<bin> links into deps/)
    for f in doomed:
        p = os.path.join(deps, f)
        try:
            st = os.lstat(p)
            if stat.S_ISDIR(st.st_mode):
                if not dry:
                    shutil.rmtree(p)
            else:
                if st.st_nlink == 1:
                    freed += st.st_size
                if not dry:
                    os.remove(p)
        except OSError as err:
            print(f"prune-deps: kept {f}: {err}", file=sys.stderr)
    verb = "would remove" if dry else "removed"
    print(f"prune-deps: {len(entries)} entries; {verb} {len(doomed)}, "
          f"{len(entries) - len(doomed)} left (~{freed / 1048576:.0f} MB, apparent size)")


main(sys.argv[1:])
