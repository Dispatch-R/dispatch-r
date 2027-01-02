#!/usr/bin/env python3
"""Tests scripts/check-opened-files.py in a made-up repository.

To run the tests from the repository root:

    python3 scripts/tests/test-check-opened-files.py
"""

import importlib.util
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS = Path(__file__).resolve().parents[1]
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
WORKFLOW = ".github/workflows/round-trip.yml"
WORKFLOW_TEXT = """on:
  pull_request:
    paths:
      - "tools/**"
      - "!tools/README.md"
      - docs/*.md
      - scripts/check-opened-files.py
  schedule:
    - cron: "17 4 * * *"
"""
FILES = (
    ".gitignore",
    "docs/VISION.md",
    "docs/process/checks.md",
    "other-layouts/.ignore",
    "ruff.toml",
    "tools/README.md",
    "tools/one/two.py",
)


def load_script():
    spec = importlib.util.spec_from_file_location("check_opened_files", SCRIPTS / "check-opened-files.py")
    script = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(script)
    return script


class OurWorkflows(unittest.TestCase):
    def test_the_script_reads_the_paths_of_each_workflow_that_it_checks(self):
        """If the script cannot read the paths of a workflow, the last step of its job always fails."""
        folder = Path(__file__).resolve().parents[2] / ".github" / "workflows"
        texts = [file.read_text(encoding="utf-8") for file in folder.glob("*.yml")]
        workflows = [name for text in texts for name in re.findall(r"compare-paths\s+(\S+)", text)]
        self.assertEqual(len(workflows), 2)
        for workflow in workflows:
            with self.subTest(workflow=workflow):
                paths = load_script().paths_of(folder.parents[1] / workflow)
                self.assertIn(workflow, paths)
                self.assertIn("scripts/check-opened-files.py", paths)

    def test_git_alone_reads_no_file_of_this_repository(self):
        """The made-up repository below is small, so this test uses a copy of the real one."""
        submodule = "other-layouts/basement"
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / submodule).mkdir(parents=True)
            script = [sys.executable, SCRIPTS / "check-opened-files.py"]
            for command in (
                ["git", "-C", SCRIPTS.parent, "checkout-index", "--all", f"--prefix={folder}/"],
                ["git", "init", "--quiet"],
                ["git", "add", "."],
                ["git", "update-index", "--add", "--cacheinfo", f"160000,{'1' * 40},{submodule}"],
                [*script, "start"],
                ["git", "status"],
                [*script, "compare-paths", ".github/workflows/layout-round-trip.yml"],
            ):
                done = subprocess.run(command, cwd=folder, env=ENVIRONMENT, capture_output=True, text=True, check=False)
                self.assertEqual(done.returncode, 0, f"{command}: {done.stdout}{done.stderr}")


class CheckOpenedFiles(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.repo = Path(folder.name)
        for file in FILES:
            self.write(file, "made up\n")

        self.write(WORKFLOW, WORKFLOW_TEXT)
        (self.repo / "scripts").mkdir()
        for script in ("check-opened-files.py", "pick-checks.py"):
            shutil.copy(SCRIPTS / script, self.repo / "scripts")

        (self.repo / "link.md").symlink_to("docs/VISION.md")
        self.run_command("git", "init", "--quiet")
        self.run_command("git", "add", ".")
        self.assertEqual(self.check("start").returncode, 0)

    def write(self, file, text):
        path = self.repo / file
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def run_command(self, *command):
        return subprocess.run(command, cwd=self.repo, env=ENVIRONMENT, capture_output=True, text=True, check=False)

    def check(self, *arguments):
        return self.run_command(sys.executable, "scripts/check-opened-files.py", *arguments)

    def read(self, *files):
        for file in files:
            (self.repo / file).read_bytes()

    def reported(self, *arguments):
        """Runs the script, and returns the files that it names."""
        done = self.check(*arguments)
        files = [line.partition(": this job")[0] for line in done.stdout.splitlines() if ": this job" in line]
        self.assertEqual(done.returncode, 1 if files else 0, done.stderr)
        return files

    def test_a_file_without_the_check_in_its_row_is_reported(self):
        self.read("ruff.toml", "tools/one/two.py")
        self.assertEqual(self.reported("compare", "tools-lint"), ["ruff.toml"])

    def test_a_document_is_reported(self):
        self.read("docs/VISION.md")
        self.assertEqual(self.reported("compare", "tools-lint"), ["docs/VISION.md"])

    def test_a_file_that_no_program_read_is_not_reported(self):
        self.run_command("git", "status")
        self.assertEqual(self.reported("compare", "tools-lint"), [])

    def test_a_file_that_many_programs_read_is_not_reported(self):
        self.read(".gitignore", "other-layouts/.ignore")
        self.assertEqual(self.reported("compare", "tools-lint"), [])

    def test_a_second_start_forgets_the_files_read_before_it(self):
        self.read("ruff.toml")
        self.check("start")
        self.assertEqual(self.reported("compare", "tools-lint"), [])

    def test_a_deleted_file_is_not_reported(self):
        self.read("ruff.toml")
        (self.repo / "ruff.toml").unlink()
        self.assertEqual(self.reported("compare", "tools-lint"), [])

    def test_the_last_matching_path_of_a_workflow_decides(self):
        self.read("tools/one/two.py", "tools/README.md", "docs/VISION.md", "docs/process/checks.md")
        # The script also reads the workflow file itself, but only after it has made the
        # list of the files that the job read.
        self.assertEqual(self.reported("compare-paths", WORKFLOW), ["docs/process/checks.md", "tools/README.md"])

    def test_a_file_of_a_crate_is_reported_if_the_check_does_not_build_the_crate(self):
        """The script asks Cargo (https://doc.rust-lang.org/cargo/) which crates use each other."""
        self.write("Cargo.toml", '[workspace]\nresolver = "2"\nmembers = ["crates/*"]\n')
        for crate in ("dispatchrr-server", "dispatchrr-web"):
            self.write(f"crates/{crate}/Cargo.toml", f'[package]\nname = "{crate}"\nversion = "0.1.0"\n')
            self.write(f"crates/{crate}/src/lib.rs", "")

        self.run_command("git", "add", ".")
        self.check("start")
        self.read("crates/dispatchrr-server/src/lib.rs", "crates/dispatchrr-web/src/lib.rs")
        self.assertEqual(self.reported("compare", "web-page-build"), ["crates/dispatchrr-server/src/lib.rs"])

    def test_a_crate_is_an_error_if_cargo_fails(self):
        """This made-up repository has no Cargo.toml, so Cargo cannot list its crates."""
        self.write("crates/one/src/lib.rs", "")
        self.run_command("git", "add", ".")
        self.check("start")
        self.read("crates/one/src/lib.rs", "ruff.toml")
        done = self.check("compare", "tools-lint")
        self.assertEqual(done.returncode, 1)
        self.assertIn("Cargo did not list the crates, so", done.stderr)

        self.assertEqual(self.reported("compare", "tools-lint", "--without-crates"), ["ruff.toml"])
        self.assertEqual(self.check("compare", "tools-lint", "--without-crates").stderr, "")

    def test_a_file_that_another_check_tests_is_not_reported(self):
        self.read("tools/README.md", "docs/process/checks.md")
        reported = self.reported("compare-paths", WORKFLOW, "--tested-elsewhere", "tools/README.md")
        self.assertEqual(reported, ["docs/process/checks.md"])

    def test_two_stars_and_a_slash_also_match_no_folder(self):
        script = load_script()
        for file in ("docs/a.md", "docs/one/a.md", "docs/one/two/a.md"):
            self.assertTrue(script.starts_workflow(file, ["docs/**/*.md"]), file)

        self.assertFalse(script.starts_workflow("other/a.md", ["docs/**/*.md"]))

    def test_a_path_with_an_unknown_special_character_is_an_error(self):
        for path in ("docs/?.md", "docs/[ab].md", "docs/a+.md"):
            with self.subTest(path), self.assertRaisesRegex(SystemExit, "cannot read"):
                load_script().starts_workflow("docs/a.md", [path])

    def test_a_dry_run_changes_nothing(self):
        self.run_command("git", "config", "--unset", "core.trustctime")
        self.read("ruff.toml")
        done = self.check("start", "--dry-run")
        self.assertEqual(done.returncode, 0)
        self.assertIn("This would mark", done.stdout)
        self.assertEqual(self.run_command("git", "config", "--local", "core.trustctime").stdout, "")
        self.assertEqual(self.reported("compare", "tools-lint"), ["ruff.toml"])

    def test_the_message_says_where_to_add_the_file(self):
        self.read("ruff.toml")
        self.assertIn("Add `tools-lint` to the row", self.check("compare", "tools-lint").stdout)
        self.assertIn(f"Add each file to every `paths:` in {WORKFLOW}.", self.check("compare-paths", WORKFLOW).stdout)

    def test_the_start_works_after_an_edit(self):
        self.write("ruff.toml", "edit it\n")
        self.assertEqual(self.check("start").returncode, 0)
        self.assertEqual(self.reported("compare", "tools-lint"), [])

    def save_in_the_future(self, file, seconds):
        """git reads a file again if the file is newer than git's list of files."""
        later = time.time() + seconds
        os.utime(self.repo / file, (later, later))
        self.run_command("git", "update-index", "--refresh")

    def test_the_start_waits_until_git_stops_reading_a_new_file(self):
        self.save_in_the_future("ruff.toml", 2)
        self.assertEqual(self.check("start").returncode, 0)
        self.run_command("git", "status")
        self.assertEqual(self.reported("compare", "tools-lint"), [])

    def test_a_file_that_git_always_reads_is_an_error(self):
        self.save_in_the_future("ruff.toml", 3600)
        done = self.check("start")
        self.assertEqual(done.returncode, 1)
        self.assertIn("git reads files that nobody has edited", done.stderr)

    def test_a_disk_that_does_not_save_the_time_is_an_error(self):
        script = load_script()
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(self.repo)
        with (
            mock.patch.dict(os.environ, ENVIRONMENT, clear=True),
            mock.patch.object(Path, "read_bytes"),
            self.assertRaisesRegex(SystemExit, "This disk does not save"),
        ):
            script.start()

    def test_a_folder_without_git_is_an_error(self):
        shutil.rmtree(self.repo / ".git")
        self.assertRegex(self.check("start").stderr, "CalledProcessError.*'ls-files'")

    def test_a_missing_command_is_an_error(self):
        self.assertEqual(self.check().returncode, 2)

    def test_a_missing_start_is_an_error(self):
        for file in self.repo.rglob("*"):
            if file.is_file() and ".git" not in file.relative_to(self.repo).parts:
                os.utime(file)

        done = self.check("compare", "tools-lint")
        self.assertEqual(done.returncode, 1)
        self.assertIn("Every file counts as read", done.stderr)

    def test_an_unknown_name_is_an_error(self):
        done = self.check("compare", "tools")
        self.assertEqual(done.returncode, 1)
        self.assertIn("no check with the name tools", done.stderr)
        self.write("no-paths.yml", "on: push\n")
        self.assertIn("has no `paths:`", self.check("compare-paths", "no-paths.yml").stderr)


if __name__ == "__main__":
    unittest.main()
