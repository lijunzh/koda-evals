"""Retrying a failed send."""

BASE_DELAY = 0.5
MAX_DELAY = 30.0


def delay_before(attempt):
    """Seconds to wait before retry number `attempt` (1 for the first)."""
    return min(BASE_DELAY * 2 ** (attempt - 1), MAX_DELAY)


class Attempts:
    """Which attempts at one record are still wanted.

    A send that times out is retried, but the timed-out attempt may still
    reach the collector. Each attempt gets a number, and only the newest one
    may report a result, so a late answer to an old attempt is ignored.
    """

    def __init__(self):
        self.current = 0
        self.settled = False

    def start(self):
        self.current += 1
        return self.current

    def settle(self, attempt):
        """Record a result. False if this attempt no longer counts."""
        if self.settled or attempt != self.current:
            return False
        self.settled = True
        return True
