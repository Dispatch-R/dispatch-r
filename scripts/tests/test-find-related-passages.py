#!/usr/bin/env python3
"""Tests the script that finds related passages.

Run python3 scripts/tests/test-find-related-passages.py
"""

import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "find-related-passages.py"
# When a commit starts this test, git sets variables such as GIT_INDEX_FILE. Those
# variables would point the commands below at the real repository.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
AUTHOR = ["-c", "user.name=Someone", "-c", "user.email=someone@example.com"]

QUIT_RULE = "- **Quit.** Closing the program stops every train on the layout.\n"
SAFETY = f"""# Safety

When the program closes, each train that it was driving stops at once.

The freight yard has eleven tracks and a turntable.

{QUIT_RULE}"""
GUIDE = """# Guide

| Key | Color |
| --- | --- | --- | --- | --- | --- | --- |

Paint the caboose red before the next open house.

Press the key on the wall, and the program closes and all the trains
stop.
"""


class FindRelatedPassages(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.git("init", "--quiet", "--initial-branch=main")
        self.write("safety.md", SAFETY)
        self.write("docs/guide.md", GUIDE)
        self.git("add", ".")
        self.git(*AUTHOR, "commit", "--quiet", "--no-verify", "--message=Add two documents")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")

    def git(self, *arguments):
        subprocess.run(["git", *arguments], cwd=self.root, env=ENVIRONMENT, check=True)

    def write(self, name, text):
        file = self.root / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")

    def places(self, *arguments):
        command = [sys.executable, str(SCRIPT), *arguments]
        result = subprocess.run(command, cwd=self.root, env=ENVIRONMENT, capture_output=True, text=True, check=True)
        self.output = result.stdout
        return re.findall(r"^(\S+), line (\d+):$", result.stdout, re.MULTILINE)

    def test_a_passage_about_the_same_subject_comes_before_one_about_another_subject(self):
        self.write("safety.md", SAFETY.replace("stops at once", "keeps running"))
        places = self.places()
        self.assertLess(places.index(("docs/guide.md", "8")), places.index(("docs/guide.md", "6")))
        self.assertIn("> Press the key on the wall, and the program closes and all the trains stop.\n", self.output)

    def test_a_passage_in_the_same_file_is_listed(self):
        self.write("safety.md", SAFETY.replace("stops at once", "keeps running"))
        self.assertIn(("safety.md", "7"), self.places())

    def test_the_changed_passage_itself_is_not_listed(self):
        self.write("safety.md", SAFETY.replace("stops at once", "keeps running"))
        self.assertNotIn(("safety.md", "3"), self.places())

    def test_a_deleted_rule_finds_the_passages_that_still_state_it(self):
        self.write("safety.md", SAFETY.replace(QUIT_RULE, ""))
        self.assertIn(("docs/guide.md", "8"), self.places())

    def test_a_changed_rule_of_a_few_words_is_searched_for_too(self):
        self.write("safety.md", SAFETY + "\nThe wall key stops trains.\n")
        self.assertIn(("docs/guide.md", "8"), self.places())

    def test_a_long_list_ends_after_forty_passages(self):
        subjects = ("caboose", "signal", "boxcar")
        self.write("rules.md", "".join(f"- Rule {n} for the {s} is short.\n" for s in subjects for n in range(20)))
        self.git("add", ".")
        self.git(*AUTHOR, "commit", "--quiet", "--no-verify", "--message=Add sixty rules")
        self.write("new.md", "".join(f"- Another rule is for the {subject}.\n" for subject in subjects))
        self.assertEqual(len(self.places("HEAD")), 40)

    def test_a_new_file_that_git_does_not_track_counts_as_a_change(self):
        self.write("new.md", "Closing the program leaves all the trains running.\n")
        self.assertIn(("docs/guide.md", "8"), self.places())

    def test_wrapping_a_paragraph_again_is_no_change(self):
        self.write("docs/guide.md", GUIDE.replace("trains\nstop", "trains stop"))
        self.assertEqual(self.places(), [])

    def test_a_deleted_file_counts_as_a_change(self):
        (self.root / "docs/guide.md").unlink()
        self.assertIn(("safety.md", "3"), self.places())

    def test_a_saved_list_does_not_count_as_a_change(self):
        self.write(".gitignore", "*.local.md\n")
        self.write("safety.md", SAFETY.replace("stops at once", "keeps running"))
        before = self.places()
        self.write("passages.local.md", self.output)
        self.assertEqual(self.places(), before)

    def test_the_command_can_name_the_commit_to_compare_with(self):
        self.git("update-ref", "-d", "refs/remotes/origin/main")
        self.write("safety.md", SAFETY.replace("stops at once", "keeps running"))
        self.assertIn(("docs/guide.md", "8"), self.places("HEAD"))


if __name__ == "__main__":
    unittest.main()
