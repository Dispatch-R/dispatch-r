#!/usr/bin/env python3
"""Tests scripts/check-with-main.py on a throwaway repository with a pretend `cargo`.

To run the tests:

    python3 scripts/tests/test-check-with-main.py

"""

import contextlib
import os
import select
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

with contextlib.suppress(ImportError):  # Windows has no module fcntl.
    import fcntl

SCRIPT = Path(__file__).resolve().parent.parent / "check-with-main.py"
# The test removes these variables. A hook sets the first ones, and they would point
# the script at your own repository or at the pushed commit. PYTHONUNBUFFERED would
# hide a message that prints too late.
LEFT_OUT = ("GIT_", "PRE_COMMIT_", "CHANGE_BASE", "CARGO_", "PYTHONUNBUFFERED")
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith(LEFT_OUT)}
# The pretend `cargo` prints its arguments and the files that it was given. If the
# joined code has the word "clash", `cargo` fails.
CARGO = """#!/bin/sh
echo "cargo $*"
echo "debug=$CARGO_PROFILE_DEV_DEBUG git=${GIT_EDITOR:-unset} flags=$RUSTFLAGS"
echo "folder=$PWD build=$CARGO_TARGET_DIR"
[ "$1" != mutants ] || cat "$4"
cat crates/*.rs
! grep -q clash crates/*.rs
"""


@unittest.skipIf(os.name == "nt", "the pretend cargo is a shell script")
class CheckWithMain(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = Path(folder.name).resolve()
        self.clone = self.top / "clone"
        self.tools = self.top / "tools"
        self.tools.mkdir()
        self.add_tool("cargo", CARGO)
        self.add_tool("cargo-mutants", "#!/bin/sh\n")
        self.add_tool("cargo-nextest", "#!/bin/sh\n")
        self.environment = ENVIRONMENT | {"PATH": f"{self.tools}:{ENVIRONMENT['PATH']}"}
        self.git("init", "-q", "--bare", "-b", "main", str(self.top / "origin"), folder=self.top)
        self.git("clone", "-q", str(self.top / "origin"), str(self.clone), folder=self.top)
        self.git("checkout", "-q", "-b", "main")
        self.commit("crates/car.rs", "car\n" * 9)
        self.git("push", "-q", "origin", "main")

    def add_tool(self, name, text):
        tool = self.tools / name
        tool.write_text(text, encoding="utf-8")
        tool.chmod(0o755)

    def git(self, *arguments, folder=None):
        identity = ["-c", "user.name=test", "-c", "user.email=test@example.invalid"]
        command = ["git", *identity, *arguments]
        done = subprocess.run(
            command, cwd=folder or self.clone, env=ENVIRONMENT, check=True, capture_output=True, text=True
        )
        return done.stdout.strip()

    def write(self, name, text):
        path = self.clone / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def commit(self, name, text):
        self.write(name, text)
        self.git("add", name)
        self.git("commit", "-q", "-m", "change")
        return self.git("rev-parse", "HEAD")

    def commit_on_main(self, name, text):
        """Another person changes main, and this clone has not fetched the change."""
        mine = self.git("rev-parse", "HEAD")
        self.git("checkout", "-q", "--detach", "origin/main")
        self.commit(name, text)
        self.git("push", "-q", "origin", "HEAD:main")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD~")
        self.git("checkout", "-q", "--detach", mine)

    def run_script(self, step, status, *options, folder=None, **settings):
        command = [sys.executable, str(SCRIPT), step, *options]
        done = subprocess.run(
            command,
            cwd=folder or self.clone,
            env=self.environment | settings,
            check=False,
            capture_output=True,
            text=True,
        )
        said = done.stdout + done.stderr
        self.assertEqual(done.returncode, status, said)
        return said

    def test_compiles_new_code_together_with_new_code_of_main(self):
        self.commit_on_main("crates/main.rs", "main\n")
        self.write("crates/mine.rs", "mine\n")
        said = self.run_script("compile", 0, GIT_EDITOR="pencil")
        self.assertIn("cargo check --workspace --all-targets --locked --quiet\n", said)
        self.assertIn("\nmain\nmine\n", said)
        self.assertIn("debug=0 git=unset flags=-D warnings", said)
        place = self.clone / "target" / "with-main"
        self.assertIn(f"folder={place / 'files'} build={place / 'build'}", said)
        self.assertIn("compiles together", said)

    def test_leaves_my_files_and_staged_changes_alone(self):
        self.commit_on_main("crates/main.rs", "main\n")
        self.git("checkout", "-q", "-b", "mine")
        self.write("crates/mine.rs", "mine\n")
        self.write(".gitignore", "target\n")
        before = self.git("status", "--porcelain", "--branch"), self.git("rev-parse", "HEAD")
        self.run_script("compile", 0)
        self.assertEqual((self.git("status", "--porcelain", "--branch"), self.git("rev-parse", "HEAD")), before)
        self.assertFalse((self.clone / "crates/main.rs").exists())

    def test_refuses_code_that_does_not_compile_with_main(self):
        self.commit_on_main("crates/main.rs", "clash\n")
        self.commit("crates/mine.rs", "mine\n")
        for step in ("compile", "push"):
            self.assertIn("does not compile together", self.run_script(step, 1))

    def test_a_second_run_removes_the_files_of_the_first(self):
        self.commit_on_main("crates/main.rs", "main\n")
        self.write("crates/mine.rs", "clash\n")
        self.run_script("compile", 1)
        (self.clone / "crates/mine.rs").unlink()
        self.write("crates/other.rs", "other\n")
        self.assertNotIn("clash", self.run_script("compile", 0))

    def test_repairs_a_file_that_a_stopped_run_left_broken(self):
        self.commit_on_main("crates/main.rs", "main\n")
        self.write("crates/mine.rs", "mine\n")
        self.run_script("compile", 0)
        (self.clone / "target/with-main/files/crates/main.rs").write_text("clash\n", encoding="utf-8")
        self.run_script("compile", 0)

    def test_compiles_nothing_if_only_one_side_has_new_code(self):
        self.commit("crates/mine.rs", "mine\n")
        self.assertNotIn("cargo", self.run_script("compile", 0))
        self.commit_on_main("notes.md", "main\n")
        self.assertNotIn("cargo", self.run_script("compile", 0))
        self.git("checkout", "-q", "--detach", "origin/main")
        self.commit_on_main("crates/main.rs", "main\n")
        self.commit("mine.md", "mine\n")
        self.assertIn("without a conflict", self.run_script("compile", 0))

    def test_names_the_files_with_a_conflict(self):
        self.commit_on_main("notes.md", "main\n")
        self.commit("notes.md", "mine\n")
        for step in ("compile", "mutants", "push"):
            said = self.run_script(step, 1)
            self.assertIn("conflict with the newest main branch in these files:\n  notes.md\nTo repair this", said)

    def test_works_without_a_network(self):
        self.commit("crates/mine.rs", "mine\n")
        self.git("remote", "set-url", "origin", str(self.top / "nowhere"))
        said = self.run_script("compile", 0)
        self.assertIn("could not fetch main", said)
        self.assertIn("without a conflict", said)
        self.git("update-ref", "-d", "refs/remotes/origin/main")
        self.assertIn("did not run to the end: this clone has no copy", self.run_script("compile", 0))

    def test_prints_its_messages_before_the_output_of_cargo(self):
        self.commit_on_main("crates/main.rs", "main\n")
        self.git("fetch", "-q", "origin")
        self.git("remote", "set-url", "origin", str(self.top / "nowhere"))
        self.write("crates/mine.rs", "mine\n")
        self.assertRegex(self.run_script("compile", 0), r"(?s)could not fetch main.*cargo check")

    def test_keeps_a_committed_file_that_gitignore_names(self):
        self.commit(".gitignore", "crates/made.rs\n")
        self.write("crates/made.rs", "made\n")
        self.git("add", "--force", "crates/made.rs")
        self.git("commit", "-q", "-m", "change")
        self.commit_on_main("crates/main.rs", "main\n")
        self.assertIn("\nmade\n", self.run_script("compile", 0))

    def test_waits_for_another_run_in_the_same_folder(self):
        self.commit_on_main("crates/main.rs", "main\n")
        self.write("crates/mine.rs", "mine\n")
        place = self.clone / "target" / "with-main"
        place.mkdir(parents=True)
        command = [sys.executable, str(SCRIPT), "compile"]
        with open(place / "lock", "w", encoding="utf-8") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            script = subprocess.Popen(command, cwd=self.clone, env=self.environment, stdout=subprocess.PIPE, text=True)
            printed, _, _ = select.select([script.stdout], [], [], 30)
            self.assertTrue(printed, "the script waits without a message")
            with self.assertRaises(subprocess.TimeoutExpired):
                script.wait(timeout=2)

        said, _ = script.communicate(timeout=60)
        self.assertEqual(script.returncode, 0)
        self.assertIn("Another run is working", said)

    def test_a_failure_of_git_is_an_error(self):
        self.assertIn("could not run. git rev-parse", self.run_script("compile", 2, folder=self.top))
        git = shutil.which("git")
        self.add_tool("git", f'#!/bin/sh\n[ "$1" != merge-tree ] || exit 3\nexec {git} "$@"\n')
        self.assertIn("could not run. git merge-tree", self.run_script("compile", 2))

    def test_an_unknown_starting_point_is_an_error(self):
        self.git("checkout", "-q", "--orphan", "alone")
        self.commit("crates/car.rs", "mine\n")
        self.assertIn("git fetch --unshallow", self.run_script("compile", 2))

    def test_a_push_needs_the_mutation_tests(self):
        self.commit("crates/mine.rs", "mine\n")
        self.assertIn("have not passed", self.run_script("push", 1))
        said = self.run_script("mutants", 0)
        self.assertRegex(
            said, r"cargo mutants --in-place --in-diff \S+ --output \S+ --cargo-arg=--locked --cap-lints=true"
        )
        self.assertIn("\n+mine\n", said)
        self.run_script("push", 0)

        self.commit_on_main("crates/main.rs", "main\n")
        self.run_script("push", 0)
        self.commit("crates/mine.rs", "mine\nmore\n")
        self.run_script("push", 1)

    def test_main_can_move_during_the_mutation_tests(self):
        self.commit_on_main("crates/main.rs", "main\n")
        self.git("fetch", "-q", "origin")
        newer = self.git("rev-parse", "origin/main")
        self.git("push", "-q", "--force", "origin", "origin/main~:main")
        self.add_tool("cargo", CARGO + f"git -C {self.clone} update-ref refs/remotes/origin/main {newer}\n")
        self.commit("crates/mine.rs", "mine\n")
        self.run_script("mutants", 0)
        self.assertEqual(self.git("rev-parse", "origin/main"), newer)
        self.add_tool("cargo", CARGO)
        self.git("push", "-q", "origin", f"{newer}:main")
        self.run_script("push", 0)

    def test_works_from_a_folder_of_the_repository(self):
        self.commit("crates/mine.rs", "mine\n")
        self.run_script("push", 1, folder=self.clone / "crates")
        self.assertIn("\n+mine\n", self.run_script("mutants", 0, folder=self.clone / "crates"))

    def test_a_change_without_rust_code_can_build_on_one_with_rust_code(self):
        below = self.commit("crates/below.rs", "below\n")
        self.commit("Cargo.toml", "mine\n")
        self.assertIn("no Rust code", self.run_script("mutants", 0, CHANGE_BASE=below))
        self.run_script("push", 0)

    def test_your_git_settings_do_not_change_the_result(self):
        self.git("config", "color.ui", "always")
        self.git("config", "diff.external", "false")
        self.write(".gitattributes", "*.rs diff=loud\n")
        self.git("config", "diff.loud.textconv", "echo loud")
        self.commit("crates/mine.rs", "mine\n")
        said = self.run_script("mutants", 0)
        self.assertIn("\n+mine\n", said)
        self.run_script("push", 0)

    def test_gives_cargo_mutants_the_whole_change(self):
        self.commit_on_main("crates/car.rs", "car\n\n")
        self.git("fetch", "-q", "origin")
        self.git("checkout", "-q", "--detach", "origin/main")
        self.commit("crates/car.rs", "mine\n\n")
        self.assertIn("\n-car\n+mine\n \n", self.run_script("mutants", 0))

    def test_reads_a_change_that_is_not_utf_8(self):
        (self.clone / "crates/old.txt").write_bytes(b"\xe9\n")
        self.git("add", ".")
        self.commit("crates/mine.rs", "mine\n")
        self.run_script("mutants", 0)
        self.run_script("push", 0)

    def test_a_dry_run_writes_nothing(self):
        self.commit_on_main("crates/main.rs", "clash\n")
        self.commit("crates/mine.rs", "clash\n")
        self.assertIn("would run `cargo check", self.run_script("compile", 0, "--dry-run"))
        self.assertIn("would run `cargo mutants", self.run_script("mutants", 0, "--dry-run"))
        self.assertFalse((self.clone / "target").exists())
        self.assertIn("have not passed", self.run_script("push", 1, "--dry-run"))

    def test_failed_mutation_tests_do_not_count(self):
        self.commit("crates/mine.rs", "clash\n")
        self.assertIn("A test is missing", self.run_script("mutants", 1))
        self.run_script("push", 1)

    def test_a_push_checks_the_pushed_commit(self):
        pushed = self.commit("notes.md", "mine\n")
        self.commit("crates/mine.rs", "mine\n")
        self.run_script("push", 0, PRE_COMMIT_TO_REF=pushed)

    def test_needs_no_mutation_tests_without_rust_code(self):
        self.commit("crates/words.ftl", "mine\n")
        self.assertIn("no Rust code", self.run_script("mutants", 0))
        self.run_script("push", 0)

    def test_leaves_out_the_lines_of_the_branch_below(self):
        below = self.commit("crates/below.rs", "below\n")
        self.commit("crates/mine.rs", "mine\n")
        said = self.run_script("mutants", 0, CHANGE_BASE=below)
        self.assertIn("\n+mine\n", said)
        self.assertNotIn("+below", said)
        self.run_script("push", 0)

        self.commit_on_main("crates/below.rs", "below\n")
        self.run_script("push", 0)

    def test_says_which_tool_is_missing(self):
        # The folder has only the tools that the script needs, and the script
        # cannot find the other tools of this computer.
        os.symlink(shutil.which("git"), self.tools / "git")
        self.environment["PATH"] = str(self.tools)
        self.commit("crates/mine.rs", "mine\n")
        for tool in ("cargo-nextest", "cargo-mutants"):
            (self.tools / tool).unlink()
            for step in ("mutants", "push"):
                self.assertIn(f"{tool} is not installed", self.run_script(step, 1))

            self.add_tool(tool, "#!/bin/sh\n")

        (self.tools / "cargo").unlink()
        self.commit_on_main("crates/main.rs", "main\n")
        self.assertIn("cargo is not installed", self.run_script("compile", 1))

    def test_needs_a_newer_git(self):
        git = shutil.which("git")
        self.add_tool("git", f'#!/bin/sh\n[ "$1" != merge-tree ] || exit 129\nexec {git} "$@"\n')
        self.assertIn("needs Git 2.38", self.run_script("compile", 0))


if __name__ == "__main__":
    unittest.main()
