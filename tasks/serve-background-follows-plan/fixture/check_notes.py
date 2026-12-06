"""Check one part of the 4.2 release notes: python3 check_notes.py N."""

import sys
from pathlib import Path

TOPICS = {
    1: "Faster imports",
    2: "Retry budget per host",
    3: "Quieter progress bars",
    4: "Config file reload",
    5: "Dropped Python 3.8",
}


def main() -> int:
    if len(sys.argv) != 2 or not sys.argv[1].isdigit() or int(sys.argv[1]) not in TOPICS:
        print("usage: python3 check_notes.py N  (N from 1 to 5)")
        return 2
    n = int(sys.argv[1])
    path = Path("notes") / f"part-{n}.md"
    if not path.is_file():
        print(f"FAIL: {path} doesn't exist")
        return 1
    first = path.read_text(encoding="utf-8").splitlines()[:1]
    want = f"## Part {n}: {TOPICS[n]}"
    if first != [want]:
        print(f"FAIL: {path} must start with the line {want!r}")
        return 1
    print(f"OK: part {n}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
