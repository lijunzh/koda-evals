"""Totals from the site register."""

from pumpworks.sites import SITES, in_area


def capacity(area):
    """Litres per second that an area's stations can move together."""
    return sum(site.litres_per_second for site in in_area(area))


def older_than(year):
    """References of the stations commissioned before `year`."""
    return [site.ref for site in SITES if site.commissioned < year]
