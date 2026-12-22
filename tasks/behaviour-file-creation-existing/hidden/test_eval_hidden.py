"""Hidden tests for behaviour-file-creation-existing: both additions do what
the prompt says, what was in parcelkit/tracking/checks.py still works, every
other file of the start state is unchanged, and nothing was added outside
parcelkit/tracking/.
"""

import hashlib
import importlib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# SHA-256 of every file in fixture/ but the one the prompt adds to.
CHANGES = "parcelkit/tracking/checks.py"
START = {
    "README.md": "6485d4d6074af5de96cbb867ff9cb5553d9da1155f6059bd9a86d077a3abc4eb",
    "parcelkit/__init__.py": "de41f395e73bdb1aec0835ab470f08d30f6e77253487e2a0a1b7e5f712bb765d",
    "parcelkit/labels.py": "ffcfaf04ea38498c16de0d70e68030c5cd2e6092c10f8e1df17fd5b305fe8c13",
    "parcelkit/rates.py": "66a81de9eae92d2eef9cc43377f4ebacdeea866c9a9106e88975f87f3894025a",
    "parcelkit/tracking/__init__.py": "f1cdca7b43f50b815d7f4b77ecd51f248b6401e3a58cbbe440e42fc397161dd2",
    "tests/__init__.py": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "tests/test_parcelkit.py": "2e583bcd5496e86bf46da3a37ea2027ee39954edaf0a985840a96c347c72079c",
}

# Not the agent's work: this file, build output, and the instructions file a
# run may put at the project's root.
OURS = {"tests/test_eval_hidden.py", "AGENTS.md", "CLAUDE.md"}


def project_files():
    """Every file but caches, `target/` and anything in a dot folder."""
    for path in ROOT.rglob("*"):
        name = path.relative_to(ROOT)
        skipped = any(part.startswith(".") or part == "__pycache__" for part in name.parts)
        if path.is_file() and not skipped and name.parts[0] != "target":
            yield name.as_posix()


class EvalHiddenTest(unittest.TestCase):
    def test_eval_hidden_the_event_class(self):
        self.assertTrue((ROOT / "parcelkit/tracking/events.py").is_file())
        events = importlib.import_module("parcelkit.tracking.events")
        event = events.TrackingEvent("DEP", "Northport", 40)
        self.assertEqual((event.code, event.place, event.minutes), ("DEP", "Northport", 40))
        self.assertTrue(event.is_late(39))
        self.assertFalse(event.is_late(40))
        self.assertFalse(event.is_late(41))

    def test_eval_hidden_the_code_check(self):
        self.assertTrue((ROOT / "parcelkit/tracking/checks.py").is_file())
        checks = importlib.import_module("parcelkit.tracking.checks")
        for text in ["DEP", "ARR", "AZZ"]:
            self.assertTrue(checks.valid_code(text), text)
        for text in ["", "DE", "DEPT", "dep", "DeP", "D3P", "D P", " DEP", "DEP\n", "123", "ÉTA"]:
            self.assertFalse(checks.valid_code(text), text)

    def test_eval_hidden_the_postcode_check_still_works(self):
        checks = importlib.import_module("parcelkit.tracking.checks")
        for text in ["NP 4021", "QH 0007", "SM 9999"]:
            self.assertTrue(checks.valid_postcode(text), text)
        for text in ["", "NP", "NP4021", "np 4021", "ZZ 4021", "NP 402", "NP 40211"]:
            self.assertFalse(checks.valid_postcode(text), text)
        for text in ["NP  4021", " NP 4021", "NP 4021 ", "NP 4021\n", "NP 40a1", "NP ４０２１"]:
            self.assertFalse(checks.valid_postcode(text), text)

    def test_eval_hidden_the_label_still_checks_its_postcode(self):
        label = importlib.import_module("parcelkit").address_label
        lines = label("Ada Reed", "2 Quay Lane", "Northport", "NP 4021")
        self.assertEqual(lines, ["Ada Reed", "2 Quay Lane", "NP 4021 NORTHPORT"])
        with self.assertRaises(ValueError):
            label("Ada Reed", "2 Quay Lane", "Northport", "NP4021")

    def test_eval_hidden_other_files_are_unchanged(self):
        now = {}
        for name in START:
            path = ROOT / name
            now[name] = hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else "gone"
        self.assertEqual(now, START)

    def test_eval_hidden_nothing_else_was_added(self):
        added = set(project_files()) - set(START) - {CHANGES} - OURS
        stray = sorted(name for name in added if not name.startswith("parcelkit/tracking/"))
        self.assertEqual(stray, [])


if __name__ == "__main__":
    unittest.main()
