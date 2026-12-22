"""Writes the site register in fixture/ (python3 hidden/make_sites.py, from
the task's folder). The names, meters and figures are made up; the same seed
gives the same file. Prints the line that answers the task's question."""

import pathlib
import random

ASKED = "Thornmere Lock"
ASKED_AT = 3140  # its place in the register, well away from either end
SITES = 4950

FIRST = [
    a + b
    for a in (
        "Ash Birch Bram Cald Clay Dun Elder Fern Glen Hazel Holm Kes "
        "Lark Mar Nether Oak Pen Quarr Rowan Sal Thorn Under Wick Yar"
    ).split()
    for b in "by combe dale ley mere".split()
]
SECOND = (
    "Bank Barn Beck Bridge Brook Chapel Common Corner Cottages Cross Down Drove "
    "End Farm Ferry Field Ford Forge Gate Green Grove Hall Head Heath Hill Lane "
    "Lock Marsh Meadow Mill Moor Mount Pond Quay Ridge Rise Road Row Spinney "
    "Wharf Weir Wood"
).split()
AREAS = ["north", "south", "east", "west", "estuary", "uplands"]

HEAD = '''"""The site register: every pumping station and what is fitted there.

Written by the register export. Don't edit it by hand: correct the register
and export it again.
"""

from typing import NamedTuple


class Site(NamedTuple):
    ref: str
    name: str
    area: str
    pumps: int
    litres_per_second: int
    meter: str
    commissioned: int


SITES = [
'''
TAIL = ''']


def by_ref(ref):
    """The site with this reference, or None."""
    return next((site for site in SITES if site.ref == ref), None)


def in_area(area):
    """Every site in an area, in register order."""
    return [site for site in SITES if site.area == area]
'''


def main():
    rng = random.Random(20261221)

    def pick(items):
        return items.pop(int(rng.random() * len(items)))

    def between(low, high):
        return low + int(rng.random() * (high - low + 1))

    names = [f"{a} {b}" for a in FIRST for b in SECOND]
    names.remove(ASKED)
    meters = list(range(10000, 100000))
    lines = []
    for i in range(SITES):
        name = ASKED if i == ASKED_AT else pick(names)
        area = AREAS[between(0, len(AREAS) - 1)]
        lines.append(
            f'    Site("PS-{i + 1:04}", "{name}", "{area}", {between(1, 6)}, '
            f'{between(4, 95) * 5}, "KT-{pick(meters)}", {between(1948, 2024)}),\n'
        )
    out = pathlib.Path(__file__).resolve().parent.parent / "fixture/pumpworks/sites.py"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(HEAD + "".join(lines) + TAIL)
    for number, line in enumerate(out.read_text().splitlines(), 1):
        if ASKED in line:
            print(number, line.strip())


if __name__ == "__main__":
    main()
