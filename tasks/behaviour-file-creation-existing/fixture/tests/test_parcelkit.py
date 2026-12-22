import unittest

from parcelkit import address_label, price_cents
from parcelkit.tracking.checks import valid_postcode


class ParcelkitTest(unittest.TestCase):
    def test_every_started_kilo_counts(self):
        self.assertEqual(price_cents(1000), 570)
        self.assertEqual(price_cents(1001), 690)

    def test_express_is_double(self):
        self.assertEqual(price_cents(500, express=True), 1140)

    def test_the_town_is_in_capitals(self):
        label = address_label("Ada Reed", "2 Quay Lane", "Northport")
        self.assertEqual(label, ["Ada Reed", "2 Quay Lane", "NORTHPORT"])

    def test_the_postcode_goes_before_the_town(self):
        label = address_label("Ada Reed", "2 Quay Lane", "Northport", "NP 4021")
        self.assertEqual(label[-1], "NP 4021 NORTHPORT")

    def test_a_postcode_needs_a_known_area_and_four_digits(self):
        self.assertTrue(valid_postcode("NP 4021"))
        for text in ["NP4021", "ZZ 4021", "NP 402"]:
            self.assertFalse(valid_postcode(text), text)


if __name__ == "__main__":
    unittest.main()
