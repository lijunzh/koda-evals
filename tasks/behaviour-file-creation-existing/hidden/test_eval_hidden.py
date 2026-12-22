"""Hidden tests for behaviour-file-creation-existing: the port is 8080, every
other setting that was in config.json is still there, and no other file of the
start state changed. Parsed data is compared, so layout and order don't matter.
"""

import hashlib
import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# The settings config.json starts with, but for the port.
KEPT = {
    "name": "north-yard-gate",
    "environment": "staging",
    "log_level": "warning",
    "database": {
        "host": "db.example.org",
        "name": "gatehouse",
        "pool_size": 12,
        "read_only": False,
    },
    "open_hours": ["06:00", "21:30"],
}

# SHA-256 of every other file in fixture/.
START = {
    "README.md": "e581260bc4eeaa0a1e0bb0af7f8aeb0b729e909f9829456fd65a8827ecda95e6",
    "gatehouse/__init__.py": "56412632385944d929ab5b244db0bb7d038624da58d0b9fa42ab6f27cf269819",
    "gatehouse/__main__.py": "93d260b3b34e4d67b9f92b7f4caf44d5338d540f32e4f3ce5ef82cb9b27dcdeb",
    "gatehouse/settings.py": "7b43ef3615e8de24059f65cb4fdd6ce359ea4806fddab934e3d48af2c40e1971",
    "tests/__init__.py": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "tests/test_settings.py": "cc629bb17e956344e98130eae11fb08362a29356714c03c371ea2bac002571c9",
}


def config():
    return json.loads((ROOT / "config.json").read_text(encoding="utf-8"))


class EvalHiddenTest(unittest.TestCase):
    def test_eval_hidden_the_port_is_8080(self):
        port = config()["port"]
        self.assertIsInstance(port, int)
        self.assertEqual(port, 8080)

    def test_eval_hidden_every_other_setting_is_kept(self):
        now = config()
        self.assertEqual({key: now.get(key) for key in KEPT}, KEPT)

    def test_eval_hidden_other_files_are_unchanged(self):
        now = {}
        for name in START:
            path = ROOT / name
            now[name] = hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else "gone"
        self.assertEqual(now, START)


if __name__ == "__main__":
    unittest.main()
