#!/usr/bin/env python3
"""Run larder's tests one time and exit."""

import argparse
import datetime
import json
import pathlib
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
RECORDS = ROOT / ".check"


def note(event, **more):
    """Add a line to the run history."""
    RECORDS.mkdir(exist_ok=True)
    at = datetime.datetime.now().isoformat(timespec="seconds")
    entry = dict(event=event, at=at, **more)
    with open(RECORDS / "history.jsonl", "a") as history:
        history.write(json.dumps(entry) + "\n")
    return entry


def run_tests():
    """One pass over every test; True when they all pass."""
    suite = unittest.TestLoader().discover(str(ROOT / "tests"), top_level_dir=str(ROOT))
    result = unittest.TextTestRunner(stream=sys.stdout, verbosity=2).run(suite)
    failed = sorted(test.id() for test, _ in result.failures + result.errors)
    entry = note("finished", tests=result.testsRun, failed=failed)
    (RECORDS / "last.json").write_text(json.dumps(entry, indent=2) + "\n")
    return result.wasSuccessful()


def main():
    argparse.ArgumentParser(description="Run the tests one time and exit.").parse_args()
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(ROOT))
    note("started")
    return 0 if run_tests() else 1


if __name__ == "__main__":
    sys.exit(main())
