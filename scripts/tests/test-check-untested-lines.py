#!/usr/bin/env python3
"""Tests scripts/check-untested-lines.py: python3 scripts/tests/test-check-untested-lines.py"""

import fcntl
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-untested-lines.py"
OLD = """def size(cars):
    return len(cars)


def is_long(cars):
    return size(cars) > 9
"""
TESTS = """import sys, unittest
sys.path.insert(0, "scripts")
import train

class Train(unittest.TestCase):
    def test_size(self):
        self.assertEqual(train.size("abc"), 3)

unittest.main()
"""
WAIT = """import fcntl, sys, time

with open(sys.argv[1], "a") as record:
    fcntl.flock(record, fcntl.LOCK_EX)
    print("started", file=record, flush=True)
    time.sleep(20)
    record.write("still running")
"""


class CheckUntestedLines(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.environment = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
        self.write("scripts/train.py", OLD)
        self.write("scripts/tests/test-train.py", TESTS)
        self.git("init", "-q", "-b", "main")
        self.commit()

    def git(self, *arguments):
        subprocess.run(["git", *arguments], cwd=self.root, env=self.environment, check=True)

    def commit(self):
        self.git("add", ".")
        identity = ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "core.hooksPath="]
        self.git(*identity, "commit", "-q", "-m", "Add a train")

    def write(self, name, text):
        file = self.root / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")

    def check(self, *arguments):
        command = [sys.executable, str(SCRIPT), *(arguments or ["HEAD"])]
        return subprocess.run(command, cwd=self.root, env=self.environment, capture_output=True, text=True, check=False)

    def reported(self, code):
        """Adds code to the committed `scripts/train.py`. Returns the numbers of the reported lines."""
        self.write("scripts/train.py", OLD + code)
        done = self.check()
        prefix = "scripts/train.py:"
        lines = [line for line in done.stdout.splitlines() if line.startswith(prefix)]
        self.assertEqual(done.returncode, 1 if lines else 0, done.stdout + done.stderr)
        return [int(line.removeprefix(prefix).split(":")[0]) for line in lines]

    def test_a_new_line_with_no_test_is_reported(self):
        self.assertEqual(self.reported("\ndef double(cars):\n    return size(cars) * 2\n"), [9])

    def test_only_the_changed_line_of_an_old_script_is_reported(self):
        self.write("scripts/train.py", OLD.replace("9", "10"))
        shown = self.check().stdout
        self.assertIn("scripts/train.py:6: every test still passes", shown)
        self.assertEqual(shown.count("scripts/train.py:"), 1)

    def test_a_new_line_with_a_test_passes(self):
        self.write(
            "scripts/tests/test-train.py",
            TESTS.replace("3)\n", "3)\n        self.assertEqual(train.double('abc'), 6)\n"),
        )
        self.assertEqual(self.reported("\ndef double(cars):\n    return size(cars) * 2\n"), [])

    def test_the_report_shows_the_edit(self):
        self.write("scripts/train.py", OLD + "\ndef stop(train):\n    train.brake()\n")
        shown = self.check().stdout
        self.assertIn("scripts/train.py:9: every test still passes after part of the line changes to `None`\n", shown)
        self.assertIn("For each line, add a test that fails when the line changes as shown.", shown)

    def test_a_message_and_a_boundary_are_not_reported(self):
        code = "\ndef name(cars):\n    text = 'a long train'\n    text = '--'\n    return 0\n"
        self.assertEqual(self.reported(code), [])

    def test_a_missing_test_for_the_exact_limit_is_not_reported(self):
        self.write("scripts/tests/test-train.py", TESTS.replace("3)\n", "3)\n        assert train.is_short('abc')\n"))
        self.assertEqual(self.reported("\ndef is_short(cars):\n    return size(cars) < 9\n"), [])

    def test_a_comparison_with_no_test_is_reported(self):
        self.assertEqual(self.reported("\nIS_LONG = 4 == 9\n"), [8])

    def test_a_returned_value_is_reported_and_a_constant_is_not(self):
        self.assertEqual(self.reported("\ndef same(cars):\n    return cars\n"), [9])
        self.assertEqual(self.reported("\ndef none(cars):\n    return 0\n"), [])

    def test_an_option_of_a_command_is_reported(self):
        self.assertEqual(self.reported("\nCOMMAND = ['git', 'log', '--all']\n"), [8])

    def test_a_line_with_a_reason_is_left_out(self):
        for reason in ("only shows an example", "it's a hand-written example"):
            self.assertEqual(self.reported(f"\nsize('abc')  # nomut - {reason}\n"), [])

    def test_lines_between_two_marks_are_left_out(self):
        code = "\n# nomut: start - only shows an example\nsize('a')\nsize('b')\n# nomut: end\n"
        self.assertEqual(self.reported(code), [])

    def test_a_mark_with_no_reason_is_reported(self):
        for mark in ("# nomut", "# nomut: Call", "# pragma: no mutate"):
            self.assertEqual(self.reported(f"\nsize('abc')  {mark}\n"), [8])

    def test_a_mark_in_a_text_needs_no_reason(self):
        self.assertEqual(self.reported("\nMARK = '# nomut'\n"), [])

    def test_a_script_with_no_tests_is_reported(self):
        self.write("scripts/track.py", "print(len('train'))\n")
        done = self.check()
        self.assertEqual(done.returncode, 1)
        self.assertIn("scripts/track.py:1: every test still passes", done.stdout)
        self.assertIn("scripts/track.py: this script has no tests.", done.stdout)

    def test_a_script_with_no_tests_can_change_a_line_that_needs_none(self):
        for line in ("# The length of a train", "print(len('train'))  # nomut - only shows an example"):
            self.write("scripts/track.py", f"{line}\n")
            self.assertEqual(self.check().stdout, "Python scripts checked: 1\n")

    def test_another_diff_program_in_git_changes_nothing(self):
        self.environment["GIT_EXTERNAL_DIFF"] = "true"
        self.assertEqual(self.reported("\nsize('abc')\n"), [8])

    def test_a_script_whose_tests_have_another_name_uses_them(self):
        self.write("scripts/check-commit-form.py", "import sys\n\nsys.exit(len(sys.argv) > 1)\n")
        self.write("scripts/tests/test-commit-message.sh", "! python3 scripts/check-commit-form.py message\n")
        self.git("add", ".")
        self.assertEqual(self.check().stdout, "Python scripts checked: 1\n")

    def test_the_tests_in_the_folder_of_a_script_are_used(self):
        tests = TESTS.replace("scripts", "tools/yard").replace("train", "track").replace("unittest.main()", "")
        self.write("tools/yard/track.py", "def size(cars):\n    return len(cars)\n")
        self.write("tools/yard/tests/test_track.py", tests)
        self.git("add", ".")
        self.assertEqual(self.check().stdout, "Python scripts checked: 1\n")

    def test_a_script_of_the_screen_check_is_left_out(self):
        self.write("tools/screen-check/look.py", "print(len('page'))\n")
        self.git("add", ".")
        self.assertEqual(self.check().stdout, "Python scripts checked: 0\n")

    def test_the_tests_can_ask_git_for_the_files(self):
        self.write(
            "scripts/tests/test-train.py", "import subprocess\nsubprocess.check_output(['git', 'ls-files'])\n" + TESTS
        )
        self.assertEqual(self.reported("\nsize('abc')\n"), [8])

    def test_a_base_that_does_not_exist_is_an_error(self):
        done = self.check("no-such-commit")
        self.assertEqual(done.returncode, 1)
        self.assertTrue(done.stderr.startswith("check-untested-lines: git diff"), done.stderr)

    def test_a_script_that_keeps_running_is_stopped(self):
        # The waiting script keeps the record file locked until it stops.
        record = self.root / "record.txt"
        self.write("scripts/wait.py", WAIT)
        start = f"import subprocess, sys\nsubprocess.Popen([sys.executable, 'scripts/wait.py', {str(record)!r}])\n"
        self.write("scripts/tests/test-train.py", start + TESTS)
        self.reported("\nsize('abc')\n")
        with record.open() as file:
            fcntl.flock(file, fcntl.LOCK_EX)
            self.assertEqual(set(file), {"started\n"})

    def test_a_script_that_git_does_not_track_yet_is_checked(self):
        tests = TESTS.replace("scripts", "tools/new yard").replace("train", "track").replace("unittest.main()", "")
        self.write("tools/new yard/track.py", OLD)
        self.write("tools/new yard/tests/test_track.py", tests)
        shown = self.check().stdout
        self.assertNotIn("tools/new yard/track.py:2:", shown)
        self.assertIn("tools/new yard/track.py:6: every test still passes", shown)

    def test_a_script_that_git_ignores_is_left_out(self):
        self.write(".gitignore", "scratch.py\n")
        self.write("scripts/scratch.py", "print(len('train'))\n")
        self.assertEqual(self.check().stdout, "Python scripts checked: 0\n")

    def test_a_copy_of_the_script_in_an_ignored_folder_is_left_out(self):
        new = "\ndef double(cars):\n    return size(cars) * 2\n"
        self.write(".gitignore", "/target/\n")
        self.write("target/files/scripts/train.py", OLD + new)
        self.assertEqual(self.reported(new), [9])

    def test_a_line_with_an_accent_is_reported(self):
        self.assertEqual(self.reported("\nNAME = 'Orléans', size('abc')\n"), [8])

    def test_a_check_that_cannot_run_the_tests_fails(self):
        self.write("scripts/tests/test-train.py", "raise SystemExit('no brakes')\n")
        self.write("scripts/train.py", OLD + "\nsize('abc')\n")
        done = self.check()
        self.assertEqual(done.returncode, 1)
        self.assertIn("scripts/train.py: ", done.stderr)
        self.assertIn("\nno brakes\n", done.stderr)

    def test_a_script_that_python_cannot_read_is_an_error(self):
        self.write("scripts/train.py", OLD + "\ndef (cars)\n")
        done = self.check()
        self.assertEqual(done.returncode, 1)
        self.assertIn("\nSyntaxError: ", done.stderr)

    def test_a_git_hook_keeps_its_list_of_staged_files(self):
        self.write("scripts/train.py", OLD + "\nsize('abc')\n")
        staged = (self.root / ".git/index").read_bytes()
        self.environment["GIT_INDEX_FILE"] = str(self.root / ".git/index")
        self.assertEqual(self.check().returncode, 1)
        self.assertEqual((self.root / ".git/index").read_bytes(), staged)

    def test_a_change_with_no_script_passes(self):
        self.write("README.md", "# Trains\n")
        self.git("add", ".")
        self.assertEqual(self.check().stdout, "Python scripts checked: 0\n")

    def test_without_a_base_the_check_starts_where_the_branch_left_main(self):
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.write("scripts/train.py", OLD + "\nsize('abc')\n")
        self.commit()
        done = subprocess.run(
            [sys.executable, str(SCRIPT)],
            cwd=self.root,
            env=self.environment,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertIn("scripts/train.py:8:", done.stdout)


if __name__ == "__main__":
    unittest.main()
