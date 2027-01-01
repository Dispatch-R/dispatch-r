#!/usr/bin/env python3
"""Tests scripts/run-speed-checks.py on throwaway repositories.

Most tests use a made-up `cargo`, which writes down each command. If the code has
a file named `slow`, `cargo` fails every comparison. If the code has a file named
`broken`, `cargo` fails every command. One test uses the real `cargo` to see which
code each run executes.

    python3 scripts/tests/test-run-speed-checks.py

"""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

# If this test runs during a commit, git sets variables such as GIT_DIR. Those
# variables would make the git commands in this test change your own repository.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
SCRIPT = Path(__file__).resolve().parent.parent / "run-speed-checks.py"
CARGO = """#!/bin/sh
echo "$PWD $* $COMPARE_SPEED" >> "$CARGO_LOG"
echo "$GUNGRAUN_HOME" >> "$HOME_LOG"
test ! -e broken || exit 1
case "$*" in
  *--baseline=main*) test ! -e slow ;;
esac
"""
MANIFEST = """[package]
name = "{package}"
edition = "2024"

[[bench]]
name = "{name}"
harness = false
"""
# This program writes down which version of the code it was built from.
PROGRAM = """use std::io::Write;

fn main() {{
    let log = std::env::var("RAN_LOG").unwrap();
    let mut log = std::fs::File::options().create(true).append(true).open(log).unwrap();
    writeln!(log, "{package} {version}").unwrap();
}}
"""


def git(repo, *arguments):
    command = ["git", "-c", "user.name=Test", "-c", "user.email=test@example.com", *arguments]
    subprocess.run(command, cwd=repo, env=ENVIRONMENT, check=True)


def commit_all(repo):
    git(repo, "add", "--all")
    git(repo, "commit", "--quiet", "--no-verify", "--message", "Add files")


@unittest.skipIf(os.name == "nt", "the made-up cargo is a shell script")
class SpeedChecks(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        self.repo, self.log, self.homes = root / "repo", root / "log", root / "homes"
        (root / "bin").mkdir()
        (root / "bin" / "cargo").write_text(CARGO)
        (root / "bin" / "cargo").chmod(0o755)
        self.environment = {
            **ENVIRONMENT,
            "PATH": f"{root / 'bin'}{os.pathsep}{ENVIRONMENT['PATH']}",
            "CARGO_LOG": str(self.log),
            "HOME_LOG": str(self.homes),
        }
        self.repo.mkdir()
        git(self.repo, "init", "--quiet")
        self.commit("crates/jmri-records/benches/mega.rs", "crates/alias-search/benches/search.rs")

    def commit(self, *paths):
        for path in paths:
            (self.repo / path).parent.mkdir(parents=True, exist_ok=True)
            (self.repo / path).write_text("")

        commit_all(self.repo)

    def run_script(self, *arguments):
        command = [sys.executable, str(SCRIPT), *arguments]
        result = subprocess.run(
            command, cwd=self.repo, env=self.environment, capture_output=True, text=True, check=False
        )
        return result, self.log.read_text().splitlines()

    def test_without_a_commit_each_benchmark_runs_once_against_its_limit(self):
        result, commands = self.run_script()
        self.assertEqual(result.returncode, 0)
        self.assertEqual(len(commands), 4)
        self.assertNotIn("baseline", " ".join(commands))

    def test_each_benchmark_of_the_commit_is_counted_there_and_compared_here(self):
        result, commands = self.run_script("HEAD")
        self.assertEqual(result.returncode, 0)
        self.assertEqual(sum("--save-baseline=main" in line for line in commands), 2)
        self.assertEqual(sum("--baseline=main" in line for line in commands), 2)

        for line in commands:
            self.assertEqual(line.endswith(" yes"), "--baseline=main" in line, line)

    def test_a_benchmark_that_the_commit_does_not_have_is_not_compared(self):
        _, commands = self.run_script("HEAD")
        inventory = [line for line in commands if "dispatchrr-inventory" in line]
        self.assertEqual(len(inventory), 1)
        self.assertNotIn("baseline", inventory[0])

    def test_a_comparison_that_fails_names_the_benchmark(self):
        (self.repo / "slow").write_text("")
        result, _ = self.run_script("HEAD")
        self.assertEqual(result.returncode, 3)
        self.assertIn("than before: jmri-records mega, alias-search search\n", result.stderr)
        self.assertNotIn("did not run", result.stderr)

    def test_a_benchmark_that_breaks_its_fixed_limit_is_not_only_slower(self):
        (self.repo / "broken").write_text("")
        result, _ = self.run_script("HEAD")
        self.assertEqual(result.returncode, 1)
        self.assertIn("did not run: jmri-records mega, alias-search search", result.stderr)
        self.assertNotIn("than before", result.stderr)

    def test_a_commit_whose_benchmark_does_not_run_fails(self):
        self.commit("broken")
        result, _ = self.run_script("HEAD")
        self.assertEqual(result.returncode, 1)
        self.assertIn("nothing to compare with", result.stderr)

    def test_both_runs_keep_their_counts_in_one_folder(self):
        self.environment["CARGO_TARGET_DIR"] = "build"
        self.run_script("HEAD")
        homes = set(self.homes.read_text().splitlines())
        self.assertEqual(len(homes), 1)
        self.assertEqual(Path(homes.pop()).parent, self.repo.resolve() / "build")

    def test_nothing_is_compared_after_a_new_gungraun_version(self):
        lock = self.repo / "Cargo.lock"
        lock.write_text('[[package]]\nname = "gungraun"\nversion = "1.0.0"\n')
        self.commit("Cargo.lock.note")
        lock.write_text('[[package]]\nname = "gungraun"\nversion = "2.0.0"\n')
        result, commands = self.run_script("HEAD")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("another version of Gungraun", result.stdout)
        self.assertFalse(any("baseline" in line for line in commands))

    def test_each_run_saves_its_counts_in_a_new_folder(self):
        self.run_script()
        self.run_script()
        self.assertEqual(len(set(self.homes.read_text().splitlines())), 2)

    def test_the_temporary_copy_is_removed(self):
        self.run_script("HEAD")
        worktrees = subprocess.run(
            ["git", "worktree", "list"], cwd=self.repo, env=self.environment, capture_output=True, text=True, check=True
        )
        self.assertEqual(len(worktrees.stdout.splitlines()), 1)


class RealCargo(unittest.TestCase):
    def write_benchmark(self, package, name, version):
        folder = self.repo / "crates" / package
        (folder / "benches").mkdir(parents=True, exist_ok=True)
        (folder / "src").mkdir(exist_ok=True)
        (folder / "src" / "lib.rs").write_text("")
        (folder / "Cargo.toml").write_text(MANIFEST.format(package=package, name=name))
        (folder / "benches" / f"{name}.rs").write_text(PROGRAM.format(package=package, version=version))

    def write_benchmarks(self, version):
        self.write_benchmark("jmri-records", "mega", version)
        self.write_benchmark("alias-search", "search", version)
        self.write_benchmark("dispatchrr-inventory", "item_search", version)
        self.write_benchmark("dispatchrr-equipment", "locomotive_link", version)

    def test_each_run_executes_the_code_of_its_own_side(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.repo, log = Path(folder.name, "repo"), Path(folder.name, "log")
        environment = {**ENVIRONMENT, "RAN_LOG": str(log), "CARGO_TARGET_DIR": str(Path(folder.name, "target"))}
        self.repo.mkdir()
        (self.repo / "Cargo.toml").write_text('[workspace]\nmembers = ["crates/*"]\nresolver = "3"\n')
        self.write_benchmarks("old")
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.repo, env=environment, check=True)
        git(self.repo, "init", "--quiet")
        commit_all(self.repo)
        self.write_benchmarks("new")

        command = [sys.executable, str(SCRIPT), "HEAD"]
        result = subprocess.run(command, cwd=self.repo, env=environment, capture_output=True, text=True, check=False)

        self.assertEqual(result.returncode, 0, result.stderr)
        packages = ["jmri-records", "alias-search", "dispatchrr-inventory", "dispatchrr-equipment"]
        expected = [f"{package} {version}" for version in ("old", "new") for package in packages]
        self.assertEqual(log.read_text().splitlines(), expected)


if __name__ == "__main__":
    unittest.main()
