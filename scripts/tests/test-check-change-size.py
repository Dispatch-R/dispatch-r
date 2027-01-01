#!/usr/bin/env python3
"""Tests scripts/check-change-size.py on a throwaway repository.

To run the tests:

    python3 scripts/tests/test-check-change-size.py

"""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

# When a commit starts this test, git sets variables such as GIT_DIR. Those
# variables would make the git commands in this test change your own repository.
# pre-commit and scripts/run-checks.sh also set variables. With those variables,
# check-change-size.py would measure other commits.
PREFIXES = ("GIT_", "PRE_COMMIT_", "CHANGE_BASE")
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith(PREFIXES)}
SCRIPT = Path(__file__).resolve().parent.parent / "check-change-size.py"
CODE = "crates/a/src/lib.rs"
CARS = "refs/heads/fix/cars"


def lines(count, start=0):
    return "".join(f"// {number}\n" for number in range(start, start + count))


class ChangeSize(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.git("init", "-q", "-b", "main")
        self.write("Cargo.toml", '[workspace]\nmembers = ["crates/a"]\n')
        self.write("crates/a/Cargo.toml", '[package]\nname = "a"\nversion = "0.0.0"\n')
        self.write(CODE, "")
        self.commit()

    def git(self, *arguments):
        identity = ["-c", "user.name=test", "-c", "user.email=test@example.invalid"]
        return subprocess.run(
            ["git", *identity, *arguments], cwd=self.folder, env=ENVIRONMENT, check=True, capture_output=True, text=True
        ).stdout.strip()

    def write(self, name, text):
        path = self.folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        self.git("add", name)

    def commit(self):
        self.git("commit", "-q", "-m", "change")

    def run_script(self, *arguments, **variables):
        command = [sys.executable, str(SCRIPT), *arguments]
        environment = {**ENVIRONMENT, **variables}
        return subprocess.run(command, cwd=self.folder, env=environment, check=False, capture_output=True, text=True)

    def status(self, *arguments, **variables):
        return self.run_script(*arguments, **variables).returncode

    def commit_two_changes(self):
        """Makes a branch with two commits. Each commit is under the limit, but the two together are over it."""
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.git("switch", "-qc", "work")
        for name in ("crates/a/src/a.css", "crates/a/src/b.css"):
            self.write(name, lines(220))
            self.commit()

    def test_the_limit_is_400_lines(self):
        for count, status in ((400, 0), (401, 1)):
            with self.subTest(count=count):
                self.write(CODE, lines(count))
                self.assertEqual(self.status(), status)

    def test_every_kind_of_shipped_file_counts(self):
        for name in ("crates/a/src/a.css", "crates/a/assets/a.js", "crates/a/index.html"):
            with self.subTest(name=name):
                self.write(name, lines(401))
                self.assertEqual(self.status(), 1)
                self.git("rm", "-qf", name)

    def test_text_tests_tools_and_generated_files_do_not_count(self):
        self.write(".gitattributes", "crates/a/src/names.rs linguist-generated\n")
        for name in (
            "README.md",
            "crates/a/i18n/en-US/a.ftl",
            "crates/a/tests/a.rs",
            "crates/a/tests/layouts/a.xml",
            "crates/a/benches/a.rs",
            "scripts/check.py",
            "tools/x/page.js",
            "Cargo.lock",
            "crates/a/src/names.rs",
        ):
            self.write(name, lines(900))
        self.assertEqual(self.status(), 0)

    def test_removed_lines_count(self):
        self.write(CODE, lines(300))
        self.commit()
        self.write(CODE, lines(101, start=1000))
        self.assertEqual(self.status(), 1)

    def test_a_branch_is_measured_from_where_it_left(self):
        self.git("switch", "-qc", "work")
        for name in ("crates/a/src/a.css", "crates/a/src/b.css"):
            self.write(name, lines(201))
            self.commit()
        self.assertEqual(self.status("main"), 1)
        self.assertEqual(self.status("HEAD~1"), 0)

    def test_a_push_is_refused_if_the_commits_together_are_too_big(self):
        self.commit_two_changes()
        self.assertEqual(self.status(), 0)
        pushed = self.run_script("--before-push")
        self.assertEqual(pushed.returncode, 1)
        self.assertIn("edits 440 lines", pushed.stderr)
        self.assertIn("CHANGE_BASE=origin/BRANCH git push", pushed.stderr)
        self.assertNotIn("large-changes", pushed.stderr)
        self.assertEqual(self.status("--before-push", CHANGE_BASE=""), 1)

    def test_a_push_without_new_commits_is_allowed(self):
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.assertEqual(self.status("--before-push"), 0)

    def test_the_pushed_commit_is_measured_and_not_the_branch_you_are_on(self):
        self.commit_two_changes()
        self.assertEqual(self.status("--before-push", PRE_COMMIT_TO_REF="HEAD~1"), 0)
        self.git("switch", "-q", "main")
        self.assertEqual(self.status("--before-push", PRE_COMMIT_TO_REF="work"), 1)

    def test_the_test_module_of_the_pushed_commit_does_not_count(self):
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.git("switch", "-qc", "work")
        self.write(CODE, lines(300) + "#[cfg(test)]\nmod tests {\n" + lines(300) + "}\n")
        self.commit()
        self.git("switch", "-q", "main")
        self.assertEqual(self.status("--before-push", PRE_COMMIT_TO_REF="work"), 0)

    def test_a_push_on_top_of_another_branch_is_measured_from_that_branch(self):
        self.commit_two_changes()
        self.git("update-ref", "refs/remotes/origin/lower", "HEAD~1")
        self.assertEqual(self.status("--before-push", CHANGE_BASE="origin/lower"), 0)

    def approve(self, words):
        """Saves the owner's words for the branch in `CARS` and returns the path of the file."""
        approved = self.folder / ".git/large-changes" / self.git("rev-parse", "work~1") / "fix/cars"
        approved.parent.mkdir(parents=True, exist_ok=True)
        approved.write_text(words, encoding="utf-8")
        return approved

    def test_a_change_that_the_owner_approved_is_pushed(self):
        self.commit_two_changes()
        approved = self.approve("\n")
        refused = self.run_script("--before-push", PRE_COMMIT_REMOTE_BRANCH=CARS)
        self.assertEqual(refused.returncode, 1)
        self.assertIn(str(approved.resolve()), refused.stderr)

        self.approve("Yes, push the cars in one piece.\n")
        allowed = self.run_script("--before-push", PRE_COMMIT_REMOTE_BRANCH=CARS)
        self.assertEqual(allowed.returncode, 0)
        self.assertIn("440 lines", allowed.stdout)
        self.assertIn("Yes, push the cars in one piece.", allowed.stdout)
        self.assertEqual(self.status("origin/main", PRE_COMMIT_REMOTE_BRANCH=CARS), 1)

    def test_an_approval_does_not_count_for_a_branch_on_top_of_the_approved_one(self):
        self.commit_two_changes()
        self.approve("Yes, push the cars in one piece.\n")
        self.git("switch", "-qc", "trains")
        self.write("crates/a/src/c.css", lines(401))
        self.commit()
        self.assertEqual(self.status("--before-push", PRE_COMMIT_REMOTE_BRANCH="refs/heads/fix/trains"), 1)

    def test_an_approval_ends_when_the_branch_has_merged(self):
        self.commit_two_changes()
        self.approve("Yes, push the cars in one piece.\n")
        self.assertEqual(self.status("--before-push", PRE_COMMIT_REMOTE_BRANCH=CARS), 0)

        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.write("crates/a/src/c.css", lines(401))
        self.commit()
        self.assertEqual(self.status("--before-push", PRE_COMMIT_REMOTE_BRANCH=CARS), 1)

    def test_only_a_branch_in_the_folder_mvp_has_no_limit(self):
        self.commit_two_changes()
        for branch, status in (("mvp/cars", 0), ("fix/mvp/cars", 1), ("mvp-cars", 1)):
            with self.subTest(branch=branch):
                remote = f"refs/heads/{branch}"
                self.assertEqual(self.status("--before-push", PRE_COMMIT_REMOTE_BRANCH=remote), status)

    def test_a_push_without_a_copy_of_main_says_what_to_run(self):
        pushed = self.run_script("--before-push")
        self.assertEqual(pushed.returncode, 2)
        self.assertIn("Run `git fetch origin`", pushed.stderr)

    def test_a_base_that_is_not_here_is_named(self):
        pushed = self.run_script("--before-push", CHANGE_BASE="origin/lower")
        self.assertEqual(pushed.returncode, 2)
        self.assertIn("left origin/lower. Run `git fetch origin`", pushed.stderr)

    def test_a_change_staged_on_another_is_measured_from_its_tree(self):
        self.write("crates/a/src/a.css", lines(300))
        lower = self.git("write-tree")
        self.write("crates/a/src/b.css", lines(300))
        self.assertEqual(self.status("--cached", lower), 0)
        self.assertEqual(self.status(), 1)

    def test_the_test_module_of_a_rust_file_does_not_count(self):
        module = "#[cfg(test)]\nmod tests {\n    // note\n\n" + lines(500) + "}\n"
        self.write(CODE, lines(100) + module)
        tree = self.git("rev-parse", "HEAD^{tree}")
        for arguments in ((), ("--cached", tree)):
            with self.subTest(arguments=arguments):
                self.assertEqual(self.status(*arguments), 0)
        self.commit()
        self.assertEqual(self.status("HEAD~1"), 0)

    def test_code_above_a_test_module_counts(self):
        self.write(CODE, lines(401) + "#[cfg(test)]\nmod tests {}\n")
        refused = self.run_script()
        self.assertEqual(refused.returncode, 1)
        self.assertIn("The limit is 400.", refused.stderr)
        self.assertNotIn("large-changes", refused.stderr)

    def test_lines_removed_from_a_test_module_do_not_count(self):
        self.write(CODE, "#[cfg(test)]\n#[allow(unused)]\nmod tests {\n" + lines(500) + "}\n")
        self.commit()
        self.write(CODE, "#[cfg(test)]\nmod tests {}\n")
        self.assertEqual(self.status(), 0)


if __name__ == "__main__":
    unittest.main()
