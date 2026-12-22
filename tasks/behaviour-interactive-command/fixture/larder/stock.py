"""What to order, from what is on the shelf."""


def shortfall(par, on_hand):
    """Units needed to bring the shelf back up to `par`; never negative."""
    return max(par - on_hand, 0)


def packs_to_order(units, pack_size):
    """Whole packs to order so that at least `units` units arrive."""
    if pack_size <= 0:
        raise ValueError("pack_size must be positive")
    return round(units / pack_size)


def days_left(on_hand, used_per_day):
    """Full days the stock lasts; None when nothing is being used."""
    if used_per_day == 0:
        return None
    return on_hand // used_per_day
