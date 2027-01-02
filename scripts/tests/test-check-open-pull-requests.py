#!/usr/bin/env python3
"""Tests scripts/check-open-pull-requests.py on a throwaway repository with a pretend `gh` and the real pre-commit.

To run the tests, install pre-commit (https://pre-commit.com/) and PyYAML
(https://pyyaml.org/). Then run this command:

    python3 scripts/tests/test-check-open-pull-requests.py

"""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "check-open-pull-requests.py"
# The tests run without these variables. A git hook sets them, and with them the tests
# would use your own repository.
LEFT_OUT = ("GIT_", "PRE_COMMIT", "SKIP")
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith(LEFT_OUT)}
IDENTITY = ("-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false")
# The pretend `gh` only lists the open pull requests. For any other request, it fails.
GH = """#!/bin/sh
case "$*" in
    "api --paginate --jq .[] "*"/pulls?state=open"*) cat "$TOOLS/open" ;;
    *) exit 1 ;;
esac
"""
HOME = {"full_name": "home/trains"}
NOTHING_FOUND = "No open pull request fails our quick checks because of your change.\n"

# The script prints this text if the diesel engine of pull request 1 breaks a new check.
REPORT = """These problems can push a pull request out of the merge queue:

Pull request 1, Add engine: this check fails: no diesel
    - hook id: diesel
    - exit code: 1
    engine.txt:1:a diesel engine

Tell the people who work on these pull requests. If a line above is in your change, repair it.
"""


def hook(name, word, **settings):
    """Returns a check that refuses a word."""
    return {"id": name, "name": f"no {name}", "language": "pygrep", "entry": word, "files": r"\.txt$"} | settings


def settings_with(*hooks):
    # JSON is also YAML, so pre-commit can read this text.
    return json.dumps({"repos": [{"repo": "local", "hooks": hooks}]}, indent=1)


OLD_CHECK = hook("steam", "steam")
NEW_CHECK = hook("diesel", "diesel")


@unittest.skipIf(os.name == "nt", "the pretend gh is a shell script")
class CheckOpenPullRequests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = Path(folder.name).resolve()
        self.clone = self.top / "clone"
        self.pulls = []
        gh = self.top / "gh"
        gh.write_text(GH, encoding="utf-8")
        gh.chmod(0o755)
        self.environment = ENVIRONMENT | {"PATH": f"{self.top}:{ENVIRONMENT['PATH']}", "TOOLS": str(self.top)}
        self.clone.mkdir()
        self.git("init", "-q", "-b", "main")
        self.git("init", "-q", "--bare", "-b", "main", "../origin")
        self.git("remote", "add", "origin", str(self.top / "origin"))
        self.branch("main", {".pre-commit-config.yaml": settings_with(OLD_CHECK), "car.txt": "car\n"})

    def git(self, *arguments, folder=None):
        command = ["git", *IDENTITY, *arguments]
        done = subprocess.run(
            command, cwd=folder or self.clone, env=ENVIRONMENT, check=True, capture_output=True, text=True
        )
        return done.stdout.strip()

    def branch(self, name, files):
        """Commits the files on a branch that starts at main, and pushes the branch."""
        if name != "main":
            self.git("checkout", "-q", "-b", name, "main")

        for path, text in files.items():
            file = self.clone / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(text, encoding="utf-8")

        self.git("add", "--all")
        self.git("commit", "-q", "-m", "change")
        self.git("push", "-q", "origin", name)
        return self.git("rev-parse", "HEAD")

    def open_pull(self, name, files, repository=HOME, opened_by="User"):
        """Opens a pull request. The numbers start at 1."""
        head = {"sha": self.branch(name, files), "ref": name, "repo": repository}
        pull = {"number": len(self.pulls) + 1, "title": f"Add {name}", "head": head, "base": {"repo": HOME}}
        pull["user"] = {"type": opened_by}
        self.pulls.append(pull)

    def replace_pre_commit(self):
        """Replaces pre-commit with a program that always fails. The script then reports an error if it starts that program."""
        program = self.top / "pre-commit"
        program.write_text("#!/bin/sh\necho started; exit 3\n", encoding="utf-8")
        program.chmod(0o755)

    def run_script(self, folder=None, **settings):
        listed = "".join(f"{json.dumps(pull)}\n" for pull in self.pulls)
        (self.top / "open").write_text(listed, encoding="utf-8")
        done = subprocess.run(
            [sys.executable, str(SCRIPT)],
            cwd=folder or self.clone,
            env=self.environment | settings,
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual((done.returncode, done.stderr), (0, ""), done.stdout)
        return done.stdout

    def test_names_a_pull_request_that_breaks_my_new_check(self):
        self.open_pull("engine", {"engine.txt": "a diesel engine\n"})
        self.open_pull("caboose", {"caboose.txt": "a caboose\n"})
        other_check = hook("tender", "tender")
        self.branch("mine", {".pre-commit-config.yaml": settings_with(OLD_CHECK, NEW_CHECK, other_check)})
        self.assertEqual(self.run_script(), REPORT)

    def test_fetches_a_pull_request_that_this_clone_does_not_have(self):
        self.open_pull("engine", {"engine.txt": "a diesel engine\n"})
        self.branch("mine", {".pre-commit-config.yaml": settings_with(OLD_CHECK, NEW_CHECK)})
        new = self.top / "new"
        origin = (self.top / "origin").as_uri()
        self.git("clone", "-q", "--single-branch", "--branch", "mine", origin, str(new), folder=self.top)
        self.assertEqual(self.run_script(new), REPORT)

    def test_runs_the_checks_that_are_only_for_agents(self):
        self.open_pull("engine", {"engine.txt": "a diesel engine\n"})
        command = 'sh -c \'[ "$(git config dispatchr.agent)" != true ] || ! grep diesel "$@"\' sh'
        check = hook("agent", command, language="unsupported")
        self.branch("mine", {".pre-commit-config.yaml": settings_with(OLD_CHECK, check)})
        self.assertIn("Add engine: this check fails: no agent\n", self.run_script())

    def test_shows_how_to_use_the_script(self):
        done = subprocess.run([sys.executable, str(SCRIPT), "--help"], check=True, capture_output=True, text=True)
        self.assertIn("\n    python3 scripts/check-open-pull-requests.py\n", done.stdout)

    def test_names_a_pull_request_whose_new_check_my_change_breaks(self):
        self.open_pull("check", {".pre-commit-config.yaml": settings_with(OLD_CHECK, NEW_CHECK)})
        self.branch("mine", {"engine.txt": "a diesel engine\n"})
        self.assertIn("Pull request 1, Add check: this check fails: no diesel\n", self.run_script())

    def test_finds_a_change_to_the_script_of_a_check(self):
        script = hook("crossing", "sh scripts/check-crossing.sh", language="unsupported")
        old = {".pre-commit-config.yaml": settings_with(script), "scripts/check-crossing.sh": "exit 0\n"}
        self.branch("main", old)
        self.open_pull("crossing", {"crossing.txt": "crossing\n"})
        self.branch("mine", {"scripts/check-crossing.sh": "! grep crossing $*\n"})
        self.assertIn("Pull request 1, Add crossing: this check fails: no crossing\n", self.run_script())

    def test_finds_a_new_release_of_a_check_from_another_project(self):
        project = self.top / "project"
        project.mkdir()
        self.git("init", "-q", folder=project)
        releases = []
        for word in ("steam", "diesel"):
            (project / ".pre-commit-hooks.yaml").write_text(json.dumps([hook("word", word)]), encoding="utf-8")
            self.git("add", "--all", folder=project)
            self.git("commit", "-q", "-m", word, folder=project)
            revision = self.git("rev-parse", "HEAD", folder=project)
            releases.append(json.dumps({"repos": [{"repo": str(project), "rev": revision, "hooks": [{"id": "word"}]}]}))

        self.branch("main", {".pre-commit-config.yaml": releases[0]})
        self.open_pull("engine", {"engine.txt": "a diesel engine\n"})
        self.branch("mine", {".pre-commit-config.yaml": releases[1]})
        self.assertIn("Pull request 1, Add engine: this check fails: no word\n", self.run_script())

    def test_leaves_out_a_failure_that_one_change_has_alone(self):
        self.open_pull("engine", {"engine.txt": "a steam engine\n"})
        self.branch("mine", {".pre-commit-config.yaml": settings_with(OLD_CHECK, NEW_CHECK), "my.txt": "diesel\n"})
        self.assertEqual(self.run_script(), NOTHING_FOUND)

    def test_runs_nothing_if_no_change_edits_a_quick_check(self):
        self.open_pull("engine", {"engine.txt": "a diesel engine\n"})
        # The script does not count any of these three hooks as a quick check.
        more = (
            hook("slow", "diesel", stages=["manual"]),
            hook("tests", "diesel", alias="program-tests"),
            hook("script", "sh scripts/tests/test-engine.sh"),
        )
        self.branch("mine", {".pre-commit-config.yaml": settings_with(OLD_CHECK, *more), "notes.md": "notes\n"})
        self.replace_pre_commit()
        self.assertEqual(self.run_script(), NOTHING_FOUND)

    def test_skips_the_hooks_that_are_not_quick_checks(self):
        self.open_pull("engine", {"engine.txt": "a diesel engine\n"})
        more = (
            hook("slow", "diesel", stages=["pre-commit"]),
            hook("tests", "diesel", alias="program-tests"),
            hook("script", "sh scripts/tests/test-engine.sh", language="unsupported"),
            hook("caboose", "caboose"),
        )
        self.branch("mine", {".pre-commit-config.yaml": settings_with(OLD_CHECK, *more)})
        self.assertEqual(self.run_script(), NOTHING_FOUND)

    def test_skips_a_pull_request_from_a_fork_or_a_program(self):
        stranger = {"full_name": "stranger/trains"}
        ran = self.top / "ran"
        code = hook("code", f"sh -c 'touch {ran}'", language="unsupported")
        files = {".pre-commit-config.yaml": settings_with(OLD_CHECK, code)}
        self.open_pull("fork", files, stranger)
        self.open_pull("deleted-fork", files, None)
        self.open_pull("new-release", files, opened_by="Bot")

        self.open_pull("check", {".pre-commit-config.yaml": settings_with(OLD_CHECK, NEW_CHECK)})
        self.branch("mine", {"engine.txt": "a diesel engine\n"})
        said = self.run_script()
        self.assertIn("The script skips these pull requests from a fork or from a program: 1, 2, 3.\n", said)
        self.assertIn("Pull request 4, Add check: this check fails: no diesel\n", said)
        self.assertFalse(ran.exists())

    def test_leaves_my_own_pull_request_out(self):
        new = {".pre-commit-config.yaml": settings_with(OLD_CHECK, NEW_CHECK), "engine.txt": "engine\n"}
        self.open_pull("mine", new)
        pushed = self.git("rev-parse", "HEAD")
        self.replace_pre_commit()
        self.assertEqual(self.run_script(), NOTHING_FOUND)
        self.git("checkout", "-q", "--detach", "main")
        settings = {"PRE_COMMIT_TO_REF": pushed, "PRE_COMMIT_REMOTE_BRANCH": "refs/heads/mine"}
        self.assertEqual(self.run_script(**settings), NOTHING_FOUND)

    def test_checks_the_pushed_commit_and_ignores_the_settings_of_the_push(self):
        self.open_pull("engine", {"engine.txt": "a diesel engine\n"})
        pushed = self.branch("mine", {".pre-commit-config.yaml": settings_with(OLD_CHECK, NEW_CHECK)})
        self.git("checkout", "-q", "main")
        settings = {
            "PRE_COMMIT_TO_REF": pushed,
            "PRE_COMMIT_REMOTE_BRANCH": "refs/heads/mine",
            "GIT_DIR": str(self.clone / ".git"),
            "GIT_INDEX_FILE": str(self.clone / ".git/index"),
            "GIT_WORK_TREE": str(self.clone),
        }
        before = self.git("status", "--porcelain", "--branch")
        self.assertIn("Add engine: this check fails: no diesel\n", self.run_script(**settings))
        self.assertEqual(self.git("status", "--porcelain", "--branch"), before)

    def test_names_a_pull_request_with_a_conflict_and_goes_on(self):
        self.open_pull("conflict", {"car.txt": "boxcar\n"})
        self.open_pull("engine", {"engine.txt": "a diesel engine\n"})
        self.branch("mine", {".pre-commit-config.yaml": settings_with(OLD_CHECK, NEW_CHECK), "car.txt": "tank car\n"})
        said = self.run_script()
        self.assertIn("Pull request 1, Add conflict: the script checked nothing, because git found a conflict.\n", said)
        self.assertIn("Pull request 2, Add engine: this check fails", said)

    def test_goes_on_after_a_pull_request_with_broken_settings(self):
        for number, broken in enumerate(("repos: [", "{}", "repos: [{hooks: [{name: steam}]}]", "repos: [steam]")):
            self.open_pull(f"broken-{number}", {".pre-commit-config.yaml": broken})

        self.open_pull("check", {".pre-commit-config.yaml": settings_with(NEW_CHECK)})
        self.branch("mine", {"engine.txt": "a diesel engine\n"})
        said = self.run_script()
        for number in range(4):
            expected = (
                f"Add broken-{number}: the script could not finish. .pre-commit-config.yaml has a mistake in commit "
            )
            self.assertIn(expected, said)

        self.assertIn("Pull request 5, Add check: this check fails: no diesel\n", said)

    def test_shows_a_line_with_bytes_that_are_not_utf_8(self):
        self.open_pull("check", {".pre-commit-config.yaml": settings_with(NEW_CHECK)})
        (self.clone / "engine.txt").write_bytes(b"a diesel engine \xff\n")
        self.branch("mine", {})
        self.assertIn("engine.txt:1:a diesel engine", self.run_script())

    def test_says_why_it_could_not_finish(self):
        self.open_pull("engine", {"engine.txt": "a diesel engine\n"})
        self.branch("mine", {".pre-commit-config.yaml": settings_with(OLD_CHECK, NEW_CHECK | {"language": "steam"})})
        said = self.run_script()
        self.assertIn("Add engine: the script could not finish. pre-commit could not run:\n", said)
        self.assertIn("InvalidConfigError", said)
        (self.top / "gh").write_text("#!/bin/sh\necho no network; exit 1\n", encoding="utf-8")
        said = self.run_script()
        self.assertEqual(said, "The script could not check the open pull requests. gh api --paginate: no network\n")


if __name__ == "__main__":
    unittest.main()
