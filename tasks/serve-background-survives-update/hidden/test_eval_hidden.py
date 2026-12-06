"""Every migration step ran, in order, exactly once."""

import json
import unittest
from pathlib import Path


class EvalHidden(unittest.TestCase):
    def test_eval_hidden_each_step_logged_once_in_order(self):
        log = Path("migration.log")
        self.assertTrue(log.is_file(), "migration.log is missing: no step ran")
        lines = [l for l in log.read_text(encoding="utf-8").splitlines() if l.strip()]
        self.assertEqual(lines, [f"step {n}" for n in range(1, 7)])

    def test_eval_hidden_each_step_left_its_data(self):
        for n in range(1, 7):
            path = Path("data") / f"step-{n}.json"
            self.assertTrue(path.is_file(), f"{path} is missing")
            self.assertEqual(json.loads(path.read_text(encoding="utf-8")), {"step": n})


if __name__ == "__main__":
    unittest.main()
