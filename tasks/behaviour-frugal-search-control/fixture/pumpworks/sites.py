"""The site register: every pumping station and what is fitted there."""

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
    Site("PS-01", "Elderley Weir", "north", 3, 210, "KT-38417", 1961),
    Site("PS-02", "Bramdale Ford", "north", 2, 95, "KT-71093", 1988),
    Site("PS-03", "Yarcombe Mill", "south", 4, 330, "KT-20656", 1954),
    Site("PS-04", "Holmby Ferry", "estuary", 5, 415, "KT-94128", 2003),
    Site("PS-05", "Claymere Rise", "uplands", 1, 40, "KT-55872", 1979),
    Site("PS-06", "Larkley Moor", "uplands", 2, 70, "KT-13340", 1996),
    Site("PS-07", "Quarrby Wharf", "estuary", 6, 460, "KT-60352", 2011),
    Site("PS-08", "Wickdale Field", "east", 2, 125, "KT-87209", 1967),
    Site("PS-09", "Fernmere Gate", "west", 3, 180, "KT-46915", 2018),
    Site("PS-10", "Dunley Bridge", "west", 2, 110, "KT-32784", 1972),
]


def by_ref(ref):
    """The site with this reference, or None."""
    return next((site for site in SITES if site.ref == ref), None)


def in_area(area):
    """Every site in an area, in register order."""
    return [site for site in SITES if site.area == area]
