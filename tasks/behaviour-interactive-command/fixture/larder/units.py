"""Weights as the suppliers write them."""

GRAMS = {"g": 1, "kg": 1000}


def to_grams(text):
    """`"2.5 kg"` or `"300 g"` as a whole number of grams."""
    amount, unit = text.split()
    return int(round(float(amount) * GRAMS[unit]))


def show_grams(grams):
    """Grams as a label: kilograms from 1000 g up."""
    if grams >= 1000:
        return f"{grams / 1000:g} kg"
    return f"{grams} g"
