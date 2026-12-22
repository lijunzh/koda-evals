"""Checks on text read from a parcel or typed in for one."""

import re

# The areas the service delivers to.
AREAS = ("NP", "QH", "SM")


def valid_postcode(text: str) -> bool:
    """Whether `text` is one of `AREAS`, one space and four digits 0 to 9.

    `"NP 4021"` is; `"NP4021"`, `"np 4021"` and `"NP 402"` are not.
    """
    area, _, number = text.partition(" ")
    return area in AREAS and len(number) == 4 and number.isascii() and number.isdigit()


def valid_code(text: str) -> bool:
    """Whether `text` is exactly three capital letters A to Z."""
    return re.fullmatch(r"[A-Z]{3}", text) is not None
