#!/usr/bin/env python3
"""Tests scripts/back-out-red-change.py.

Each test makes a small git repository with made-up pull requests. A stand-in for gh
(https://cli.github.com/) answers the script's questions and writes down each change
that the script makes on GitHub (https://github.com/). The made-up answers have the
same fields as the real ones. To print the steps of every case, add --verbose.

    python3 scripts/tests/test-back-out-red-change.py
"""

import contextlib
import importlib.util
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent.parent
SCRIPT = ROOT / "scripts" / "back-out-red-change.py"
SPEC = importlib.util.spec_from_file_location("back_out_red_change", SCRIPT)
script = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = script
SPEC.loader.exec_module(script)

LINES = "".join(f"{number}\n" for number in range(9))
RUN = "https://github.com/example/railroad/actions/runs"
GH = """#!/usr/bin/env python3
import json, os, pathlib, sys
folder = pathlib.Path(__file__).parent
answers = json.loads((folder / "answers.json").read_text())
arguments = [part.removeprefix("repos/{owner}/{repo}/") for part in sys.argv[1:]]
if arguments[:3] == ["api", "-X", "POST"] or arguments[:2] == ["api", "graphql"]:
    call = {"token": os.environ["GH_TOKEN"], "path": arguments[3 if "-X" in arguments else 1]}
    rest = arguments[arguments.index(call["path"]) + 1:]
    if call["path"] == answers.get("refuse"):
        sys.exit("gh: Forbidden (HTTP 403)")
    if rest[::2] != ["-f"] * (len(rest) // 2):
        sys.exit("gh: a wrong option")
    call |= dict(field.split("=", 1) for field in rest[1::2])
    with open(folder / "calls", "a") as calls:
        print(json.dumps(call), file=calls)
    if call["path"].endswith("/comments"):
        answers.setdefault(call["path"] + "?per_page=100", []).append(
            call | {"user": {"login": "github-actions[bot]"}}
        )
        (folder / "answers.json").write_text(json.dumps(answers))
    sys.exit()
command, path, *options = arguments
empty = {"workflow_runs": []} if path.startswith("actions/") else []
answer = answers.get(path, empty)
if command != "api" or answer == "outage":
    sys.exit("gh: Bad Gateway (HTTP 502)")
if options:
    if options not in (["--paginate", "--jq", ".[]"], ["--paginate", "--jq", ".jobs[]"]):
        sys.exit("gh: a wrong option")
    items = answer["jobs"] if options[2] == ".jobs[]" else answer
    for item in items:
        print(json.dumps(item))
else:
    print(json.dumps(answer))
"""

# During a commit, git sets variables that point to the real repository.
for variable in [name for name in os.environ if name.startswith("GIT_")]:
    del os.environ[variable]


def git(*arguments):
    identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"]
    done = subprocess.run(["git", *identity, *arguments], capture_output=True, text=True, check=True)
    return done.stdout.strip()


class BackOutTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        self.folder = Path(folder.name)
        self.answers = {}
        self.jobs = 0
        (self.folder / "gh").write_text(GH, encoding="utf-8")
        (self.folder / "gh").chmod(0o755)
        variables = {
            "PATH": f"{self.folder}:{os.environ['PATH']}",
            "GH_TOKEN": "workflow",
            "APP_TOKEN": "app",
            "APP_SLUG": "back-out-app",
        }
        change = mock.patch.dict(os.environ, variables)
        change.start()
        self.addCleanup(change.stop)

        os.chdir(self.folder)
        git("init", "-q", "--bare", "-b", "main", "origin")
        git("init", "-q", "-b", "main", "clone")
        os.chdir("clone")
        git("remote", "add", "origin", "../origin")
        hook = Path(".git/hooks/pre-push")
        hook.parent.mkdir(exist_ok=True)
        hook.write_text('#!/bin/sh\necho "$GH_TOKEN" >>../push-tokens\n', encoding="utf-8")
        hook.chmod(0o755)
        self.good = self.save({"a.txt": LINES, "b.txt": LINES})
        self.run_on("main", "success", self.good)

    def save(self, files):
        for name, text in files.items():
            Path(name).parent.mkdir(parents=True, exist_ok=True)
            Path(name).write_text(text, encoding="utf-8")
        git("add", "-A")
        git("commit", "-q", "-m", "Change a file")
        git("push", "-q", "--no-verify", "origin", "main")
        return git("rev-parse", "HEAD")

    def run_on(self, branch, conclusion, commit="", attempt=1, **jobs):
        """Adds a run of ci.yml. The newest run comes first, as on GitHub.

        `jobs` has the result of each job, such as `check="failure"`.
        """
        self.jobs += 1
        status = "completed" if conclusion else "in_progress"
        run = {"id": self.jobs, "head_sha": commit, "status": status, "conclusion": conclusion}
        run |= {"run_attempt": attempt, "html_url": f"{RUN}/{self.jobs}"}
        path = f"actions/workflows/ci.yml/runs?branch={branch}&event=push&per_page=100"
        self.answers.setdefault(path, {"workflow_runs": []})["workflow_runs"].insert(0, run)
        listed = [{"name": name, "conclusion": result, "run_attempt": attempt} for name, result in jobs.items()]
        self.answers[f"actions/runs/{self.jobs}/jobs?per_page=100"] = {"jobs": listed}
        first = [{"name": "speed", "conclusion": "failure", "run_attempt": 1}] if attempt > 1 else []
        self.answers[f"actions/runs/{self.jobs}/jobs?filter=all&per_page=100"] = {"jobs": first + listed}

    def merge(self, number, *changes, title="Move a signal"):
        """Merges a made-up pull request. Each of its commits changes some files."""
        for files in changes:
            pull = {"number": number, "title": title, "merged_at": "2026-12-31T00:00:00Z", "base": {"ref": "main"}}
            closed = pull | {"number": 70, "merged_at": None}
            stacked = pull | {"number": 71, "base": {"ref": "other"}}
            self.answers[f"commits/{self.save(files)}/pulls"] = [closed, stacked, pull]

    def main_fails(self, attempt=2, **jobs):
        self.run_on("main", "failure", git("rev-parse", "HEAD"), attempt, **(jobs or {"check": "failure"}))

    def trial(self, name, conclusion, **jobs):
        self.run_on(f"trial/{self.good[:12]}/{name}", conclusion, **(jobs or {"check": conclusion}))

    def step(self, *arguments):
        """Runs the script once and returns what it printed."""
        (self.folder / "answers.json").write_text(json.dumps(self.answers), encoding="utf-8")
        with contextlib.redirect_stdout(io.StringIO()) as printed, mock.patch.object(sys, "argv", ["it", *arguments]):
            script.main()
        self.answers = json.loads((self.folder / "answers.json").read_text(encoding="utf-8"))
        said = printed.getvalue()
        if "--verbose" in sys.argv:
            print(f"\n  {self._testMethodName}\n    " + said.strip().replace("\n", "\n    "))
        return said

    def calls(self):
        """Returns the changes that the script made on GitHub since the last call of this function."""
        log = self.folder / "calls"
        lines = log.read_text(encoding="utf-8").splitlines() if log.exists() else []
        log.unlink(missing_ok=True)
        return [json.loads(line) for line in lines]

    def pushed(self):
        """Returns the branches that the script pushed, and the commit of each one."""
        lines = git("ls-remote", "--heads", "origin").splitlines()
        heads = {line.split("\t")[1].removeprefix("refs/heads/"): line.split("\t")[0] for line in lines}
        del heads["main"]
        if heads:
            tokens = (self.folder / "push-tokens").read_text(encoding="utf-8")
            self.assertEqual(set(tokens.splitlines()), {"app"})
        return heads

    def test_main_passes(self):
        self.assertEqual(self.step(), "The newest finished run on main passed.\n")
        self.assertEqual((self.calls(), self.pushed()), ([], {}))

    def test_main_has_no_finished_run(self):
        self.answers.clear()
        self.assertEqual(self.step(), "The newest finished run on main passed.\n")

    def test_no_run_passed(self):
        self.answers.clear()
        self.main_fails()
        with self.assertRaisesRegex(LookupError, "None of the newest"):
            self.step()

    def test_a_commit_without_a_pull_request(self):
        self.save({"a.txt": "1"})
        self.main_fails()
        with self.assertRaisesRegex(LookupError, "came from no pull request"):
            self.step()

    def test_a_first_failure_runs_again(self):
        self.merge(1, {"a.txt": "1"})
        self.main_fails(attempt=1)
        self.assertEqual(self.step(), "Next step: repeat.\nRun the failed jobs again\n")
        self.assertEqual(self.calls(), [{"token": "app", "path": "actions/runs/2/rerun-failed-jobs"}])
        self.assertEqual(self.pushed(), {})

    def test_a_waiting_run_does_not_hide_a_failure(self):
        self.merge(1, {"a.txt": "1"})
        self.main_fails(attempt=1)
        self.run_on("main", None)
        self.run_on("main", "cancelled")
        self.assertIn("Next step: repeat", self.step())

    def test_a_failure_at_random_goes_on_the_list_once(self):
        issues = "issues?creator=github-actions%5Bbot%5D&state=all&per_page=100"
        title = "Checks that failed at random"
        text = f"`speed` failed and then passed, although no file changed: {RUN}/2"
        opened = [{"token": "workflow", "path": "issues", "title": title, "body": text}]
        self.run_on("main", "success", self.good, attempt=2, check="success")
        self.answers[issues] = [{"title": "Another issue", "number": 4, "state": "open", "body": text}]
        self.step()
        self.assertEqual(self.calls(), opened)
        self.answers[issues].append({"title": title, "number": 5, "state": "open", "body": text})
        self.step()
        self.assertEqual(self.calls(), [])
        # The end of this address looks like the address of run 2.
        self.answers[issues][1]["body"] = text.replace(f"{RUN}/2", f"{RUN}/22")
        self.step()
        self.assertEqual(self.calls(), [{"token": "workflow", "path": "issues/5/comments", "body": text}])
        self.step()
        self.assertEqual(self.calls(), [])
        # If someone closes the issue, the script does not add the old failures to a new issue.
        self.answers[issues][1]["state"] = "closed"
        self.step()
        self.assertEqual(self.calls(), [])
        self.answers["issues/5/comments?per_page=100"] = [{"body": text, "user": {"login": "someone"}}]
        self.step()
        self.assertEqual(self.calls(), opened)

    def test_a_canceled_run_that_passed_later(self):
        self.run_on("main", "success", self.good, attempt=2, check="success")
        self.answers["actions/runs/2/jobs?filter=all&per_page=100"] = {"jobs": []}
        self.step()
        self.assertEqual(self.calls(), [])

    def test_old_trials_are_deleted(self):
        refs = ["refs/heads/trial/0123456789ab/1", "refs/heads/trial/0123456789ab/good"]
        others = ["refs/heads/trial/new-signals", "refs/heads/trial/0123456789ab/good-idea"]
        git("push", "-q", "--no-verify", "origin", *(f"main:{ref}" for ref in refs + others))
        self.answers["git/matching-refs/heads/trial/"] = [{"ref": ref} for ref in refs + others]
        self.assertIn(f"Delete these branches: {', '.join(refs)}\n", self.step())
        self.assertEqual({f"refs/heads/{branch}" for branch in self.pushed()}, set(others))

    def test_a_single_change_gets_a_trial_too(self):
        """An outage can make main fail twice. The checks then pass in both trials, and the change stays."""
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        self.assertIn("Start trials: good, 1\n", self.step())
        folder = f"trial/{self.good[:12]}"
        self.assertEqual(set(self.pushed()), {f"{folder}/good", f"{folder}/1"})
        self.trial("good", "success")
        self.trial(1, "success")
        self.nothing_is_taken_out("so it may not be the cause", [1])

    def test_a_single_change_of_a_workflow(self):
        self.merge(1, {".github/workflows/ci.yml": "1"})
        self.main_fails()
        self.trial("good", "success")
        self.nothing_is_taken_out("the script cannot try it alone", [1])

    def test_the_same_trials_can_be_pushed_twice(self):
        """GitHub may not list the runs yet when the script starts again."""
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        self.step()
        before = self.pushed()
        with mock.patch.dict(os.environ, {"GIT_AUTHOR_DATE": "@1 +0000", "GIT_COMMITTER_DATE": "@1 +0000"}):
            self.step()
        self.assertEqual((self.pushed(), self.calls()), (before, []))
        date = git("show", "--no-patch", "--format=%cI", self.good)
        trial = before[f"trial/{self.good[:12]}/1"]
        self.assertEqual(git("show", "--no-patch", "--format=%aI %cI", trial), f"{date} {date}")

    def test_one_bad_change_is_taken_out_whole(self):
        self.merge(1, {"a.txt": LINES + "more\n"}, {"a.txt": LINES + "more\nmore\n", "new.txt": "new\n"})
        self.main_fails(check="failure", speed="timed_out", hygiene="success")
        self.trial("good", "success", check="success", speed="success")
        self.trial(1, "failure", check="failure", speed="timed_out")
        self.step()
        head = self.pushed()["back-out/1"]
        self.assertEqual(git("rev-parse", f"{head}^{{tree}}"), git("rev-parse", f"{self.good}^{{tree}}"))
        self.assertEqual(git("rev-parse", f"{head}^"), git("rev-parse", "main"))
        title = 'Back out "Move a signal"'
        reason = "Pull request #1 makes these jobs fail on main: `check`, `speed`."
        self.assertEqual(git("log", "-1", "--format=%B", head), f"{title}\n\n{reason}")
        robot = "github-actions[bot] 41898282+github-actions[bot]@users.noreply.github.com"
        self.assertEqual(git("log", "-1", "--format=%an %ae|%cn %ce", head), f"{robot}|{robot}")
        opened, comment = self.calls()
        self.assertEqual(
            [opened[key] for key in ("token", "path", "title", "head", "base")],
            ["app", "pulls", title, "back-out/1", "main"],
        )
        self.assertIn(reason, opened["body"])
        self.assertIn(f"{RUN}/2", opened["body"])
        self.assertEqual((comment["path"], comment["token"]), ("issues/1/comments", "workflow"))

    def test_the_bad_one_of_three_is_taken_out(self):
        self.merge(1, {"a.txt": "1\n" + LINES})
        self.merge(2, {"b.txt": "2\n" + LINES}, {"b.txt": "2\n2\n" + LINES})
        self.merge(3, {"c.txt": "3\n"})
        self.main_fails()
        self.assertIn("Start trials: good, 1, 2, 3\n", self.step())
        folder = f"trial/{self.good[:12]}"
        pushed = self.pushed()
        self.assertEqual(set(pushed), {f"{folder}/good", f"{folder}/1", f"{folder}/2", f"{folder}/3"})
        self.assertEqual(git("diff", "--name-only", self.good, pushed[f"{folder}/2"]), "b.txt")
        self.assertEqual(git("show", f"{pushed[f'{folder}/2']}:b.txt"), ("2\n2\n" + LINES).strip())
        for name, result in (("good", "success"), (1, "success"), (2, "failure"), (3, "success")):
            self.trial(name, result)
        self.step()
        self.assertEqual(git("diff", "--name-only", "main", self.pushed()["back-out/2"]), "b.txt")

    def test_a_merge_commit_is_taken_out_whole(self):
        git("checkout", "-q", "-b", "signals")
        for text in ("1\n", "1\n1\n"):
            Path("a.txt").write_text(text + LINES, encoding="utf-8")
            git("commit", "-q", "-a", "-m", "Change the same line twice")
        git("checkout", "-q", "main")
        git("merge", "-q", "--no-ff", "-m", "Merge the signals", "signals")
        git("push", "-q", "--no-verify", "origin", "main")
        pull = {"number": 1, "title": "Move a signal", "merged_at": "2026-12-31T00:00:00Z", "base": {"ref": "main"}}
        for sha in git("rev-list", f"{self.good}..main").splitlines():
            self.answers[f"commits/{sha}/pulls"] = [pull]
        self.main_fails()
        self.trial("good", "success")
        self.trial(1, "failure")
        self.assertIn("Open a pull request", self.step())
        head = self.pushed()["back-out/1"]
        self.assertEqual(git("rev-parse", f"{head}^{{tree}}"), git("rev-parse", f"{self.good}^{{tree}}"))
        self.assertEqual(script.changes_since(script.GitHub(dry_run=True), self.good, "main")[0].files, ["a.txt"])

    def test_the_script_waits_for_a_trial(self):
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        self.trial("good", None)
        self.trial(1, "failure")
        self.assertEqual(self.step(), "Next step: wait. The trials are still running.\n")

    def nothing_is_taken_out(self, reason, told):
        before = self.pushed()
        said = self.step()
        self.assertIn(reason, said)
        calls = self.calls()
        self.assertEqual([call["path"] for call in calls], [f"issues/{number}/comments" for number in told])
        self.assertTrue(
            all("These jobs fail on main: `check`. " in call["body"] and reason in call["body"] for call in calls)
        )
        self.assertEqual(self.pushed(), before)
        self.step()
        self.assertEqual(self.calls(), [])

    def test_two_changes_that_clash(self):
        self.merge(1, {"a.txt": "1"})
        self.merge(2, {"b.txt": "2"})
        self.main_fails()
        for name in ("good", 1, 2):
            self.trial(name, "success")
        self.nothing_is_taken_out("but they fail together", [1, 2])

    def merge_with_a_workflow(self):
        self.merge(1, {".github/workflows/ci.yml": "1"})
        self.merge(2, {"b.txt": "2"})
        self.main_fails()
        self.assertIn("Start trials: good, 2\n", self.step())
        self.assertEqual(set(self.pushed()), {f"trial/{self.good[:12]}/{name}" for name in ("good", 2)})
        self.trial("good", "success")

    def test_a_workflow_cannot_be_tried(self):
        self.merge_with_a_workflow()
        self.trial(2, "success")
        self.nothing_is_taken_out("the script cannot try it alone", [1])

    def test_a_bad_change_next_to_a_workflow(self):
        self.merge_with_a_workflow()
        self.trial(2, "failure")
        self.step()
        self.assertEqual(git("diff", "--name-only", "main", self.pushed()["back-out/2"]), "b.txt")

    def test_two_bad_changes(self):
        self.merge(1, {"a.txt": "1"})
        self.merge(2, {"b.txt": "2"})
        self.merge(3, {"c.txt": "3"})
        self.main_fails()
        for name, result in (("good", "success"), (1, "failure"), (2, "failure"), (3, "success")):
            self.trial(name, result)
        self.nothing_is_taken_out("More than one pull request fails alone", [1, 2])

    def test_a_cause_outside_our_files(self):
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        self.trial("good", "failure")
        self.trial(1, "failure")
        self.nothing_is_taken_out("the cause is outside our files", [1])

    def test_a_trial_that_did_not_run_the_failed_job(self):
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        self.trial(1, "failure")
        for result in ("skipped", "cancelled"):
            with self.subTest(result):
                self.trial("good", "failure", speed="failure", check=result)
                self.assertIn("did not finish", self.step())
        self.trial("good", "failure", speed="failure")
        self.assertIn("did not finish", self.step())

    def test_a_trial_that_fails_only_another_job(self):
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        self.trial("good", "failure", speed="failure", check="success")
        self.trial(1, "failure")
        self.assertIn("Next step: back out", self.step())

    def test_checks_that_did_not_start(self):
        self.merge(1, {"a.txt": "1"})
        self.run_on("main", "startup_failure", git("rev-parse", "HEAD"), 2)
        self.assertIn("The checks fail on main. GitHub could not start the checks", self.step())
        self.assertEqual(self.pushed(), {})

    def test_changes_that_build_on_each_other(self):
        self.merge(1, {"a.txt": "1\n"})
        self.merge(2, {"a.txt": "2\n"})
        self.main_fails()
        self.trial("good", "success")
        self.trial(1, "failure")
        self.nothing_is_taken_out("build on each other", [1, 2])

    def test_changes_that_the_script_may_not_take_out(self):
        cases = (
            ("the code that saves data", "crates/dispatchrr-layout-save/src/lib.rs", "Move a signal"),
            ("the code that saves data", "crates/dispatchrr-core/src/id.rs", "Move a signal"),
            ("the code that saves data", "crates/dispatchrr-layout-data/Cargo.toml", "Move a signal"),
            ("never undoes its own work", "a.txt", 'Back out "Move a signal"'),
        )
        for reason, file, title in cases:
            with self.subTest(file):
                self.answers.clear()
                self.jobs = 0
                self.good = git("rev-parse", "HEAD")
                self.run_on("main", "success", self.good)
                self.merge(1, {file: title}, {"later.txt": file}, title=title)
                self.main_fails()
                self.trial("good", "success")
                self.trial(1, "failure")
                self.nothing_is_taken_out(reason, [1])

    def test_newer_work_on_the_same_lines(self):
        """After the first commit of the change, other work edits the lines that this commit changed."""
        self.merge(1, {"a.txt": "1\n"})
        self.merge(2, {"b.txt": "2\n"})
        self.main_fails()
        for name, result in (("good", "success"), (1, "failure"), (2, "success")):
            self.trial(name, result)
        run = self.answers["actions/workflows/ci.yml/runs?branch=main&event=push&per_page=100"]["workflow_runs"][0]
        # A commit that belongs to no pull request edits the lines that the change edited.
        git("checkout", "-q", "--detach")
        Path("a.txt").write_text("other\n", encoding="utf-8")
        git("commit", "-q", "-a", "-m", "Change the same lines")
        change = script.Change(1, "Move a signal", [git("rev-parse", "main^")], ["a.txt"])
        (self.folder / "answers.json").write_text("{}", encoding="utf-8")
        red = script.Red(run | {"head_sha": git("rev-parse", "HEAD")}, {"check"}, self.good, [change], {})
        with contextlib.redirect_stdout(io.StringIO()):
            script.back_out(script.GitHub(dry_run=False), red, change)
        body = self.calls()[0]["body"]
        self.assertIn("makes `check` fail on main. Newer work changed the same lines", body)
        self.assertEqual(self.pushed(), {})

    def newer_work(self):
        """Edits the lines of the change again on main, and returns a new commit on top of that edit."""
        git("checkout", "-q", "main")
        self.save({"a.txt": "other\n"})
        git("checkout", "-q", "--detach")
        git("commit", "-q", "--allow-empty", "-m", "Undo nothing")
        return git("rev-parse", "HEAD")

    def prepare_back_out(self):
        self.merge(1, {"a.txt": "1\n" + LINES}, {"new.txt": "new\n"})
        self.main_fails()
        self.trial("good", "success")
        self.trial(1, "failure")
        self.step()
        self.calls()
        return self.pushed()["back-out/1"]

    def open_back_out(
        self,
        head,
        state="open",
        conclusions=("success", "skipped"),
        check="success",
        merged=None,
        second="Workflow 1",
    ):
        pull = {"number": 90, "state": state, "node_id": "P", "head": {"sha": head}}
        pull |= {
            "user": {"login": "back-out-app[bot]"},
            "merged_at": merged and "2026-12-31T00:00:00Z",
            "merge_commit_sha": merged,
        }
        self.answers["pulls?state=all&head={owner}:back-out/1"] = [pull]
        files = [".github/workflows/ci.yml", ".github/workflows/risk.yml"]
        runs = [
            {
                "workflow_id": place,
                "name": ["CI", second][place],
                "conclusion": result,
                "path": files[place],
                "id": 900 + place,
            }
            for place, result in enumerate(conclusions)
        ]
        self.answers["actions/runs/900/jobs?per_page=100"] = {"jobs": [{"name": "check", "conclusion": check}]}
        # The next line adds a failed run of ci.yml that is older than the runs above.
        runs.append({"workflow_id": 0, "name": "Old run", "conclusion": "failure", "path": files[0], "id": 899})
        path = f"actions/runs?event=pull_request&head_sha={head}&per_page=100"
        self.answers[path] = {"workflow_runs": runs if conclusions else []}

    def test_an_exact_revert_goes_in_the_queue_once(self):
        head = self.prepare_back_out()
        self.open_back_out(head)
        self.assertIn("Put #90 in the merge queue", self.step())
        queued, comment = self.calls()
        self.assertEqual(
            (queued["token"], queued["path"], queued["pull"], queued["commit"]), ("app", "graphql", "P", head)
        )
        self.assertIn("expectedHeadOid: $commit", queued["query"])
        self.assertEqual(comment["path"], "issues/90/comments")
        self.step()
        self.assertEqual(self.calls(), [])

    def test_a_revert_with_anything_else_stays_out_of_the_queue(self):
        exact = self.prepare_back_out()
        git("checkout", "-q", "--detach", exact)
        Path("extra.txt").write_text("extra\n", encoding="utf-8")
        git("add", "-A")
        git("commit", "-q", "-m", "Add a second commit")
        second_commit = git("rev-parse", "HEAD")
        heads = {
            "a second commit": second_commit,
            "one commit that also adds a file": git("commit-tree", "HEAD^{tree}", "-p", "main", "-m", "Add"),
            "nothing undone": git("commit-tree", "main^{tree}", "-p", "main", "-m", "Undo nothing"),
            "a start outside main": git("commit-tree", f"{exact}^{{tree}}", "-p", exact, "-m", "Start elsewhere"),
            "two parents": git("commit-tree", f"{exact}^{{tree}}", "-p", "main", "-p", "main^", "-m", "Merge"),
            "a start after newer work on the same lines": self.newer_work(),
            "a start before the change": git("commit-tree", f"{self.good}^{{tree}}", "-p", self.good, "-m", "Old"),
        }
        for name, head in heads.items():
            with self.subTest(name):
                self.answers.pop("issues/90/comments?per_page=100", None)
                self.open_back_out(head)
                self.step()
                calls = self.calls()
                self.assertEqual([call["path"] for call in calls], ["issues/90/comments"])
                self.assertIn("not an exact revert", calls[0]["body"])

    def test_a_revert_that_only_the_owner_may_merge(self):
        """Someone opened the pull request by hand. The change touched the code that saves data."""
        self.merge(1, {"crates/dispatchrr-core/src/id.rs": "new"})
        self.main_fails()
        tree = git("rev-parse", f"{self.good}^{{tree}}")
        self.open_back_out(git("commit-tree", tree, "-p", "main", "-m", "Undo the change"))
        self.step()
        calls = self.calls()
        self.assertEqual([call["path"] for call in calls], ["issues/90/comments"])
        self.assertIn(
            "The owner has to approve this pull request. It changed the code that saves data", calls[0]["body"]
        )

    def test_the_checks_of_the_revert(self):
        head = self.prepare_back_out()
        for conclusions in (("success", None), ("success", "cancelled"), ("success", "action_required")):
            with self.subTest(conclusions):
                self.open_back_out(head, conclusions=conclusions)
                self.assertIn("have not all passed yet", self.step())
                self.assertEqual(self.calls(), [])
        self.open_back_out(head, conclusions=("success", "failure"))
        self.assertIn("fail here, although the change is taken out: `Workflow 1`.", self.step())
        self.assertNotIn("large change", self.calls()[0]["body"])
        self.open_back_out(head, conclusions=("success", "failure"), second="Change size")
        self.step()
        body = self.calls()[0]["body"]
        self.assertIn("taken out: `Change size`.", body)
        self.assertIn('the owner can add the label "large change"', body)
        self.open_back_out(head, conclusions=())
        self.assertIn("GitHub started no checks for this pull request", self.step())
        self.assertEqual([call["path"] for call in self.calls()], ["issues/90/comments"])

    def test_only_a_pull_request_of_the_app_goes_in_the_queue(self):
        self.open_back_out(self.prepare_back_out())
        self.answers["pulls?state=all&head={owner}:back-out/1"][0]["user"]["login"] = "someone"
        self.step()
        calls = self.calls()
        self.assertEqual([call["path"] for call in calls], ["issues/90/comments"])
        self.assertIn("The script did not open this pull request", calls[0]["body"])

    def test_github_refuses_the_trials(self):
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        Path(".git/hooks/pre-push").write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
        with self.assertRaises(subprocess.CalledProcessError):
            self.step()
        calls = self.calls()
        self.assertEqual([call["path"] for call in calls], ["issues/1/comments"])
        self.assertIn("on main: `check`. The script could not push the branches for its trials", calls[0]["body"])

    def test_github_refuses_the_pull_request(self):
        """The branch has to go away again. Otherwise, the next run could not push it."""
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        self.trial("good", "success")
        self.trial(1, "failure")
        self.answers["refuse"] = "pulls"
        with self.assertRaises(subprocess.CalledProcessError):
            self.step()
        self.assertEqual(self.pushed(), {})

    def test_github_refuses_the_queue(self):
        self.open_back_out(self.prepare_back_out())
        self.answers["refuse"] = "graphql"
        with self.assertRaises(subprocess.CalledProcessError):
            self.step()
        calls = self.calls()
        self.assertEqual([call["path"] for call in calls], ["issues/90/comments"])
        self.assertIn("GitHub refused to put this pull request in the queue", calls[0]["body"])

    def test_a_comment_of_someone_else_changes_nothing(self):
        self.open_back_out(self.prepare_back_out())
        comment = {"body": script.QUEUED, "user": {"login": "someone"}}
        self.answers["issues/90/comments?per_page=100"] = [comment]
        self.assertIn("Put #90 in the merge queue", self.step())

    def test_a_title_that_would_skip_the_checks(self):
        self.merge(1, {"a.txt": "1"}, title="Move a signal [skip ci]")
        self.main_fails()
        self.trial("good", "success")
        self.trial(1, "failure")
        self.step()
        self.assertEqual(self.calls()[0]["title"], 'Back out "Move a signal (skip ci)"')

    def test_a_skipped_job_did_not_pass(self):
        head = self.prepare_back_out()
        self.open_back_out(head, check="skipped")
        self.step()
        calls = self.calls()
        self.assertEqual([call["path"] for call in calls], ["issues/90/comments"])
        self.assertIn("did not run here, so the owner has to approve", calls[0]["body"])

    def test_main_still_fails_after_the_revert_merged(self):
        head = self.prepare_back_out()
        self.open_back_out(head, state="closed", merged=head)
        self.assertIn("so the script does not take the change out again", self.step())
        git("merge", "-q", "--ff-only", head)
        git("push", "-q", "--no-verify", "origin", "main")
        self.answers[f"commits/{head}/pulls"] = [
            {"number": 90, "title": 'Back out "Move a signal"', "merged_at": "now", "base": {"ref": "main"}}
        ]
        self.main_fails(attempt=1)
        self.assertIn("Next step: repeat", self.step())
        self.calls()
        self.main_fails()
        self.step()
        calls = self.calls()
        self.assertEqual([call["path"] for call in calls], ["issues/90/comments"])
        self.assertIn("`check` failed on main after this pull request merged", calls[0]["body"])

    def test_a_closed_revert_is_not_opened_again(self):
        head = self.prepare_back_out()
        self.open_back_out(head, state="closed")
        self.assertIn("was merged or closed", self.step())
        self.assertEqual(self.calls(), [])

    def test_without_the_token_of_the_app(self):
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        del os.environ["APP_TOKEN"]
        self.step()
        self.assertEqual((self.folder / "push-tokens").read_text(encoding="utf-8"), "workflow\n")

    def test_every_crate_that_uses_the_saving_code_is_listed(self):
        uses = re.compile(r"^(rusqlite|dispatchrr-(jmri-storage|layout-data|layout-save)|jmri-records)\b", re.MULTILINE)
        for manifest in (ROOT / "crates").glob("*/Cargo.toml"):
            dependencies = manifest.read_text(encoding="utf-8").split("[dev-dependencies]")[0]
            if uses.search(dependencies):
                self.assertIn(manifest.parent.name, script.DATA_CRATES)

    def test_the_names_of_the_crates_that_save_data(self):
        """If someone renames a crate, the script has to learn the new name."""
        for crate in script.DATA_CRATES:
            self.assertTrue((ROOT / "crates" / crate).is_dir(), crate)

    def test_the_workflow_starts_after_every_check_of_a_pull_request(self):
        """If a check ends after ci.yml, the script has to start again. Otherwise, the revert stays open."""
        workflows = ROOT / ".github" / "workflows"
        texts = [path.read_text(encoding="utf-8") for path in workflows.glob("*.yml")]
        names = {
            re.search(r"^name: (.+)$", text, re.MULTILINE)[1]
            for text in texts
            if re.search(r"^  pull_request:", text, re.MULTILINE)
        }
        started = (workflows / "back-out-red-change.yml").read_text(encoding="utf-8")
        listed = re.search(r"^    workflows:\n((?:      - .+\n)+)", started, re.MULTILINE)
        self.assertEqual(set(re.findall("- (.+)", listed[1])) if listed else set(), names)

    def test_every_secret_is_in_an_environment(self):
        """Everyone who can push a branch can read the other secrets of the repository."""
        for path in (ROOT / ".github" / "workflows").glob("*.yml"):
            jobs = path.read_text(encoding="utf-8").split("\njobs:\n")[1]
            for job in re.split(r"^  (?=[a-z-]+:$)", jobs, flags=re.MULTILINE):
                if re.search(r"secrets\.(?!GITHUB_TOKEN)", job):
                    self.assertRegex(job, "\n    environment: ", path.name)

    def test_a_skipped_run_replaces_no_waiting_run(self):
        """GitHub keeps one waiting run for each concurrency group. The group has to be on the job."""
        text = (ROOT / ".github/workflows/back-out-red-change.yml").read_text(encoding="utf-8")
        self.assertEqual(re.findall("^( *)concurrency:$", text, re.MULTILINE), ["    "])

    def test_the_command(self):
        (self.folder / "answers.json").write_text(json.dumps(self.answers), encoding="utf-8")
        done = subprocess.run([sys.executable, SCRIPT, "--dry-run"], capture_output=True, text=True, check=True)
        self.assertEqual(done.stdout, "The newest finished run on main passed.\n")

    def test_a_dry_run_changes_nothing(self):
        self.merge(1, {"a.txt": "1"})
        self.main_fails()
        self.assertIn("Start trials: good", self.step("--dry-run"))
        self.trial("good", "success")
        self.trial(1, "failure")
        self.assertIn("Open a pull request", self.step("--dry-run"))
        self.assertEqual((self.calls(), self.pushed()), ([], {}))

    def test_an_outage_stops_the_script(self):
        self.answers["actions/workflows/ci.yml/runs?branch=main&event=push&per_page=100"] = "outage"
        with mock.patch.object(script.time, "sleep") as sleep, self.assertRaises(subprocess.CalledProcessError):
            self.step()
        self.assertEqual(sleep.call_args_list, [mock.call(2), mock.call(10), mock.call(30)])

    def test_a_missing_commit_is_not_a_conflict(self):
        with self.assertRaises(subprocess.CalledProcessError):
            script.merge("missing", "main", "main")


if __name__ == "__main__":
    unittest.main(argv=[argument for argument in sys.argv if argument != "--verbose"])
