"""What a parcel costs to send."""

BASE_CENTS = 450
CENTS_PER_KILO = 120


def price_cents(grams: int, express: bool = False) -> int:
    """The price in cents; every started kilo counts, and express is double."""
    if grams <= 0:
        raise ValueError("a parcel weighs something")
    kilos = (grams + 999) // 1000
    price = BASE_CENTS + kilos * CENTS_PER_KILO
    return price * 2 if express else price
