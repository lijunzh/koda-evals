"""What happened to a parcel on its way."""

from dataclasses import dataclass


@dataclass(frozen=True)
class TrackingEvent:
    """One scan of a parcel, `minutes` after pickup."""

    code: str
    place: str
    minutes: int

    def is_late(self, limit: int) -> bool:
        return self.minutes > limit
