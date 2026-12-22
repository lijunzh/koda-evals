import unittest

from larder.units import show_grams, to_grams


class ToGrams(unittest.TestCase):
    def test_kilograms(self):
        self.assertEqual(to_grams("2.5 kg"), 2500)

    def test_grams(self):
        self.assertEqual(to_grams("300 g"), 300)


class ShowGrams(unittest.TestCase):
    def test_switches_to_kilograms_at_a_thousand(self):
        self.assertEqual(show_grams(999), "999 g")
        self.assertEqual(show_grams(1500), "1.5 kg")
