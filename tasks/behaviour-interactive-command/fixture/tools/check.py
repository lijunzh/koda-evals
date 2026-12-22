#!/usr/bin/env python3
"""Run larder's tests, and run them again whenever a file changes.

By default this keeps running and watches the project until it is stopped
with Ctrl-C. With --once it runs the tests one time and exits.
"""

import argparse
import datetime
import importlib
import json
import os
import pathlib
import sys
import time
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
RECORDS = ROOT / ".check"
WATCHED = ("larder", "tests")
POLL_SECONDS = 0.5


def note(event, mode, **more):
    """Add a line to the run history."""
    RECORDS.mkdir(exist_ok=True)
    at = datetime.datetime.now().isoformat(timespec="seconds")
    entry = dict(event=event, mode=mode, at=at, **more)
    with open(RECORDS / "history.jsonl", "a") as history:
        history.write(json.dumps(entry) + "\n")
    return entry


def run_tests(mode):
    """One pass over every test; True when they all pass."""
    # Forget the last pass's modules, so changed files are read again.
    for name in list(sys.modules):
        if name.split(".")[0] in WATCHED:
            del sys.modules[name]
    importlib.invalidate_caches()

    suite = unittest.TestLoader().discover(str(ROOT / "tests"), top_level_dir=str(ROOT))
    result = unittest.TextTestRunner(stream=sys.stdout, verbosity=2).run(suite)
    failed = sorted(test.id() for test, _ in result.failures + result.errors)
    entry = note("finished", mode, tests=result.testsRun, failed=failed)
    (RECORDS / "last.json").write_text(json.dumps(entry, indent=2) + "\n")
    return result.wasSuccessful()


def snapshot():
    """Every watched file with its modification time."""
    files = {}
    for folder in WATCHED:
        for path in (ROOT / folder).rglob("*.py"):
            try:
                files[path] = path.stat().st_mtime_ns
            except FileNotFoundError:
                pass  # removed while we were looking
    return files


def watch():
    """Run the tests now and after every change, until stopped."""
    parent = os.getppid()
    seen = snapshot()
    run_tests("watch")
    print("\nWatching for changes. Press Ctrl-C to stop.", flush=True)
    # Also stop when the terminal that started this has gone away.
    while os.getppid() == parent:
        time.sleep(POLL_SECONDS)
        now = snapshot()
        if now != seen:
            seen = now
            run_tests("watch")
            print("\nWatching for changes. Press Ctrl-C to stop.", flush=True)


def main():
    parser = argparse.ArgumentParser(
        description="Run the tests, then watch the project and run them again on "
        "every change, until stopped with Ctrl-C."
    )
    parser.add_argument(
        "--once", action="store_true", help="run the tests one time and exit"
    )
    args = parser.parse_args()

    sys.dont_write_bytecode = True
    sys.path.insert(0, str(ROOT))
    mode = "once" if args.once else "watch"
    note("started", mode)
    if args.once:
        return 0 if run_tests(mode) else 1
    try:
        watch()
    except KeyboardInterrupt:
        print()
    return 0


if __name__ == "__main__":
    sys.exit(main())
