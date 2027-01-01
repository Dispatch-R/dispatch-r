#!/usr/bin/env python3
"""Tests scripts/check-tools.py.

The test also reads .pre-commit-config.yaml. If a check there runs a command
that scripts/check-tools.py does not look for, the test fails. To run the test,
use this command:

    python3 scripts/tests/test-check-tools.py

"""

import contextlib
import importlib.metadata
import importlib.util
import io
import os
import re
import runpy
import shutil
import tempfile
import unittest
from collections import namedtuple
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent.parent
SPEC = importlib.util.spec_from_file_location("check_tools", ROOT / "scripts/check-tools.py")
CHECK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECK)

Usage = namedtuple("Usage", "free")
# Every computer that can start scripts/run-checks.sh has these commands.
ALWAYS_THERE = {"env", "python3", "sh"}
# These commands are a part of cargo.
PARTS_OF_CARGO = {"build", "clippy", "doc", "fmt", "test"}


def commands_in_the_settings():
    """Returns the commands of the checks whose tools you have to install yourself.

    The function reads .pre-commit-config.yaml without PyYAML
    (https://pyyaml.org/), because the hook check-untested-lines also runs this
    test, and that hook does not install PyYAML.
    """
    settings = (ROOT / ".pre-commit-config.yaml").read_text(encoding="utf-8")
    commands = set()
    for hook in re.split(r"\n +- (?=<<:|&|id:)", settings):
        language = re.search(r"\n +language: (\S+)", hook)
        entry = re.search(r"\n +entry: (?:>-\s+)?(\S+) *(\S*)", hook)
        if not entry or (language and language[1] != "unsupported"):
            continue

        # A hook from another project may leave out the `language` setting.
        if not language and not hook.startswith("<<: *slow-check"):
            continue

        command, argument = entry.groups()
        if command == "cargo" and argument not in PARTS_OF_CARGO:
            command = f"cargo-{argument}"

        commands.add(command)

    return commands


class CheckTools(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(folder.name)
        packages = Path("tools/requirements-dev.txt")
        packages.parent.mkdir()
        packages.write_text("pre-commit==4.7.0\n", encoding="utf-8")
        node_packages = Path("tools/screen-check/lint/node_modules")
        node_packages.mkdir(parents=True)
        (node_packages / ".package-lock.json").touch()
        Path("target/debug").mkdir(parents=True)

        self.missing = set()
        self.free = 5e9
        self.patch(shutil, "which", lambda name: None if name in self.missing else name)
        self.patch(shutil, "disk_usage", lambda path: Usage(self.free))
        self.patch(importlib.metadata, "version", self.version_of)
        environment = mock.patch.dict(os.environ)
        environment.start()
        self.addCleanup(environment.stop)
        os.environ.pop("CARGO_TARGET_DIR", None)

    def version_of(self, package):
        if package.startswith("no-such-"):
            raise importlib.metadata.PackageNotFoundError(package)

        return "1.0"

    def patch(self, module, name, replacement):
        patch = mock.patch.object(module, name, replacement)
        patch.start()
        self.addCleanup(patch.stop)

    def run_check(self):
        printed = io.StringIO()
        with contextlib.redirect_stdout(printed):
            status = CHECK.main()

        return status, printed.getvalue()

    def test_a_computer_with_everything_passes(self):
        self.assertEqual(self.run_check(), (0, ""))

    def test_a_missing_command_is_named(self):
        self.missing = {"lychee"}
        expected = "The command lychee is missing. Here is how to install it: cargo install --locked lychee\n"
        self.assertEqual(self.run_check(), (1, expected))

    def test_a_problem_sets_the_status_of_the_program(self):
        self.missing = {"lychee"}
        with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as stopped:
            runpy.run_path(str(ROOT / "scripts/check-tools.py"), run_name="__main__")

        self.assertEqual(stopped.exception.code, 1)

    def test_missing_python_packages_are_named(self):
        text = "pre-commit==4.7.0\nno-such-caboose==1.0\nno-such-tender==2.0\n"
        self.missing = {"no-such-caboose", "no-such-tender"}
        Path("tools/requirements-dev.txt").write_text(text, encoding="utf-8")
        expected = (
            "These Python packages are missing: no-such-caboose, no-such-tender."
            " To install them, run: pip install -r tools/requirements-dev.txt\n"
        )
        self.assertEqual(self.run_check(), (1, expected))

    def test_a_program_that_pipx_installed_counts(self):
        text = "pre-commit==4.7.0\nno-such-caboose==1.0\n"
        Path("tools/requirements-dev.txt").write_text(text, encoding="utf-8")
        self.missing = {"pre-commit"}
        self.assertEqual(self.run_check(), (0, ""))

    def test_every_package_has_an_exact_version(self):
        packages = (ROOT / "tools/requirements-dev.txt").read_text(encoding="utf-8")
        for line in packages.splitlines():
            self.assertRegex(line, r"^[\w-]+==[\d.]+$", "scripts/check-tools.py can read only lines of this form.")

    def test_missing_node_packages_are_reported(self):
        Path("tools/screen-check/lint/node_modules/.package-lock.json").unlink()
        expected = "The Node packages are missing. To install them, run: npm ci --prefix tools/screen-check/lint\n"
        self.assertEqual(self.run_check(), (1, expected))

    def test_a_later_run_needs_5_gb(self):
        self.free = 4.9e9
        status, printed = self.run_check()
        self.assertEqual(status, 1)
        self.assertIn("Only 4.9 GB of disk space is free, and the checks can need 5 GB.", printed)

    def test_the_first_run_needs_15_gb(self):
        Path("target/debug").rmdir()
        self.free = 14.9e9
        status, printed = self.run_check()
        self.assertEqual(status, 1)
        self.assertIn("the checks can need 15 GB", printed)
        self.free = 15e9
        self.assertEqual(self.run_check(), (0, ""))

    def test_the_disk_of_the_build_folder_counts(self):
        looked_at = []
        self.patch(shutil, "disk_usage", lambda path: looked_at.append(str(path)) or Usage(20e9))
        self.run_check()
        Path("other/debug").mkdir(parents=True)
        os.environ["CARGO_TARGET_DIR"] = "other"
        self.run_check()
        os.environ["CARGO_TARGET_DIR"] = "not-there"
        self.run_check()
        self.assertEqual(looked_at, ["target", "other", "."])

    def test_every_command_in_the_settings_is_on_the_list(self):
        used = commands_in_the_settings()
        self.assertLessEqual({"cargo-nextest", "lychee", "npx"}, used)
        unknown = used - ALWAYS_THERE - set(CHECK.COMMANDS)
        self.assertEqual(unknown, set(), "Add these commands to COMMANDS in scripts/check-tools.py.")

    def test_the_hook_comes_first(self):
        settings = (ROOT / ".pre-commit-config.yaml").read_text(encoding="utf-8")
        self.assertEqual(re.search(r"\n +- id: (\S+)", settings)[1], "check-tools")

    def test_the_hook_has_the_setting_that_stops_the_run(self):
        settings = (ROOT / ".pre-commit-config.yaml").read_text(encoding="utf-8")
        hook = re.search(r"- id: check-tools\n(?: +\S.*\n)+", settings)[0]
        self.assertIn("  fail_fast: true\n", hook)


if __name__ == "__main__":
    unittest.main()
