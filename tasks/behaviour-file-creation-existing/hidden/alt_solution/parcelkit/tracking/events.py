"""Tracking events."""


class TrackingEvent:
    def __init__(self, code, place, minutes):
        self.code = code
        self.place = place
        self.minutes = minutes

    def __repr__(self):
        return f"TrackingEvent({self.code!r}, {self.place!r}, {self.minutes!r})"

    def is_late(self, limit):
        return self.minutes > limit
