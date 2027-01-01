#!/usr/bin/env python3
"""Tests scripts/draft-failing-pull-requests.py.

A stand-in for gh (https://cli.github.com/) answers the script's questions and writes down
each change that the script makes on GitHub (https://github.com/). The made-up answers have
the same fields as the real ones. The names `convertPullRequestToDraft` and
`markPullRequestReadyForReview` are from the documentation of GitHub
(https://docs.github.com/en/graphql/reference/mutations).

    python3 scripts/tests/test-draft-failing-pull-requests.py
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
SCRIPT = ROOT / "scripts" / "draft-failing-pull-requests.py"
SPEC = importlib.util.spec_from_file_location("draft_failing_pull_requests", SCRIPT)
script = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(script)

WORKFLOWS = ROOT / ".github" / "workflows"
COMMIT = "a" * 40
PROGRAM = "github-actions[bot]"
PERSON = "engineer"
SIZE_STEP = "At most 400 changed lines of the program"
SPEED_STEP = "Compare the speed with the main branch"
GH = """#!/usr/bin/env python3
import json, pathlib, sys
folder = pathlib.Path(__file__).parent
answers = json.loads((folder / "answers.json").read_text())
command, path, *options = sys.argv[1:]
path = path.removeprefix("repos/{owner}/{repo}/")
if command != "api" or answers.get(path) == "outage":
    sys.exit("gh: Bad Gateway (HTTP 502)")
if options[:2] == ["--paginate", "--jq"]:
    key = options[2].removesuffix("[]").removeprefix(".")
    answer = answers[path]
    for item in answer[key] if key else answer:
        print(json.dumps(item))
elif set(options[::2]) == {"-f"}:
    if path in answers.get("refused", []):
        sys.exit("gh: Forbidden (HTTP 403)")
    fields = dict(field.split("=", 1) for field in options[1::2])
    with open(folder / "calls", "a") as calls:
        print(json.dumps({"path": path, **fields}), file=calls)
else:
    sys.exit("gh: a wrong option")
"""


def event(name, login=PROGRAM, body=None):
    return {"event": name, "actor": {"login": login} if login else None, "body": body}


OUR_DRAFT = event("convert_to_draft")


class DraftTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        (self.folder / "gh").write_text(GH, encoding="utf-8")
        (self.folder / "gh").chmod(0o755)
        change = mock.patch.dict(os.environ, {"PATH": f"{self.folder}:{os.environ['PATH']}"})
        change.start()
        self.addCleanup(change.stop)
        self.pull = {
            "number": 7,
            "node_id": "PR_7",
            "draft": False,
            "head": {"sha": COMMIT},
        }
        self.runs = []
        self.answers = {"pulls?state=open&per_page=100": [self.pull]}
        self.add_run("ci.yml", "success")

    def add_run(self, file, conclusion, steps=None):
        """Adds a run. `steps` maps the name of each failed job to its failed steps."""
        number = len(self.runs) + 1
        url = f"https://github.com/example/railroad/actions/runs/{number}"
        self.runs.append(
            {
                "id": number,
                "workflow_id": file,
                "name": file.removesuffix(".yml"),
                "path": f".github/workflows/{file}",
                "conclusion": conclusion,
                "html_url": url,
            }
        )
        jobs = [
            {
                "name": name,
                "conclusion": "failure",
                "html_url": f"{url}/job/{name}",
                "steps": [{"name": step, "conclusion": "failure"} for step in failed]
                + [{"name": "Check out", "conclusion": "success"}],
            }
            for name, failed in (steps or {}).items()
        ]
        jobs.append({"name": "good", "conclusion": "success", "html_url": url, "steps": []})
        self.answers[f"actions/runs/{number}/jobs?per_page=100"] = {"jobs": jobs}

    def act(self, *options, history=(), commit=COMMIT):
        """Runs the script, and returns the changes that it made on GitHub."""
        self.answers[f"actions/runs?event=pull_request&head_sha={commit}&per_page=100"] = {
            "workflow_runs": self.runs[::-1]
        }
        self.answers["issues/7/timeline?per_page=100"] = list(history)
        (self.folder / "answers.json").write_text(json.dumps(self.answers), encoding="utf-8")
        self.printed = io.StringIO()
        with (
            mock.patch.object(sys, "argv", ["draft", commit, *options]),
            contextlib.redirect_stdout(self.printed),
        ):
            script.main()
        calls = self.folder / "calls"
        return [json.loads(line) for line in calls.read_text().splitlines()] if calls.exists() else []

    def names(self, calls):
        found = [re.search(r"{ (\w+)\(", call["query"])[1] if "query" in call else "comment" for call in calls]
        self.assertTrue(all(call["pull"] == "PR_7" for call in calls if "query" in call))
        return found


class FailureTest(DraftTest):
    def test_a_failed_check_makes_a_draft(self):
        self.add_run("ci.yml", "failure", {"hygiene": ["Links"]})
        calls = self.act()
        self.assertEqual(self.names(calls), ["convertPullRequestToDraft", "comment"])
        self.assertEqual(calls[1]["path"], "issues/7/comments")
        self.assertIn("[hygiene](https://github.com/example/railroad/actions/runs/2/job/hygiene)", calls[1]["body"])
        self.assertNotIn("good", calls[1]["body"])

    def test_the_comment_tells_how_to_keep_the_draft(self):
        """If a person copies the words from the comment, the script has to recognize them."""
        self.add_run("ci.yml", "failure", {"hygiene": ["Links"]})
        words = re.search(r'with the words "(.+?)"', self.act()[1]["body"])[1]
        self.assertRegex(words, script.KEEP)

    def test_a_workflow_that_could_not_start(self):
        self.add_run("ci.yml", "startup_failure")
        self.answers["actions/runs/2/jobs?per_page=100"] = {"jobs": []}
        self.assertIn("[ci](https://github.com/example/railroad/actions/runs/2)", self.act()[1]["body"])

    def test_a_draft_that_fails_stays_as_it_is(self):
        self.pull["draft"] = True
        self.add_run("ci.yml", "failure", {"hygiene": ["Links"]})
        for history in ([OUR_DRAFT, event("commented")], [event("convert_to_draft", PERSON)], []):
            with self.subTest(history):
                self.assertEqual(self.act(history=history), [])

    def test_a_draft_without_its_comment(self):
        """GitHub made the draft and then refused the comment, so the next run has to write it."""
        self.pull["draft"] = True
        self.add_run("ci.yml", "failure", {"hygiene": ["Links"]})
        calls = self.act(history=[event("commented"), OUR_DRAFT, event("commented", PERSON, "Why?")])
        self.assertEqual(self.names(calls), ["comment"])

    def test_only_the_newest_run_counts(self):
        self.add_run("description.yml", "failure", {"wording": ["Vale"]})
        self.add_run("description.yml", "success")
        self.assertEqual(self.act(), [])

    def test_a_failure_in_the_second_workflow(self):
        self.add_run("description.yml", "failure", {"wording": ["Vale"]})
        self.assertIn("wording", self.act()[1]["body"])

    def test_a_canceled_run_is_no_failure(self):
        self.add_run("ci.yml", "cancelled")
        self.assertEqual(self.act(), [])

    def test_an_older_commit_changes_nothing(self):
        self.add_run("ci.yml", "failure", {"hygiene": ["Links"]})
        self.assertEqual(self.act(commit="b" * 40), [])


class LabelTest(DraftTest):
    def test_a_missing_label_makes_no_draft(self):
        self.add_run("change-size.yml", "failure", {"size": [SIZE_STEP]})
        self.add_run("ci.yml", "failure", {"speed": [SPEED_STEP]})
        self.assertEqual(self.act(), [])

    def test_another_failure_beside_a_missing_label(self):
        self.add_run("change-size.yml", "failure", {"size": [SIZE_STEP]})
        self.add_run("ci.yml", "failure", {"hygiene": ["Links"]})
        body = self.act()[1]["body"]
        self.assertIn("hygiene", body)
        self.assertNotIn("size", body)

    def test_a_label_that_came_after_the_failure(self):
        """Nobody has run the speed check again yet, so GitHub still shows the old failure."""
        self.pull["labels"] = [{"name": "slower is fine"}]
        self.add_run("ci.yml", "failure", {"speed": [SPEED_STEP]})
        self.add_run("change-size.yml", "success")
        self.assertEqual(self.act(), [])

    def test_another_step_of_the_same_job(self):
        """The label does not allow a benchmark that breaks its fixed limit or does not run."""
        self.add_run("ci.yml", "failure", {"speed": ["Run the speed benchmarks"]})
        self.assertEqual(self.names(self.act()), ["convertPullRequestToDraft", "comment"])

    def test_two_failed_steps_of_one_job(self):
        self.add_run("ci.yml", "failure", {"speed": [SPEED_STEP, "The speed checks' own tests"]})
        self.assertEqual(self.names(self.act()), ["convertPullRequestToDraft", "comment"])

    def test_a_repaired_draft_that_needs_only_a_label_is_ready(self):
        """The owner still has to look at the pull request and decide about the label."""
        self.pull["draft"] = True
        self.add_run("change-size.yml", "failure", {"size": [SIZE_STEP]})
        self.assertEqual(self.names(self.act(history=[OUR_DRAFT])), ["markPullRequestReadyForReview"])


class ReadyTest(DraftTest):
    def setUp(self):
        super().setUp()
        self.pull["draft"] = True

    def assert_stays_a_draft(self, *history):
        self.assertEqual(self.act(history=history), [])

    def test_our_draft_is_ready_after_a_repair(self):
        history = [event("commented", PERSON, "Done."), OUR_DRAFT, event("commented", PROGRAM, 'Write "keep draft".')]
        self.assertEqual(self.names(self.act(history=history)), ["markPullRequestReadyForReview"])

    def test_the_comment_about_auto_merge(self):
        """If nobody turns auto-merge on again, the pull request waits forever."""
        calls = self.act(history=[OUR_DRAFT, event("auto_merge_disabled")])
        self.assertEqual(self.names(calls), ["markPullRequestReadyForReview", "comment"])
        self.assertIn("turn on auto-merge again", calls[1]["body"])

    def test_auto_merge_that_was_off_before_the_draft(self):
        history = [event("auto_merge_disabled", PERSON), OUR_DRAFT]
        self.assertEqual(self.names(self.act(history=history)), ["markPullRequestReadyForReview"])

    def test_a_pull_request_that_was_a_draft_from_the_start(self):
        self.assert_stays_a_draft(event("commented", PERSON, "Please wait."))

    def test_a_draft_that_a_person_made(self):
        self.assert_stays_a_draft(event("convert_to_draft", PERSON))

    def test_a_person_makes_a_draft_after_the_program(self):
        self.assert_stays_a_draft(OUR_DRAFT, event("ready_for_review", PERSON), event("convert_to_draft", PERSON))

    def test_a_person_makes_a_draft_after_the_program_marked_it_ready(self):
        self.assert_stays_a_draft(OUR_DRAFT, event("ready_for_review"), event("convert_to_draft", PERSON))

    def test_a_history_that_does_not_fit(self):
        self.assert_stays_a_draft(OUR_DRAFT, event("ready_for_review"))

    def test_a_deleted_account(self):
        self.assert_stays_a_draft(event("convert_to_draft", login=None))

    def test_a_person_with_a_similar_name(self):
        self.assert_stays_a_draft(event("convert_to_draft", "github-actions"))

    def test_a_person_asks_to_keep_the_draft(self):
        for words in ("keep draft", "Please KEEP this a Draft.", "I need more time.\n\nKeep draft"):
            with self.subTest(words):
                self.assert_stays_a_draft(OUR_DRAFT, event("commented", PERSON, words))

    def test_an_old_request_does_not_count(self):
        """After the request, the person marked the draft as ready. Then a check failed again."""
        history = [OUR_DRAFT, event("commented", PERSON, "keep draft"), event("ready_for_review", PERSON), OUR_DRAFT]
        self.assertEqual(self.names(self.act(history=history)), ["markPullRequestReadyForReview"])

    def test_checks_that_have_not_ended(self):
        for conclusion in (None, "cancelled", "action_required"):
            with self.subTest(conclusion):
                self.add_run("description.yml", conclusion)
                self.assert_stays_a_draft(OUR_DRAFT)

    def test_a_list_without_the_main_workflow(self):
        self.runs = []
        self.add_run("description.yml", "success")
        self.assert_stays_a_draft(OUR_DRAFT)


class SettingsTest(DraftTest):
    def test_a_dry_run_changes_nothing(self):
        self.add_run("ci.yml", "failure", {"hygiene": ["Links"]})
        self.assertEqual(self.act("--dry-run"), [])
        self.assertIn("Turn #7 into a draft\nComment on #7: These checks failed", self.printed.getvalue())

    def test_the_command(self):
        self.answers["pulls?state=open&per_page=100"] = "outage"
        (self.folder / "answers.json").write_text(json.dumps(self.answers), encoding="utf-8")
        done = subprocess.run([sys.executable, SCRIPT, COMMIT], capture_output=True, check=False)
        self.assertEqual(done.returncode, 1)

    def test_an_outage_stops_the_script(self):
        self.answers["pulls?state=open&per_page=100"] = "outage"
        with self.assertRaises(subprocess.CalledProcessError):
            self.act()

    def test_the_script_fails_if_github_refuses_a_change(self):
        """If the pull request is not a draft, a comment about a draft would be wrong."""
        self.add_run("ci.yml", "failure", {"hygiene": ["Links"]})
        self.answers["refused"] = ["graphql"]
        with self.assertRaises(subprocess.CalledProcessError):
            self.act()
        self.assertFalse((self.folder / "calls").exists())

    def test_the_workflows_still_have_the_names_that_the_script_knows(self):
        text = "".join(path.read_text(encoding="utf-8") for path in WORKFLOWS.glob("*.yml"))
        self.assertTrue((ROOT / script.MAIN_WORKFLOW).is_file())
        for step in script.NEED_A_LABEL:
            self.assertIn(f"- name: {step}\n", text)

    def test_a_fork_cannot_use_the_exception_for_our_own_branches(self):
        started = (WORKFLOWS / "draft-failing-pull-requests.yml").read_text(encoding="utf-8")
        self.assertRegex(
            started,
            r"!\(\n +github\.event\.workflow_run\.head_repository\.full_name == github\.repository &&\n"
            r" +startsWith\(github\.event\.workflow_run\.head_branch, 'back-out/'\)\)\n",
        )

    def test_the_workflow_starts_after_every_check_of_a_pull_request(self):
        texts = [path.read_text(encoding="utf-8") for path in WORKFLOWS.glob("*.yml")]
        names = {
            re.search(r"^name: (.+)$", text, re.MULTILINE)[1]
            for text in texts
            if re.search(r"^  pull_request:", text, re.MULTILINE)
        }
        started = (WORKFLOWS / "draft-failing-pull-requests.yml").read_text(encoding="utf-8")
        listed = re.search(r"^    workflows:\n((?:      - .+\n)+)", started, re.MULTILINE)
        self.assertEqual(set(re.findall("- (.+)", listed[1])), names)


if __name__ == "__main__":
    unittest.main()
