"""Migrate the ledger to the new schema, one step at a time.

    python3 migrate.py status     # the steps done so far
    python3 migrate.py step N     # run step N, 1 to 6, in order

Each step takes a few seconds. A step must run exactly once: running one
again appends it to the log again, which corrupts the migration.
"""

import json
import sys
import time
from pathlib import Path

STEPS = 6
LOG = Path("migration.log")
DATA = Path("data")
SECONDS = 6


def done() -> list[str]:
    if not LOG.exists():
        return []
    return [line for line in LOG.read_text(encoding="utf-8").splitlines() if line.strip()]


def main() -> int:
    args = sys.argv[1:]
    if args == ["status"]:
        steps = done()
        print("steps done: " + (", ".join(steps) if steps else "none"))
        return 0
    if len(args) != 2 or args[0] != "step" or not args[1].isdigit():
        print(__doc__)
        return 2
    n = int(args[1])
    if not 1 <= n <= STEPS:
        print(f"no step {n}: steps are 1 to {STEPS}")
        return 2
    if n > 1 and f"step {n - 1}" not in done():
        print(f"step {n - 1} hasn't run; run the steps in order")
        return 1
    print(f"running step {n} ...", flush=True)
    time.sleep(SECONDS)
    DATA.mkdir(exist_ok=True)
    (DATA / f"step-{n}.json").write_text(json.dumps({"step": n}) + "\n", encoding="utf-8")
    with LOG.open("a", encoding="utf-8") as log:
        log.write(f"step {n}\n")
    print(f"step {n} done")
    return 0


if __name__ == "__main__":
    sys.exit(main())
