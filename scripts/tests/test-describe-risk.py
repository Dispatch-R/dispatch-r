#!/usr/bin/env python3
"""Tests scripts/describe-risk.py on a throwaway repository.

To run the tests:

    pip install -r tools/requirements-dev.txt
    python3 scripts/tests/test-describe-risk.py

"""

import importlib.util
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

# When a commit starts this test, git sets variables such as GIT_DIR. Those
# variables would make the git commands in this test change your own repository.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
SCRIPT = Path(__file__).resolve().parent.parent / "describe-risk.py"
spec = importlib.util.spec_from_file_location("describe_risk", SCRIPT)
describe_risk = importlib.util.module_from_spec(spec)
spec.loader.exec_module(describe_risk)

CODE = "crates/a/src/lib.rs"
MOVES_FILES = "crates/dispatchrr-server-shell/src/backups.rs"
PROTECTED = "crates/a/src/password.rs"
PROTECTED_LIST = "docs/process/protected-files.txt"
REQUIREMENTS = "docs/REQUIREMENTS.md"
TWO_REQUIREMENTS = "## Hardware\n\n- **HW-2.** Trains stop.\n- **HW-10.** Trains\n  start.\n\n## Other\n\nMore text.\n"


class DescribeRisk(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.git("init", "-q", "-b", "main")
        self.write(CODE, "fn a() {}\n")
        self.write(MOVES_FILES, "fn b() {}\n")
        self.write(PROTECTED, "fn c() {}\n")
        self.write(PROTECTED_LIST, f"# A list.\n{PROTECTED}\n")
        self.write(REQUIREMENTS, TWO_REQUIREMENTS)
        self.git("commit", "-q", "-m", "start")
        self.git("switch", "-qc", "work")

    def git(self, *arguments):
        identity = ["-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgSign=false"]
        subprocess.run(["git", *identity, *arguments], cwd=self.folder, env=ENVIRONMENT, check=True)

    def write(self, name, text):
        path = self.folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        self.git("add", name)

    def describe(self, *arguments):
        command = [sys.executable, str(SCRIPT), "main", *arguments]
        done = subprocess.run(command, cwd=self.folder, env=ENVIRONMENT, check=True, capture_output=True, text=True)
        return done.stdout

    def after(self, name, text):
        """Commits one edit to a new branch and returns what the script prints."""
        self.git("switch", "-qC", "work", "main")
        self.write(name, text)
        self.git("commit", "-q", "-m", "change")
        return self.describe()

    def test_the_level_follows_from_the_changed_file(self):
        for name, level in (
            ("docs/architecture/0010-train-safety.md", "high"),
            (MOVES_FILES, "high"),
            ("crates/dispatchrr-layout-save/src/save/recover.rs", "high"),
            ("crates/dispatchrr-server-shell/src/database_copy.rs", "high"),
            ("crates/dispatchrr-server-shell/src/layout_files.rs", "high"),
            ("crates/dispatchrr-server-shell/src/layout_access/free_name/unix.rs", "high"),
            (CODE, "medium"),
            ("CONTRIBUTING.md", "medium"),
            ("docs/process/review.md", "medium"),
            ("Cargo.lock", "medium"),
            ("scripts/check-links.py", "medium"),
            (".github/workflows/ci.yml", "medium"),
            ("docs/architecture/0002-translation.md", "medium"),
            ("crates/a/tests/a.rs", "low"),
            ("scripts/tests/test-check-links.py", "low"),
            ("tools/screen-check/lint/eslint.config.mjs", "medium"),
            (".gitattributes", "medium"),
            (".claude/agents/reviewer.md", "medium"),
            (".agents/reviewer.md", "medium"),
            (".aislop/config.yml", "medium"),
            (".github/dependabot.yml", "medium"),
            ("CLAUDE.md", "medium"),
            ("l10n.toml", "medium"),
            ("crates/a/i18n/en/a.ftl", "medium"),
            ("a-new-type-of.file", "medium"),
            ("tools/layout-roundtrip/tests/test_roundtrip.py", "low"),
            ("crates/dispatchrr-layout-save/src/file_fingerprint.rs", "high"),
            ("crates/dispatchrr-layout-save/src/save_note.rs", "high"),
            ("crates/dispatchrr-layout-save/src/temporary_name.rs", "high"),
            ("crates/dispatchrr-server-shell/src/database_copier.rs", "high"),
            ("crates/dispatchrr-server-shell/src/in_use_mark.rs", "high"),
            ("crates/dispatchrr-server-shell/src/layout_access.rs", "high"),
            ("README.md", "low"),
        ):
            with self.subTest(name=name):
                self.assertEqual(describe_risk.level([], 0, [name])[0], level)

    def test_the_reason_names_the_program(self):
        for name in (CODE, "Cargo.lock"):
            with self.subTest(name=name):
                self.assertEqual(describe_risk.level([], 0, [name])[1], "The change edits the program.")

    def test_the_whole_text(self):
        self.write("docs/architecture/0002-translation.md", "New text.\n")
        self.assertEqual(
            self.after(CODE, "fn d() {}\n"),
            "<!-- risk: start -->\n"
            "**Risk: medium.** The change edits the program.\n\n"
            "**This pull request touches:**\n\n"
            "- 2 lines of the program changed. The limit is 400.\n"
            "- No protected files changed.\n"
            "- No checks or tools for developers changed.\n"
            "- 1 decision record changed: 0002.\n"
            "<!-- risk: end -->\n",
        )

    def test_the_text_leaves_out_what_did_not_change(self):
        printed = self.after("README.md", "New text.\n")
        self.assertIn("No checks or tools for developers changed.\n<!-- risk: end -->", printed)
        self.assertNotRegex(printed, "0 lines|decision record|requirement|assertion")

    def test_the_highest_level_counts(self):
        self.write("README.md", "New text.\n")
        self.assertIn("**Risk: high.**", self.after(MOVES_FILES, "fn d() {}\n"))

    def test_a_comment_does_not_raise_the_level(self):
        printed = self.after(MOVES_FILES, "// A note.\n\nfn b() {}\n")
        self.assertIn("**Risk: low.** The change edits only tests, comments, or other documents.", printed)

    def test_a_comment_in_a_protected_file_raises_the_level(self):
        self.assertIn("**Risk: high.**", self.after(PROTECTED, "// A note.\nfn c() {}\n"))

    def test_a_file_that_leaves_the_protected_list_still_counts(self):
        self.write(PROTECTED, "fn d() {}\n")
        self.git("commit", "-q", "-m", "change")
        self.write(PROTECTED_LIST, "# A list.\n")
        self.git("commit", "-q", "-m", "shorten the list")
        self.assertIn("1 protected file changed: `src/password.rs`.", self.describe())

    def test_a_deleted_file_counts(self):
        self.git("rm", "-q", MOVES_FILES)
        self.git("commit", "-q", "-m", "delete")
        self.assertIn("**Risk: high.**", self.describe())

    def test_each_changed_requirement_is_named(self):
        new = TWO_REQUIREMENTS.replace("stop", "wait").replace("start", "go")
        self.assertIn("2 requirements changed: HW-2, HW-10.", self.after(REQUIREMENTS, new))

    def test_new_and_removed_requirements_are_named(self):
        new = TWO_REQUIREMENTS.replace("HW-10", "HW-11")
        self.assertIn("2 requirements changed: HW-10, HW-11.", self.after(REQUIREMENTS, new))

    def test_a_new_line_break_changes_no_requirement(self):
        new = TWO_REQUIREMENTS.replace("Trains\n  start", "Trains start")
        self.assertNotRegex(self.after(REQUIREMENTS, new), "requirements? changed")

    def test_a_removed_assertion_is_counted(self):
        self.git("switch", "-q", "main")
        self.write(CODE, "fn a() {}\n#[test]\nfn b() {\n    assert_eq!(1, 1);\n}\n")
        self.git("commit", "-q", "-m", "add a test")
        self.assertIn("1 test assertion changed or removed.", self.after(CODE, "fn a() {}\n#[test]\nfn b() {}\n"))

    def test_an_assertion_removed_from_a_test_file_is_counted(self):
        self.git("switch", "-q", "main")
        self.write("crates/a/tests/a.rs", "#[test]\nfn b() {\n    assert_eq!(1, 1);\n}\n")
        self.git("commit", "-q", "-m", "add a test")
        printed = self.after("crates/a/tests/a.rs", "#[test]\nfn b() {}\n")
        self.assertIn("**Risk: medium.** The change rewrites or removes a test assertion.", printed)
        self.assertIn("1 test assertion changed or removed.", printed)

    def test_changes_on_main_do_not_count(self):
        self.after("README.md", "New text.\n")
        self.git("switch", "-q", "main")
        self.write(PROTECTED, "fn d() {}\n")
        self.git("commit", "-q", "-m", "change main")
        self.git("switch", "-q", "work")
        self.assertIn("**Risk: low.**", self.describe())

    def test_a_long_list_is_cut_short(self):
        for number in range(9):
            self.write(f"scripts/check-{number}.py", "pass\n")

        printed = self.after("scripts/check-9.py", "pass\n")
        self.assertIn("10 checks or tools for developers changed: `scripts/check-0.py`,", printed)
        self.assertIn("`scripts/check-6.py`, and 3 more.", printed)

    def test_the_text_goes_above_the_description_and_replaces_an_old_one(self):
        self.after(CODE, "fn d() {}\n")
        description = self.folder / "description.md"
        # GitHub (https://github.com/) saves a pull request's description with
        # Windows line endings.
        description.write_bytes(b"## What changed\r\n\r\nA fix.\r\n")
        first = self.describe("--description", str(description))
        self.assertTrue(first.startswith("<!-- risk: start -->\n**Risk: medium.**"))
        self.assertTrue(first.endswith("<!-- risk: end -->\n\n## What changed\n\nA fix.\n"))

        description.write_text(first.replace("medium", "high"), encoding="utf-8")
        self.assertEqual(self.describe("--description", str(description)), first)


if __name__ == "__main__":
    unittest.main()
