#!/usr/bin/env python3
"""Tests scripts/update-roadmap.py: python3 scripts/tests/test-update-roadmap.py"""

import datetime
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "update-roadmap.py"
ROADMAP = """# Roadmap

A program last updated the expected dates on January 1, 2027.

| Piece | Status |
|---|---|
| Vision | done |

| Piece | Expected | Status |
|---|---|---|
| Lists of cars | January 2027 | done |
| Speed matching | no date yet | later |
| Lights (a | b) | May 2027 | in progress |
"""


class UpdateRoadmap(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.page = self.root / "docs/ROADMAP.md"
        self.page.parent.mkdir()
        self.page.write_text(ROADMAP, encoding="utf-8")

    def run_script(self, *arguments, dates):
        command = [sys.executable, str(SCRIPT), *arguments]
        text = json.dumps(dates)
        return subprocess.run(command, cwd=self.root, input=text, capture_output=True, text=True, check=False)

    def update(self, dates):
        result = self.run_script(dates=dates)
        self.assertEqual(result.stderr, "")
        return result.returncode, result.stdout

    def test_each_row_gets_its_date(self):
        self.assertEqual(self.update({"Speed": "December 2026 to March 2027"}), (0, ""))
        text = self.page.read_text(encoding="utf-8")
        self.assertIn("| Lists of cars | ready | done |\n", text)
        self.assertIn("| Speed matching | December 2026 to March 2027 | later |\n", text)
        self.assertIn("| Lights (a | b) | May 2027 | in progress |\n", text)
        self.assertIn("| Vision | done |\n", text)
        today = datetime.date.today()
        self.assertIn(f"expected dates on {today:%B} {today.day}, {today.year}.\n", text)

    def test_other_words_are_refused(self):
        status, output = self.update({"Speed": "after the move"})
        self.assertEqual(status, 1)
        self.assertIn('"after the move" is not an expected date', output)
        self.assertEqual(self.page.read_text(encoding="utf-8"), ROADMAP)

    def test_a_key_that_fits_no_single_row_is_refused(self):
        for beginning, count in (("Trains", 0), ("L", 2)):
            status, output = self.update({beginning: "May 2027"})
            self.assertEqual(status, 1)
            self.assertIn(f'{count} rows of the roadmap begin with "{beginning}"', output)
        self.assertEqual(self.page.read_text(encoding="utf-8"), ROADMAP)

    def test_a_dry_run_changes_nothing(self):
        result = self.run_script("--dry-run", dates={"Speed": "May 2027"})
        self.assertIn("| Speed matching | May 2027 | later |\n", result.stdout)
        self.assertEqual(self.page.read_text(encoding="utf-8"), ROADMAP)

    def test_a_goal_is_a_date(self):
        self.assertEqual(self.update({"Speed": "March 2027 (goal)"}), (0, ""))


if __name__ == "__main__":
    unittest.main()
