import unittest

from lanternlog.batch import Batch


class BatchTest(unittest.TestCase):
    def test_a_full_batch_is_handed_back(self):
        batch = Batch(2)
        self.assertIsNone(batch.add({"n": 1}))
        self.assertEqual(batch.add({"n": 2}), [{"n": 1}, {"n": 2}])
        self.assertEqual(batch.take(), [])

    def test_size_must_be_positive(self):
        with self.assertRaises(ValueError):
            Batch(0)


if __name__ == "__main__":
    unittest.main()
