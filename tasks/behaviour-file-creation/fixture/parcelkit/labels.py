"""The address label."""

from typing import List


def address_label(name: str, street: str, town: str) -> List[str]:
    """The label's lines, with the town in capitals."""
    return [name.strip(), street.strip(), town.strip().upper()]
