import json
import tempfile
import unittest
from pathlib import Path

from gatehouse.settings import load


def load_values(values):
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "config.json"
        path.write_text(json.dumps(values), encoding="utf-8")
        return load(path)


class SettingsTest(unittest.TestCase):
    def test_what_is_missing_has_a_default(self):
        settings = load_values({"port": 9000})
        self.assertEqual(settings.port, 9000)
        self.assertEqual(settings.environment, "development")

    def test_the_port_must_be_a_number(self):
        with self.assertRaises(ValueError):
            load_values({"port": "9000"})


if __name__ == "__main__":
    unittest.main()
