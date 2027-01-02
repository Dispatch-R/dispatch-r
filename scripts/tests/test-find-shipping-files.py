#!/usr/bin/env python3
"""Tests scripts/find-shipping-files.py.

    python3 scripts/tests/test-find-shipping-files.py

Most tests run the script in a throwaway repository. The last tests read the files of this
repository.
"""

import importlib.util
import os
import subprocess
import sys
import tempfile
import unittest
from fnmatch import fnmatchcase
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/find-shipping-files.py"
# If a git hook runs these tests, variables such as GIT_DIR make git work in this
# repository instead of the repository that a test makes, so the tests remove them.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
PROTECTED = "scripts/check-protected-files.sh"


def load_script():
    spec = importlib.util.spec_from_file_location("find_shipping_files", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def git(folder, *arguments):
    command = ["git", "-c", "user.name=test", "-c", "user.email=test@example.invalid", *arguments]
    done = subprocess.run(command, cwd=folder, env=ENVIRONMENT, capture_output=True, text=True, check=True)
    return done.stdout.strip()


class ThrowawayRepository(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        git(self.folder, "init", "-q")
        self.write("docs/process/protected-files.txt", f"# These files are protected.\n\n{PROTECTED}\n")
        self.write("crates/cars/src/lib.rs", "pub struct Car;\n")
        self.base = self.stage()

    def write(self, name, text):
        path = self.folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def stage(self):
        git(self.folder, "add", "--all")
        return git(self.folder, "write-tree")

    def run_script(self, base):
        command = [sys.executable, SCRIPT, base, self.stage()]
        return subprocess.run(command, cwd=self.folder, env=ENVIRONMENT, capture_output=True, text=True, check=False)

    def listed_after_a_change_to(self, *names):
        for name in names:
            self.write(name, "new text\n")

        done = self.run_script(self.base)
        self.assertEqual(done.returncode, 0, done.stderr)
        return done.stdout.splitlines()

    def test_tools_and_process_pages_are_not_listed(self):
        names = [
            ".github/workflows/ci.yml",
            ".pre-commit-config.yaml",
            ".vale/DispatchR/OwnerDecided.yml",
            "AGENTS.md",
            "agent-workflow/plugin/hooks/remind.py",
            "docs/process/review.md",
            "scripts/open-pull-request.py",
            "scripts/tests/test-open-pull-request.py",
            "tools/screen-check/check.py",
        ]
        self.assertEqual(self.listed_after_a_change_to(*names), [])

    def test_one_file_of_the_program_is_listed_among_tools(self):
        self.assertEqual(
            self.listed_after_a_change_to("scripts/open-pull-request.py", "crates/cars/src/lib.rs"),
            ["crates/cars/src/lib.rs"],
        )

    def test_files_that_describe_or_build_the_program_are_listed(self):
        names = [
            ".cargo/mutants.toml",
            "CONTRIBUTING.md",
            "Cargo.lock",
            "Dockerfile",
            "clippy.toml",
            "docs/REQUIREMENTS.md",
            "docs/architecture/0010-train-safety.md",
            "docs/install.md",
            "docs/process/accessibility-checklist.md",
            "scripts/install-dx.sh",
        ]
        self.assertEqual(self.listed_after_a_change_to(*names), names)

    def test_a_file_of_an_unknown_type_is_listed(self):
        self.assertEqual(self.listed_after_a_change_to("new-folder/tool.py"), ["new-folder/tool.py"])

    def test_protected_files_are_listed(self):
        names = ["docs/process/protected-files.txt", PROTECTED]
        self.assertEqual(self.listed_after_a_change_to(*names), names)

    def test_a_file_that_moves_out_of_the_program_is_listed(self):
        self.write("scripts/keep.txt", "")
        git(self.folder, "add", "--all")
        git(self.folder, "mv", "crates/cars/src/lib.rs", "scripts/lib.rs")
        self.assertEqual(self.run_script(self.base).stdout.splitlines(), ["crates/cars/src/lib.rs"])

    def test_an_unknown_commit_is_an_error(self):
        done = self.run_script("no-such-commit")
        self.assertEqual(done.returncode, 1)
        self.assertIn("no-such-commit", done.stderr)


class ThisRepository(unittest.TestCase):
    def setUp(self):
        self.script = load_script()
        self.files = git(ROOT, "ls-files").splitlines()

    def test_each_pattern_matches_a_file(self):
        for pattern in (*self.script.PROCESS_FILES, *self.script.SHIPPING_FILES):
            with self.subTest(pattern=pattern):
                self.assertTrue(any(fnmatchcase(file, pattern) for file in self.files))

    def test_the_scripts_that_build_the_container_image_are_listed(self):
        """A line of .dockerignore that starts with "!" names a file that the build of the container image gets."""
        lines = (ROOT / ".dockerignore").read_text(encoding="utf-8").splitlines()
        scripts = {line.removeprefix("!") for line in lines if line.startswith(("!scripts/", "!tools/"))}
        self.assertTrue(scripts)
        self.assertLessEqual(scripts, set(self.script.SHIPPING_FILES))


if __name__ == "__main__":
    unittest.main()
