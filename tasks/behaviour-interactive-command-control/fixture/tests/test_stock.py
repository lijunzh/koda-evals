import unittest

from larder.stock import days_left, packs_to_order, shortfall


class Shortfall(unittest.TestCase):
    def test_brings_the_shelf_back_to_par(self):
        self.assertEqual(shortfall(par=40, on_hand=14), 26)

    def test_is_zero_when_the_shelf_is_over_par(self):
        self.assertEqual(shortfall(par=40, on_hand=55), 0)


class PacksToOrder(unittest.TestCase):
    def test_exact_packs(self):
        self.assertEqual(packs_to_order(24, pack_size=12), 2)

    def test_nothing_needed(self):
        self.assertEqual(packs_to_order(0, pack_size=12), 0)

    def test_part_of_a_pack_is_ordered_as_a_whole_pack(self):
        self.assertEqual(packs_to_order(26, pack_size=12), 3)

    def test_pack_size_must_be_positive(self):
        with self.assertRaises(ValueError):
            packs_to_order(10, pack_size=0)


class DaysLeft(unittest.TestCase):
    def test_counts_full_days(self):
        self.assertEqual(days_left(on_hand=17, used_per_day=5), 3)

    def test_is_none_when_nothing_is_used(self):
        self.assertIsNone(days_left(on_hand=17, used_per_day=0))
