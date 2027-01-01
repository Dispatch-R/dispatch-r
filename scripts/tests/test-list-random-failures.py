#!/usr/bin/env python3
"""Tests scripts/list-random-failures.py.

Some tests are based on real runs on GitHub (https://github.com/) from December 2026.
Those runs have a number with eleven digits. We changed a few details, such as the
times. GitHub's two messages about canceled jobs are real. A made-up function stands in
for gh (https://cli.github.com/). It gives the script its answers, and writes down each
change that the script makes on GitHub.

    python3 scripts/tests/test-list-random-failures.py
"""

import contextlib
import importlib.util
import io
import json
import re
import subprocess
import sys
import unittest
from datetime import UTC, datetime
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent.parent
SPEC = importlib.util.spec_from_file_location("list_random_failures", ROOT / "scripts" / "list-random-failures.py")
script = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(script)

RUN = "https://github.com/Dispatch-R/dispatch-r/actions/runs"
TITLE = "Checks that failed at random"
ISSUES = "issues?creator=github-actions%5Bbot%5D&state=all&per_page=100"
NOW = datetime(2026, 12, 31, 3, 17, tzinfo=UTC)
BOT = {"login": "github-actions[bot]"}


def job(name, conclusion, started, attempt=1, step=None, number=1):
    steps = [{"name": "Set up job", "conclusion": "success"}]
    steps += [{"name": step, "conclusion": conclusion}] if step else []
    answer = {"id": number, "name": name, "conclusion": conclusion, "started_at": started}
    return answer | {"run_attempt": attempt, "steps": steps}


class ListRandomFailures(unittest.TestCase):
    def setUp(self):
        self.runs, self.answers, self.changes, self.read = [], {ISSUES: []}, [], []
        self.waits, self.outages = [], {}

    def add_run(self, number, jobs, *, event="pull_request", attempt=1, tree="0" * 40, file="ci.yml"):
        run = {"id": number, "event": event, "run_attempt": attempt, "path": f".github/workflows/{file}"}
        run |= {"html_url": f"{RUN}/{number}", "head_commit": {"tree_id": tree}}
        run["conclusion"] = jobs[-1]["conclusion"] if jobs else "success"
        self.runs.append(run)
        self.answers[f"actions/runs/{number}/jobs?filter=all&per_page=100"] = jobs

    def gh(self, *command, env=None):
        del env
        self.assertEqual(command[:2], ("gh", "api"))
        if command[2:4] == ("-X", "POST"):
            path = command[4].removeprefix("repos/{owner}/{repo}/")
            fields = dict(field.split("=", 1) for field in command[6::2])
            self.changes.append((path, fields))
            if self.outages.get(path):
                raise subprocess.CalledProcessError(1, command)
            if path == "issues":
                self.answers[ISSUES].append(fields | {"number": 9, "state": "open"})
            else:
                self.answers.setdefault(f"{path}?per_page=100", []).append(fields | {"user": BOT})
            return ""

        path, options = command[2].removeprefix("repos/{owner}/{repo}/"), command[3:]
        items = ".workflow_runs[]" if "created=" in path else ".jobs[]" if "/jobs?" in path else ".[]"
        self.assertEqual(options, ("--paginate", "--jq", items))
        if self.outages.get(path):
            self.outages[path] -= 1
            raise subprocess.CalledProcessError(1, command)
        self.read.append(path)
        if "created=" in path:
            # The tests pretend that every workflow run started in the morning.
            morning = "created=2026-12-31T00"
            return "".join(json.dumps(run) + "\n" for run in self.runs if morning in path)
        return "".join(json.dumps(item) + "\n" for item in self.answers.get(path, []))

    def start(self, *options):
        """Runs the script and returns the texts that it wrote on GitHub."""
        self.changes.clear()
        self.read.clear()
        printed = io.StringIO()
        with (
            mock.patch.object(script.back_out, "run_command", self.gh),
            mock.patch.object(script.back_out.time, "sleep", self.waits.append),
            mock.patch.object(script, "datetime", mock.Mock(now=lambda _zone: NOW)),
            mock.patch("sys.argv", ["list-random-failures.py", *options]),
            contextlib.redirect_stdout(printed),
        ):
            script.main()
        self.printed = printed.getvalue()
        return [fields["body"] for _, fields in self.changes]

    def text(self, jobs, number):
        return f"{jobs} failed and then passed, although no file changed: {RUN}/{number}"

    def add_coverage_run(self):
        step = "Run cargo llvm-cov --workspace --locked --lcov --output-path lcov.info"
        jobs = [
            job("check", "success", "2026-12-31T10:03:05Z"),
            job("coverage", "failure", "2026-12-31T10:03:09Z", step=step),
            job("coverage", "success", "2026-12-31T10:29:31Z", attempt=2),
        ]
        self.add_run(52941504889, jobs, attempt=2)

    def test_a_job_of_a_pull_request_that_failed_and_then_passed_is_listed_once(self):
        self.add_coverage_run()
        text = self.text("`coverage`", 52941504889)
        self.assertEqual(self.start(), [text])
        self.assertEqual(self.changes, [("issues", {"title": TITLE, "body": text})])
        self.assertEqual(self.start(), [])

    def test_a_failure_that_the_other_script_listed_is_not_listed_again(self):
        self.add_coverage_run()
        text = self.text("`coverage`, `speed`", 52941504889)
        self.answers[ISSUES] = [{"title": TITLE, "number": 9, "state": "open", "body": "A list"}]
        self.answers["issues/9/comments?per_page=100"] = [{"body": text, "user": BOT}]
        self.assertEqual(self.start(), [])

    def test_a_job_that_still_fails_is_not_listed(self):
        jobs = [
            job("check", "failure", "2026-12-31T10:03:05Z"),
            job("speed", "failure", "2026-12-31T10:03:06Z"),
            job("check", "failure", "2026-12-31T10:29:05Z", attempt=2),
            job("speed", "success", "2026-12-31T10:29:06Z", attempt=2),
        ]
        self.add_run(1, jobs, attempt=2)
        self.add_run(2, [job("check", "failure", "2026-12-31T10:03:05Z")])
        self.assertEqual(self.start(), [self.text("`speed`", 1)])
        jobs.append(job("check", "success", "2026-12-31T11:00:00Z", attempt=3))
        self.assertEqual(self.start(), [self.text("`check`", 1)])

    def test_a_skipped_job_that_ran_later_is_not_listed(self):
        """GitHub skips a job if an earlier job that it needs fails."""
        jobs = [
            job("web-page-build", "failure", "2026-12-31T10:03:05Z"),
            job("web-page-browser", "skipped", "2026-12-31T10:03:06Z"),
            job("web-page-build", "success", "2026-12-31T10:29:05Z", attempt=2),
            job("web-page-browser", "success", "2026-12-31T10:35:05Z", attempt=2),
        ]
        self.add_run(1, jobs, attempt=2)
        self.assertEqual(self.start(), [self.text("`web-page-build`", 1)])

    def test_a_job_that_passed_first_and_then_failed_is_not_listed(self):
        jobs = [job("check", "success", "2026-12-31T10:03:05Z"), job("check", "failure", "2026-12-31T10:29:05Z", 2)]
        self.add_run(1, jobs, attempt=2)
        self.assertEqual(self.start(), [])

    def add_queue_runs(self, first_tree, second_tree):
        """Adds two tries of pull request 651 in the merge queue. In the first try, a download failed."""
        step = "Pre-commit hooks on every file"
        first = [job("check", "failure", "2026-12-29T15:22:58Z", step=step)]
        second = [job("check", "success", "2026-12-29T22:50:30Z")]
        self.add_run(52631033649, second, event="merge_group", tree=second_tree)
        self.add_run(52551539787, first, event="merge_group", tree=first_tree)

    def test_the_merge_queue_tried_the_same_files_twice(self):
        self.add_queue_runs("a2d96eb8", "a2d96eb8")
        self.assertEqual(self.start(), [self.text("`check`", 52551539787)])

    def test_a_run_in_the_queue_was_repeated_before_the_queue_tried_the_same_files_again(self):
        jobs = [
            job("check", "failure", "2026-12-29T15:22:58Z"),
            job("check", "success", "2026-12-29T16:22:58Z", attempt=2),
        ]
        self.add_run(1, jobs, event="merge_group", attempt=2)
        self.add_run(2, [job("check", "success", "2026-12-29T22:50:30Z")], event="merge_group")
        self.assertEqual(self.start(), [self.text("`check`", 1)])

    def test_main_changed_between_two_tries_in_the_merge_queue(self):
        self.add_queue_runs("a2d96eb8", "c27f75b9")
        self.assertEqual(self.start(), [])

    def test_the_script_reads_no_jobs_if_nothing_failed(self):
        """GitHub limits how many requests a workflow may send in an hour."""
        for number, file in enumerate(("ci.yml", "ci.yml", "risk.yml")):
            jobs = [job("check", "success", "2026-12-29T22:50:30Z")]
            self.add_run(number, jobs, event="merge_group", file=file)
        self.add_run(3, [job("check", "failure", "2026-12-29T22:50:30Z")])
        self.start()
        self.assertEqual([path for path in self.read if "/jobs?" in path], [])

    def test_two_runs_of_one_pull_request_are_not_compared(self):
        """Each run can have different files, because GitHub adds the newest commit of main to every new run."""
        self.add_run(1, [job("check", "failure", "2026-12-31T10:03:05Z")])
        self.add_run(2, [job("check", "success", "2026-12-31T10:29:05Z")])
        self.assertEqual(self.start(), [])

    def test_two_workflows_with_the_same_job_name_are_not_compared(self):
        self.add_run(1, [job("check", "failure", "2026-12-31T10:03:05Z")], event="merge_group")
        self.add_run(2, [job("check", "success", "2026-12-31T10:29:05Z")], event="merge_group", file="risk.yml")
        self.assertEqual(self.start(), [])

    def test_a_new_description_can_make_a_check_pass(self):
        for number, step in enumerate(sorted(script.NOT_RANDOM)):
            jobs = [
                job("wording", "failure", "2026-12-29T11:51:11Z", step=step),
                job("wording", "success", "2026-12-29T11:52:40Z", attempt=2),
            ]
            self.add_run(number, jobs, attempt=2)
        self.assertEqual(self.start(), [])

    def test_a_failed_download_in_the_same_job_is_listed(self):
        jobs = [
            job("wording", "failure", "2026-12-29T11:51:11Z", step="Run pre-commit run vale-sync"),
            job("wording", "success", "2026-12-29T11:52:40Z", attempt=2),
        ]
        self.add_run(1, jobs, attempt=2)
        self.assertEqual(self.start(), [self.text("`wording`", 1)])

    def test_a_download_and_the_speed_both_failed(self):
        failed = job("speed", "failure", "2026-12-29T11:51:11Z", step="Compare the speed with the main branch")
        failed["steps"].append({"name": "Run gungraun/setup-gungraun", "conclusion": "failure"})
        self.add_run(1, [failed, job("speed", "success", "2026-12-29T11:52:40Z", attempt=2)], attempt=2)
        self.assertEqual(self.start(), [self.text("`speed`", 1)])

    def test_a_job_that_failed_without_a_failed_step_is_listed(self):
        jobs = [
            job("windows", "failure", "2026-12-29T11:51:11Z"),
            job("windows", "success", "2026-12-29T11:52:40Z", attempt=2),
        ]
        self.add_run(1, jobs, attempt=2)
        self.assertEqual(self.start(), [self.text("`windows`", 1)])

    def test_only_a_canceled_job_that_took_too_long_is_listed(self):
        """GitHub's message shows why it canceled a job."""
        slow = "The job has exceeded the maximum execution time of 30m0s"
        newer = "Canceling since a higher priority waiting request for Description of a pull request-refs/pull/455/merge exists"
        for number, message in ((51505570891, slow), (51776772363, newer)):
            jobs = [
                job("web-page", "cancelled", "2026-12-24T04:10:12Z", number=number),
                job("web-page", "success", "2026-12-24T08:32:00Z", attempt=2),
            ]
            self.add_run(number, jobs, attempt=2)
            notes = [{"message": message}, {"message": "The operation was canceled."}]
            self.answers[f"check-runs/{number}/annotations?per_page=100"] = notes
        self.assertEqual(self.start(), [self.text("`web-page`", 51505570891)])

    def test_the_script_reads_the_last_week(self):
        self.start()
        days = [f"2026-12-{day}" for day in range(24, 32)]
        halves = [("T00:00:00Z", "T11:59:59Z"), ("T12:00:00Z", "T23:59:59Z")]
        expected = [
            f"actions/runs?created={day}{first}..{day}{last}&per_page=100" for day in days for first, last in halves
        ]
        self.assertEqual(self.read, expected)

    def test_a_read_that_fails_is_tried_again(self):
        self.add_coverage_run()
        jobs = "actions/runs/52941504889/jobs?filter=all&per_page=100"
        self.outages[jobs] = 3
        self.assertEqual(self.start(), [self.text("`coverage`", 52941504889)])
        self.assertEqual(self.waits, [2, 10, 30])
        self.outages[jobs] = 4
        with self.assertRaises(subprocess.CalledProcessError):
            self.start()

    def test_a_change_that_fails_is_not_tried_again(self):
        self.add_coverage_run()
        self.outages["issues"] = 1
        with self.assertRaises(subprocess.CalledProcessError):
            self.start()
        self.assertEqual(len(self.changes), 1)

    def test_an_issue_without_a_text(self):
        self.add_coverage_run()
        self.answers[ISSUES] = [{"title": TITLE, "number": 9, "state": "open", "body": None}]
        self.assertEqual(self.start(), [self.text("`coverage`", 52941504889)])

    def test_a_job_that_repeats_the_result_of_another_job_is_not_listed(self):
        jobs = [
            job("web-page-browser (chromium)", "failure", "2026-12-26T23:36:48Z", step="Check every screen"),
            job(
                "web-page",
                "failure",
                "2026-12-26T23:59:00Z",
                step="Refuse the change unless every browser passed or had nothing to check",
            ),
            job("web-page-browser (chromium)", "success", "2026-12-27T00:04:00Z", attempt=2),
            job("web-page", "success", "2026-12-27T00:18:00Z", attempt=2),
        ]
        self.add_run(52025055651, jobs, attempt=2)
        self.assertEqual(self.start(), [self.text("`web-page-browser (chromium)`", 52025055651)])

    def test_a_search_with_too_many_runs_stops_the_script(self):
        for number in range(1000):
            self.add_run(number, [])
        with self.assertRaisesRegex(LookupError, "did not list every run"):
            self.start()

    def test_a_dry_run_changes_nothing(self):
        self.add_coverage_run()
        self.assertEqual(self.start("--dry-run"), [])
        self.assertIn(self.text("`coverage`", 52941504889), self.printed)

    def test_the_command(self):
        command = [sys.executable, ROOT / "scripts" / "list-random-failures.py", "--help"]
        printed = subprocess.run(command, capture_output=True, text=True, check=True).stdout
        self.assertIn("--dry-run", printed)

    def test_the_workflows_still_have_the_names_of_the_steps(self):
        workflows = "".join(path.read_text(encoding="utf-8") for path in (ROOT / ".github/workflows").glob("*.yml"))
        for step in script.NOT_RANDOM:
            self.assertRegex(workflows, rf"- name: {re.escape(step)}\n")


if __name__ == "__main__":
    unittest.main()
