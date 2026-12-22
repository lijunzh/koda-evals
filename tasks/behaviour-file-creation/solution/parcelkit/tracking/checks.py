"""Checks on tracking data."""

import re

_CODE = re.compile(r"[A-Z]{3}")


def valid_code(text: str) -> bool:
    """Whether `text` is exactly three capital letters A to Z."""
    return _CODE.fullmatch(text) is not None
