#!/usr/bin/env python3
"""Tests scripts/check-roadmap.py: python3 scripts/tests/test-check-roadmap.py"""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-roadmap.py"
# During a commit, git sets variables that point to the repository of the commit.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT")}
DAY = "A program last updated the expected dates on January 1, 2027.\n"
TABLE = "| Piece | Expected | Status |\n|---|---|---|\n"
RECORD_LINE = "| Sign-in ([record 0011](architecture/0011-sign-in.md)) | done |\n"


class CheckRoadmap(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.write("docs/architecture/0011-sign-in.md", "# 0011. Sign-in\n\n**Status:** Accepted\n")
        requirements = "".join(f"- **INV-{number}.** The list shows each car.\n" for number in range(1, 5))
        self.write("docs/requirements/inventory.md", requirements)

    def write(self, name, text):
        file = self.root / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")

    def findings(self, roadmap):
        self.write("docs/ROADMAP.md", roadmap)
        command = [sys.executable, str(SCRIPT)]
        result = subprocess.run(command, cwd=self.root, capture_output=True, text=True, check=False)
        found = result.stdout.splitlines()
        self.assertEqual(result.returncode, 1 if found else 0, result.stderr)
        return found

    def test_a_roadmap_that_names_everything_passes(self):
        self.assertEqual(self.findings(RECORD_LINE + "| Lists (INV-1 to INV-3, INV-4) | later |\n"), [])

    def test_a_requirement_that_no_line_names_is_reported(self):
        expected = "docs/ROADMAP.md: no line names INV-3. Add INV-3 to the piece that builds it."
        self.assertEqual(self.findings(RECORD_LINE + "| Lists (INV-1, INV-2, INV-4) | later |\n"), [expected])

    def test_a_longer_number_does_not_count_as_a_shorter_one(self):
        expected = "docs/ROADMAP.md: no line names INV-4. Add INV-4 to the piece that builds it."
        self.assertEqual(self.findings(RECORD_LINE + "| Lists (INV-1 to INV-3, INV-40) | later |\n"), [expected])

    def test_an_accepted_record_with_no_link_is_reported(self):
        expected = "docs/ROADMAP.md: no line links to architecture/0011-sign-in.md. Add a line for this record."
        self.assertEqual(self.findings("| Sign-in, record 0011 (INV-1 to INV-4) | done |\n"), [expected])

    def test_a_link_to_one_section_of_a_record_counts(self):
        roadmap = "| Roles ([record 0011](architecture/0011-sign-in.md#roles), INV-1 to INV-4) | done |\n"
        self.assertEqual(self.findings(roadmap), [])

    def test_a_record_that_is_not_accepted_needs_no_link(self):
        self.write("docs/architecture/0012-interface.md", "# 0012. Interface\n\n**Status:** Proposed\n")
        self.assertEqual(self.findings(RECORD_LINE + "| Lists (INV-1 to INV-4) | later |\n"), [])

    def test_an_expected_date_is_a_month_or_one_of_the_fixed_words(self):
        dates = ("no date yet", "May 2027", "May to June 2027", "December 2026 to May 2027", "May 2027 (goal)")
        rows = "".join(f"| Lights | {date} | later |\n" for date in dates)
        start = RECORD_LINE + "| Lists (INV-1 to INV-4) | later |\n" + TABLE
        self.assertEqual(self.findings(f"{start}{rows}| Trains (a | b) | ready | done |\n"), [])
        expected = 'docs/ROADMAP.md:5: "after the move" is not an expected date. Write a month, such as "March 2027".'
        self.assertEqual(self.findings(f"{start}| Lights | after the move | later |\n"), [expected])

    def test_only_a_finished_piece_is_ready(self):
        start = RECORD_LINE + "| Lists (INV-1 to INV-4) | later |\n"
        for expected, status in (("ready", "later"), ("May 2027", "done")):
            words = f'the status is "{status}", but the expected date is "{expected}". Correct one of them.'
            found = self.findings(f"{start}| Lights | {expected} | {status} |\n")
            self.assertEqual(found, [f"docs/ROADMAP.md:3: {words}"])


class OnlyDates(unittest.TestCase):
    """Commits an old and a new roadmap, and checks the new commit."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "docs/requirements").mkdir(parents=True)
        (self.root / "docs/requirements/inventory.md").write_text("", encoding="utf-8")
        self.git("init", "--quiet")

    def git(self, *arguments):
        subprocess.run(["git", *arguments], cwd=self.root, env=ENVIRONMENT, check=True)

    def commit(self, roadmap):
        (self.root / "docs/ROADMAP.md").write_text(roadmap, encoding="utf-8")
        self.git("add", ".")
        name = ("-c", "user.name=Sam", "-c", "user.email=sam@example.com", "-c", "commit.gpgsign=false")
        self.git(*name, "commit", "--quiet", "--no-verify", "--allow-empty", "-m", "Edit the roadmap")

    def check(self, *arguments, branch=""):
        command = [sys.executable, str(SCRIPT), *arguments]
        env = {**ENVIRONMENT, "GITHUB_HEAD_REF": branch}
        result = subprocess.run(command, cwd=self.root, env=env, capture_output=True, text=True, check=False)
        self.assertEqual(result.stderr, "")
        return result.stdout.splitlines()

    def findings(self, old, new):
        self.commit(old)
        self.commit(new)
        return self.check("--only-dates")

    def row_findings(self, old, new):
        return self.findings(TABLE + old + "\n", TABLE + new + "\n")

    def test_a_new_date_passes(self):
        self.assertEqual(self.row_findings("| Lights | no date yet | later |", "| Lights | May 2027 | later |"), [])

    def test_no_other_part_of_a_row_may_change(self):
        report = "docs/ROADMAP.md:3: only the expected date may differ here."
        for old, new in (
            ("| Lights | May 2027 | later |", "| Lamps | May 2027 | later |"),
            ("| Lights | May 2027 | in progress |", "| Lights | ready | done |"),
            ("| Lights | May 2027 | later |", "| Lights | May 2027 | in progress |"),
            ("| Lights | ready | done |", "| Lights | May 2027 | in progress |"),
            ("| Lights | May 2027 (goal) | later |", "| Lights | May 2027 | later |"),
            ("| Lights | no date yet | later |", "| Lights | May 2027 (goal) | later |"),
            ("| Lights | May 2027 | later |", "Lights"),
            ("Lights", "| Lights | May 2027 | later |"),
        ):
            with self.subTest(new=new):
                self.assertEqual(self.row_findings(old, new), [report])

    def test_words_that_are_no_date_are_reported_twice(self):
        found = self.row_findings("| Lights | May 2027 | later |", "| Lights | soon | later |")
        self.assertEqual([line.partition(": ")[0] for line in found], ["docs/ROADMAP.md:3"] * 2)

    def test_the_headings_may_not_change(self):
        new = TABLE.replace("Expected", "May 2027")
        found = self.findings(TABLE, new)
        self.assertIn("docs/ROADMAP.md:1: only the expected date may differ here", found[-1])

    def test_the_day_of_the_update_may_change(self):
        self.assertEqual(self.findings(DAY, DAY.replace("January 1,", "May 12,")), [])
        self.assertEqual(len(self.findings(DAY, "Trains\n")), 1)
        self.assertEqual(len(self.findings("Trains\n", DAY)), 1)

    def test_no_line_may_be_added_or_removed(self):
        report = ["docs/ROADMAP.md: an update of the dates may not add or remove a line."]
        self.assertEqual(self.findings(DAY, DAY + "Trains\n"), report)
        self.assertEqual(self.findings(DAY + "Trains\n", DAY), report)

    def test_no_other_file_may_change(self):
        self.commit(DAY)
        (self.root / "README.md").write_text("Trains", encoding="utf-8")
        self.commit(DAY)
        self.assertEqual(
            self.check("--only-dates"), ["README.md: an update of the dates may change only docs/ROADMAP.md."]
        )

    def test_the_check_fails_if_git_cannot_read_the_old_commit(self):
        self.commit(DAY)
        command = [sys.executable, str(SCRIPT), "--only-dates"]
        result = subprocess.run(command, cwd=self.root, env=ENVIRONMENT, capture_output=True, text=True, check=False)
        self.assertIn("CalledProcessError", result.stderr)

    def test_the_name_of_the_branch_starts_the_comparison(self):
        self.commit(DAY)
        self.commit("Trains\n")
        self.assertEqual(len(self.check(branch="roadmap-dates/1")), 1)
        self.assertEqual(self.check(branch="lights"), [])
        self.assertEqual(self.check(), [])


if __name__ == "__main__":
    unittest.main()
