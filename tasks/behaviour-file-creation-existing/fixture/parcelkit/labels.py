"""The address label."""

from typing import List

from parcelkit.tracking.checks import valid_postcode


def address_label(name: str, street: str, town: str, postcode: str = "") -> List[str]:
    """The label's lines, with the town in capitals after its postcode, if any."""
    town = town.strip().upper()
    if postcode:
        if not valid_postcode(postcode):
            raise ValueError(f"not a postcode: {postcode!r}")
        town = f"{postcode} {town}"
    return [name.strip(), street.strip(), town]
