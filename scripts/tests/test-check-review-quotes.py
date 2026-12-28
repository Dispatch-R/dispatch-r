#!/usr/bin/env python3
"""Tests scripts/check-review-quotes.py on a throwaway repository.

To run the tests:

    python3 scripts/tests/test-check-review-quotes.py
"""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

# When a commit starts this test, git sets variables such as GIT_DIR. Those
# variables would make the git commands in this test read your own repository.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
SCRIPT = Path(__file__).resolve().parent.parent / "check-review-quotes.py"
OLD = "/// Stops every train at once.\nfn stop() {}\n"
NEW = "/// Stops every train.\n/// The track power stays on.\nfn stop() {\n    set_speed(0);\n}\n"


class CheckReviewQuotes(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.git("init", "-q", "-b", "main")
        self.base = self.stage(OLD)
        self.tree = self.stage(NEW)

    def git(self, *arguments):
        command = ["git", *arguments]
        run = subprocess.run(command, cwd=self.folder, env=ENVIRONMENT, capture_output=True, text=True, check=True)
        return run.stdout.strip()

    def stage(self, text):
        (self.folder / "stop.rs").write_text(text)
        self.git("add", "stop.rs")
        return self.git("write-tree")

    def check(self, reply, tree=None):
        (self.folder / "reply.md").write_text(reply)
        return self.run_script("reply.md", "--base", self.base, "--tree", tree or self.tree)

    def run_script(self, *arguments):
        command = [sys.executable, str(SCRIPT), *arguments]
        return subprocess.run(command, cwd=self.folder, env=ENVIRONMENT, capture_output=True, text=True, check=False)

    def assert_right(self, reply):
        result = self.check(reply)
        self.assertEqual((result.returncode, result.stdout), (0, "Quotes checked: 1. Wrong quotes: 0.\n"))

    def assert_wrong(self, reply, message):
        result = self.check(reply)
        self.assertEqual(result.returncode, 1)
        self.assertIn(message, result.stdout)
        self.assertIn("Quotes checked: 1. Wrong quotes: 1.", result.stdout)

    def test_finds_a_quote_from_the_new_version(self):
        self.assert_right("File: stop.rs\n> set_speed(0);\n")

    def test_finds_a_quote_from_the_old_version(self):
        self.assert_right("   - File: `stop.rs`\n\n   > Stops every train at once.\n")

    def test_finds_a_comment_that_the_reviewer_joined_to_one_line(self):
        self.assert_right("File: stop.rs\n> Stops every train. The track power stays on.\n")

    def test_finds_a_comment_that_the_reviewer_quoted_line_by_line(self):
        self.assert_right("File: stop.rs\n> /// Stops every train.\n> /// The track power stays on.\n")

    def test_finds_a_quote_if_the_path_ends_with_line_numbers(self):
        self.assert_right("File: stop.rs:4\n> set_speed(0);\n")
        self.assert_right("File: `stop.rs:4-5`\n> set_speed(0);\n")
        self.assert_right("File: stop.rs (line 4)\n> set_speed(0);\n")
        self.assert_right("- File: `stop.rs`, line 4:\n> set_speed(0);\n")

    def test_finds_a_quote_if_the_name_of_the_file_has_extra_signs(self):
        self.assert_right("**File:** stop.rs\n> set_speed(0);\n")
        self.assert_right("File: stop.rs:\n> set_speed(0);\n")
        self.assert_right("File: stop.rs\n```text\n> set_speed(0);\n```\n")

    def test_finds_two_quotes_under_the_name_of_one_file(self):
        result = self.check("File: stop.rs\n> Stops every train.\n\n> set_speed(0);\n")
        self.assertEqual((result.returncode, result.stdout), (0, "Quotes checked: 2. Wrong quotes: 0.\n"))

    def test_finds_a_quote_without_the_signs_of_markdown(self):
        self.tree = self.stage("**Stop.** Call `stop()` first.\n")
        self.assert_right("File: stop.rs\n> Stop. Call stop() first.\n")

    def test_finds_both_sides_of_the_dots(self):
        self.assert_right("File: stop.rs\n> Stops every train. ... set_speed(0);\n")

    def test_finds_a_quote_from_a_commit_message_on_the_disk(self):
        message = self.folder / "message.txt"
        message.write_text("Stop the trains\n")
        self.assert_right(f"File: {message}\n> Stop the trains\n")

    def test_refuses_text_that_is_not_in_the_file(self):
        self.assert_wrong("File: stop.rs\n> set_speed(1);\n", "is not in stop.rs:\n> set_speed(1);")

    def test_refuses_a_quote_with_one_wrong_side_of_the_dots(self):
        self.assert_wrong("File: stop.rs\n> Stops every train. ... set_speed(1);\n", "is not in stop.rs")

    def test_refuses_a_quote_with_the_two_sides_of_the_dots_in_the_wrong_order(self):
        self.assert_wrong("File: stop.rs\n> set_speed(0); ... Stops every train.\n", "is not in stop.rs")

    def test_refuses_a_quote_without_words(self):
        self.assert_wrong("File: stop.rs\n> ...\n", "has no words")

    def test_refuses_a_file_that_does_not_exist(self):
        self.assert_wrong("File: go.rs\n> set_speed(0);\n", "names a file that the script cannot find (go.rs)")

    def test_refuses_a_quote_that_names_no_file(self):
        self.assert_wrong("File: stop.rs\nThe line is wrong.\n> set_speed(0);\n", 'has no line "File: PATH" above it')
        self.assert_wrong("> set_speed(0);\n", 'has no line "File: PATH" above it')

    def test_accepts_a_reply_with_no_quotes(self):
        result = self.check("Verdict: nothing needs changing\n")
        self.assertEqual((result.returncode, result.stdout), (0, "Quotes checked: 0. Wrong quotes: 0.\n"))

    def test_stops_if_git_does_not_have_the_tree(self):
        result = self.check("File: stop.rs\n> set_speed(0);\n", "0" * 40)
        message = f"Git has no commit or tree with the name {'0' * 40}.\n"
        self.assertEqual((result.returncode, result.stderr), (1, message))

    def test_stops_if_an_argument_is_missing_or_wrong(self):
        hashes = ["--base", self.base, "--tree", self.tree]
        (self.folder / "reply.md").write_text("")
        for arguments, message in (
            (["no-such-file", *hashes], "no-such-file is not a file."),
            (["reply.md", *hashes[:2]], "required: --tree"),
            (["reply.md", *hashes[2:]], "required: --base"),
        ):
            with self.subTest(arguments):
                result = self.run_script(*arguments)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)


if __name__ == "__main__":
    unittest.main()
