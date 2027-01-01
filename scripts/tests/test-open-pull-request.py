#!/usr/bin/env python3
"""Tests scripts/open-pull-request.py on a throwaway repository with a pretend `gh` and a pretend `pre-commit`.

To run the tests:

    python3 scripts/tests/test-open-pull-request.py

"""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "open-pull-request.py"
# The tests run without these variables. A git hook sets the GIT_ variables, and with
# them the tests would use your own repository. Claude Code
# (https://claude.com/product/claude-code) sets the last variable, and with it every
# test would run with the rules for agents.
LEFT_OUT = ("GIT_", "PRE_COMMIT_", "CLAUDE_CODE_CHILD_SESSION")
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith(LEFT_OUT)}
IDENTITY = ("-c", "user.name=test", "-c", "user.email=test@example.invalid")
# The pretend `gh` answers with the open pull requests, one on each line. It also
# reports whether the repository is a fork, and gives the base branch, the newest
# commit, and the title of pull request 5. If it is asked to change something, it saves the request.
GH = """#!/bin/sh
case "$*" in
    *"-X "*) echo "$*" >>"$TOOLS/sent"; cat >"$TOOLS/fields"; echo '{"html_url": "https://example.invalid/7"}' ;;
    "api --jq .fork repos/{owner}/{repo}") cat "$TOOLS/fork" ;;
    "api --jq .base.ref repos/{owner}/{repo}/pulls/5") echo main ;;
    "api --jq .title repos/{owner}/{repo}/pulls/5") cat "$TOOLS/title" ;;
    "api --jq .head.sha repos/{owner}/{repo}/pulls/5") git ls-remote origin mine | cut -f1 ;;
    "api --paginate --jq .[] "*"/pulls?state=open"*) cat "$TOOLS/open" ;;
    *) exit 1 ;;
esac
"""
# The pretend `pre-commit` refuses the word "slop" if the setting for agents is on.
# It stops with an error if the hook `vale-sync` did not run first. If a test puts
# an exit code in the file `vale-code`, the hook `vale` ends with that code. The real
# pre-commit prints the exit code of a hook that failed, and then ends with status 1.
PRE_COMMIT = """#!/bin/sh
if [ "$2" = vale-sync ]; then
    touch "$TOOLS/synced"
    ! cat "$TOOLS/sync-error" 2>/dev/null
    exit
fi
if [ "$1 $2 $3" != "run vale --files" ] || ! [ -e "$TOOLS/synced" ]; then
    echo "wrong use of pre-commit"
    exit 1
fi
[ "$(git config dispatchr.agent)" = true ] || exit 0
code=$(cat "$TOOLS/vale-code" 2>/dev/null)
if [ -n "$code" ] || grep -n slop "$4"; then
    printf -- '- hook id: vale\\n- exit code: %s\\n' "${code:-1}"
    exit 1
fi
"""
VALE = "  - repo: https://github.com/vale-cli/vale\n    rev: {}\n  - repo: other\n    rev: {}\n"
MARK = "\n\nAssisted-by: LLM\n"


@unittest.skipIf(os.name == "nt", "the pretend tools are shell scripts")
class OpenPullRequest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = Path(folder.name).resolve()
        self.clone = self.top / "clone"
        self.tools = self.top / "tools"
        self.tools.mkdir()
        for name, text in (("gh", GH), ("pre-commit", PRE_COMMIT)):
            (self.tools / name).write_text(text, encoding="utf-8")
            (self.tools / name).chmod(0o755)

        self.environment = ENVIRONMENT | {"PATH": f"{self.tools}:{ENVIRONMENT['PATH']}", "TOOLS": str(self.tools)}
        self.clone.mkdir()
        self.git("init", "-q", "-b", "main")
        self.git("init", "-q", "--bare", "../origin")
        self.git("remote", "add", "origin", "../origin")
        (self.tools / "fork").write_text("false\n", encoding="utf-8")
        (self.tools / "title").write_text("My change\n", encoding="utf-8")
        files = {"car.txt": "old\n", "engine.txt": "old\n", ".vale.ini": "old\n"}
        self.commit("main", files | {".pre-commit-config.yaml": VALE.format("v1", "v1")})
        self.others()
        self.git("checkout", "-q", "-b", "mine")
        self.commit("mine", {"car.txt": "mine\n"})

    def git(self, *arguments):
        command = ["git", *IDENTITY, *arguments]
        return subprocess.check_output(command, cwd=self.clone, env=ENVIRONMENT, text=True).strip()

    def commit(self, branch, files, message=None):
        """Commits the files, pushes them to a branch of `origin`, and returns the commit."""
        for name, text in files.items():
            (self.clone / name).write_text(text, encoding="utf-8")

        self.git("add", "--all")
        self.git("commit", "-q", "-m", message or branch)
        self.git("push", "-q", "origin", f"HEAD:refs/heads/{branch}")
        return self.git("rev-parse", "HEAD")

    def commit_from_main(self, branch, files, message=None):
        """Makes a commit on top of the first commit of main, and then goes back to the branch `mine`."""
        self.git("checkout", "-q", "main")
        self.git("checkout", "-q", "--detach")
        commit = self.commit(branch, files, message)
        self.git("checkout", "-q", "mine")
        return commit

    def others(self, *found):
        """Sets the open pull requests that the pretend `gh` lists."""
        (self.tools / "open").write_text("\n".join(map(json.dumps, found)), encoding="utf-8")

    def other(self, number, files):
        """Pushes a branch for another open pull request. Returns the pull request in the form that `gh` prints."""
        commit = self.commit_from_main(f"other-{number}", files)
        return {"number": number, "title": f"Change {number}", "head": {"sha": commit}}

    def run_script(self, *arguments, text="Good words." + MARK, status=0):
        path = self.top / "text.md"
        path.write_text(text, encoding="utf-8")
        command = [sys.executable, str(SCRIPT), str(path), *arguments]
        done = subprocess.run(
            command, cwd=self.clone, env=self.environment, capture_output=True, text=True, check=False
        )
        self.assertEqual(done.returncode, status, done.stdout + done.stderr)
        self.assertEqual((self.tools / "sent").exists(), status == 0 and "--dry-run" not in arguments)
        return done.stdout + done.stderr

    def fields(self):
        return json.loads((self.tools / "fields").read_text(encoding="utf-8"))

    def sent(self):
        return (self.tools / "sent").read_text(encoding="utf-8")

    def test_opens_a_good_pull_request(self):
        said = self.run_script("--title", "My change", "--draft")
        self.assertIn("https://example.invalid/7", said)
        self.assertIn("-X POST repos/{owner}/{repo}/pulls --input -", self.sent())
        wanted = {"title": "My change", "body": "Good words." + MARK, "head": "mine", "base": "main", "draft": True}
        self.assertEqual(self.fields(), wanted)

    def test_refuses_the_wording_of_an_agent(self):
        self.assertIn("slop", self.run_script("--title", "My change", text="This is slop." + MARK, status=1))

    def test_refuses_the_wording_of_a_title(self):
        self.assertIn("slop", self.run_script("--title", "Add slop", status=1))

    def test_an_edit_checks_the_title_on_github(self):
        (self.tools / "title").write_text("Add slop\n", encoding="utf-8")
        self.assertIn("slop", self.run_script("--edit", "5", status=1))

    def test_a_person_may_choose_any_title(self):
        self.run_script("--title", "Add slop", text="Good words.")
        self.assertEqual((self.fields()["title"], self.fields()["body"]), ("Add slop", "Good words."))

    def test_refuses_the_wording_of_an_edit(self):
        self.assertIn("slop", self.run_script("--edit", "5", text="This is slop." + MARK, status=1))

    def test_lists_the_models_of_every_commit(self):
        for model in ("Claude Sonnet 5.6 Low", "GPT-6 High", "Claude Sonnet 5.6 Low"):
            self.commit("mine", {"car.txt": model}, f"Paint the car\n\nIt was rusty.\n\nAssisted-by: {model}")

        self.commit_from_main("main", {"engine.txt": "new"}, "Oil the engine\n\nAssisted-by: GPT-7 Low")
        wanted = "Good words.\n\nAssisted-by: Claude Sonnet 5.6 Low\nAssisted-by: GPT-6 High\n"
        for options in (["--title", "My change"], ["--edit", "5"]):
            with self.subTest(options=options):
                self.run_script(*options)
                self.assertEqual(self.fields()["body"], wanted)
                self.assertEqual((self.top / "text.md").read_text(encoding="utf-8"), "Good words." + MARK)

    def test_names_no_model_in_the_description_of_a_person(self):
        self.commit("mine", {"car.txt": "red"}, "Paint the car\n\nIt was rusty.\n\nAssisted-by: GPT-6 High")
        self.run_script("--title", "My change", text="Good words.")
        self.assertEqual(self.fields()["body"], "Good words.")

    def test_edits_only_the_description(self):
        self.run_script("--edit", "5")
        self.assertIn("-X PATCH repos/{owner}/{repo}/pulls/5 ", self.sent())
        self.assertEqual(self.fields(), {"body": "Good words." + MARK})

    def test_keeps_the_git_settings_from_the_environment(self):
        self.environment |= {"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "a.b", "GIT_CONFIG_VALUE_0": "c"}
        self.run_script("--title", "My change", text="This is slop." + MARK, status=1)

    def test_skips_the_wording_of_a_person(self):
        self.run_script("--title", "My change", text="This is slop.")

    def test_checks_every_description_in_the_clone_of_an_agent(self):
        self.git("config", "dispatchr.agent", "true")
        self.run_script("--title", "My change", text="This is slop.", status=1)

    def test_a_dry_run_sends_nothing(self):
        self.assertIn("Every check passed.", self.run_script("--title", "My change", "--dry-run"))

    def test_refuses_a_commit_that_is_not_pushed(self):
        self.git("commit", "-q", "--allow-empty", "-m", "More")
        self.assertIn("Push the branch first", self.run_script("--title", "My change", status=1))

    def test_refuses_an_mvp_branch(self):
        self.git("checkout", "-q", "-b", "mvp/cars")
        self.git("push", "-q", "origin", "mvp/cars")
        self.assertIn("An MVP branch is never merged into main", self.run_script("--title", "My change", status=1))

    def test_refuses_a_commit_from_an_mvp_branch(self):
        self.git("push", "-q", "origin", "mine:mvp/cars")
        said = self.run_script("--title", "My change", status=1)
        self.assertIn("are also on an MVP branch", said)
        self.assertRegex(said, "  [0-9a-f]+ mine\n")

    def test_refuses_a_commit_that_reached_an_mvp_branch_through_a_merge(self):
        self.commit_from_main("mvp/cars", {"engine.txt": "demo\n"})
        self.git("checkout", "-q", "--detach", "origin/mvp/cars")
        self.git("merge", "-q", "--no-ff", "-m", "Merge", "mine")
        self.git("push", "-q", "origin", "HEAD:refs/heads/mvp/cars")
        self.git("checkout", "-q", "mine")
        self.assertIn("are also on an MVP branch", self.run_script("--title", "My change", status=1))

    def test_accepts_new_commits_next_to_an_mvp_branch(self):
        self.commit_from_main("mvp/cars", {"engine.txt": "demo\n"})
        self.run_script("--title", "My change")

    def test_refuses_a_conflict_with_main(self):
        self.commit_from_main("main", {"car.txt": "theirs\n"})
        said = self.run_script("--title", "My change", status=1)
        self.assertIn("conflict with main in these files:\n  car.txt", said)

    def test_refuses_old_wording_rules(self):
        self.commit_from_main("main", {".vale.ini": "new\n"})
        self.assertIn("newer wording rules", self.run_script("--title", "My change", status=1))

    def test_refuses_an_old_script_of_the_wording_check(self):
        first = self.git("rev-parse", "main")
        for name in ("check-agent-wording.py", "find-agent-description.sh", "run-for-agents.sh", "vale-sync.sh"):
            with self.subTest(name):
                self.git("push", "-qf", "origin", f"{first}:refs/heads/main")
                (self.clone / "scripts").mkdir(exist_ok=True)
                self.commit_from_main("main", {f"scripts/{name}": "new\n"})
                self.assertIn("newer wording rules", self.run_script("--title", "My change", status=1))

    def test_refuses_old_wording_rules_of_a_person(self):
        self.commit_from_main("main", {".vale.ini": "new\n"})
        self.assertIn("newer wording rules", self.run_script("--title", "My change", text="Good words.", status=1))

    def test_refuses_an_old_version_of_vale(self):
        self.commit_from_main("main", {".pre-commit-config.yaml": VALE.format("v2", "v1")})
        self.assertIn("newer wording rules", self.run_script("--title", "My change", status=1))

    def test_accepts_the_same_new_version_of_vale(self):
        self.commit_from_main("main", {".pre-commit-config.yaml": VALE.format("v2", "v1")})
        self.commit("mine", {".pre-commit-config.yaml": VALE.format("v2", "v1")})
        self.run_script("--title", "My change")

    def test_accepts_a_branch_that_updates_vale(self):
        self.commit("mine", {".pre-commit-config.yaml": VALE.format("v2", "v1")})
        self.run_script("--title", "My change")

    def test_ignores_a_new_line_above_vale(self):
        self.git("config", "grep.lineNumber", "true")
        self.commit_from_main("main", {".pre-commit-config.yaml": "repos:\n" + VALE.format("v1", "v1")})
        self.run_script("--title", "My change")

    def test_ignores_a_newer_version_of_another_tool(self):
        self.commit_from_main("main", {".pre-commit-config.yaml": VALE.format("v1", "v2")})
        self.run_script("--title", "My change")

    def test_an_edit_refuses_old_wording_rules(self):
        self.commit_from_main("main", {".vale.ini": "new\n"})
        self.assertIn("The branch main has newer wording rules", self.run_script("--edit", "5", status=1))

    def test_an_edit_fetches_the_base_branch(self):
        self.commit_from_main("main", {".vale.ini": "new\n"})
        self.git("clone", "-q", "--single-branch", "--branch", "mine", f"file://{self.top}/origin", "../fresh")
        self.clone = self.top / "fresh"
        self.assertIn("newer wording rules", self.run_script("--edit", "5", status=1))

    def test_an_edit_by_a_person_needs_no_new_wording_rules(self):
        self.commit_from_main("main", {".vale.ini": "new\n"})
        self.run_script("--edit", "5", text="Good words.")

    def test_an_edit_refuses_the_options_for_a_new_pull_request(self):
        for options in (["--base", "main"], ["--draft"]):
            with self.subTest(options=options):
                self.assertIn(
                    f"{options[0]} works only with --title", self.run_script("--edit", "5", *options, status=2)
                )

    def test_refuses_a_repository_that_is_a_fork(self):
        (self.tools / "fork").write_text("true\n", encoding="utf-8")
        for options in (["--title", "My change"], ["--edit", "5"]):
            with self.subTest(options=options):
                self.assertIn("chose a fork", self.run_script(*options, status=2))

    def test_a_crash_of_vale_is_an_error(self):
        (self.tools / "vale-code").write_text("2", encoding="utf-8")
        said = self.run_script("--title", "My change", status=2)
        self.assertIn("exit code: 2", said)
        self.assertNotIn("refuses the description", said)

    def test_names_each_pull_request_with_a_conflict(self):
        first = self.other(3, {"car.txt": "theirs\n"})
        second = self.other(4, {"car.txt": "also\n"})
        self.others(first, second, self.other(5, {"engine.txt": "new\n"}))
        said = self.run_script("--title", "My change")
        self.assertIn("Pull request 3, Change 3:\n  car.txt\nPull request 4, Change 4:\n  car.txt\nAsk", said)
        self.assertLess(said.index("https://example.invalid/7"), said.index("Pull request 3"))
        self.assertNotIn("Change 5", said)

    def test_names_the_conflicts_beside_a_problem(self):
        self.others(self.other(3, {"car.txt": "theirs\n"}))
        said = self.run_script("--title", "My change", text="This is slop." + MARK, status=1)
        self.assertIn("slop", said)
        self.assertIn("Change 3", said)

    def test_fetches_the_commits_of_the_other_pull_requests(self):
        self.others(self.other(3, {"car.txt": "theirs\n"}))
        self.git("clone", "-q", "--single-branch", "--branch", "mine", f"file://{self.top}/origin", "../fresh")
        self.clone = self.top / "fresh"
        self.assertIn("Change 3", self.run_script("--title", "My change"))

    def test_fetches_the_history_of_a_shallow_clone(self):
        self.others(self.other(3, {"car.txt": "theirs\n"}))
        self.git("clone", "-q", "--depth", "1", "--branch", "mine", f"file://{self.top}/origin", "../fresh")
        self.clone = self.top / "fresh"
        self.assertIn("Change 3", self.run_script("--title", "My change"))

    def test_a_commit_that_git_cannot_join_is_an_error(self):
        self.git("checkout", "-q", "--orphan", "unrelated")
        commit = self.commit("unrelated", {"car.txt": "theirs\n"})
        self.git("checkout", "-q", "mine")
        self.others({"number": 3, "title": "Change 3", "head": {"sha": commit}})
        self.assertIn("unrelated histories", self.run_script("--title", "My change", status=2))

    def test_leaves_out_a_conflict_between_main_and_another_pull_request(self):
        self.others(self.other(3, {"engine.txt": "theirs\n"}))
        self.commit_from_main("main", {"engine.txt": "new\n"})
        self.git("fetch", "-q", "origin")
        self.git("merge", "-q", "origin/main")
        self.git("push", "-q", "origin", "mine")
        self.assertNotIn("Change 3", self.run_script("--title", "My change"))

    def test_names_a_conflict_in_a_file_that_main_changed_too(self):
        self.others(self.other(3, {"car.txt": "theirs\n"}))
        self.commit_from_main("main", {"car.txt": "new\n"})
        self.git("fetch", "-q", "origin")
        self.git("merge", "-q", "-X", "ours", "origin/main")
        self.commit("mine", {"car.txt": "mine again\n"})
        self.assertIn("Change 3", self.run_script("--title", "My change"))

    def test_a_missing_base_branch_is_an_error(self):
        said = self.run_script("--title", "My change", "--base", "gone", status=2)
        self.assertIn("has no branch gone", said)

    def test_needs_a_title_or_a_number(self):
        self.assertIn("--title", self.run_script(status=2))

    def test_a_failure_to_fetch_the_wording_rules_is_an_error(self):
        (self.tools / "sync-error").write_text("no network", encoding="utf-8")
        self.assertIn("no network", self.run_script("--title", "My change", status=2))

    def test_a_crash_of_pre_commit_is_an_error(self):
        path = self.tools / "pre-commit"
        path.write_text('#!/bin/sh\n[ "$2" = vale-sync ] || { echo "no settings file"; exit 1; }\n', encoding="utf-8")
        self.assertIn("no settings file", self.run_script("--title", "My change", status=2))

    def test_a_failure_of_github_is_an_error(self):
        (self.tools / "open").unlink()
        self.assertIn("No such file", self.run_script("--title", "My change", status=2))


if __name__ == "__main__":
    unittest.main()
