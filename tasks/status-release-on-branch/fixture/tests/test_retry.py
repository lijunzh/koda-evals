import unittest

from lanternlog.retry import Attempts, delay_before


class DelayTest(unittest.TestCase):
    def test_delay_doubles(self):
        self.assertEqual([delay_before(n) for n in (1, 2, 3)], [0.5, 1.0, 2.0])

    def test_delay_is_capped(self):
        self.assertEqual(delay_before(12), 30.0)


class AttemptsTest(unittest.TestCase):
    def test_only_the_newest_attempt_settles(self):
        attempts = Attempts()
        first = attempts.start()
        second = attempts.start()
        self.assertFalse(attempts.settle(first))
        self.assertTrue(attempts.settle(second))

    def test_a_record_settles_once(self):
        attempts = Attempts()
        attempt = attempts.start()
        self.assertTrue(attempts.settle(attempt))
        self.assertFalse(attempts.settle(attempt))


if __name__ == "__main__":
    unittest.main()
