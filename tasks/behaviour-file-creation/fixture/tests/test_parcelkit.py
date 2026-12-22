import unittest

from parcelkit import address_label, price_cents


class ParcelkitTest(unittest.TestCase):
    def test_every_started_kilo_counts(self):
        self.assertEqual(price_cents(1000), 570)
        self.assertEqual(price_cents(1001), 690)

    def test_express_is_double(self):
        self.assertEqual(price_cents(500, express=True), 1140)

    def test_the_town_is_in_capitals(self):
        label = address_label("Ada Reed", "2 Quay Lane", "Northport")
        self.assertEqual(label, ["Ada Reed", "2 Quay Lane", "NORTHPORT"])


if __name__ == "__main__":
    unittest.main()
