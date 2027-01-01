#!/usr/bin/env python3
"""Lists the checks that failed and later passed although no file changed.

    python3 scripts/list-random-failures.py
    python3 scripts/list-random-failures.py --dry-run

The script reads the results of all our workflows on GitHub (https://github.com/) from
the last week. It reads every run, such as a run on the main branch, on a pull request,
or in the merge queue. If a check failed at random, the script adds it to the issue
"Checks that failed at random". Someone can then find the cause and repair it. The job
random-failures in .github/workflows/ci.yml runs the script every night. With --dry-run,
the script prints what it would write and changes nothing. To run the script, install gh
(https://cli.github.com/) and sign in to GitHub.

The script compares a failed job with later tries of the same job. A job gets a later try
in one of two ways:

- Someone runs the failed job again. GitHub then uses the same commit.
- The pull request goes into the merge queue again. GitHub then makes a new commit. If
  the main branch has not changed since the first try, both commits have the same files.

If nobody tries a failed job again on the same files, the script does not list the failure.

We looked at three similar tools, but we cannot use any of them:

- BuildPulse (https://buildpulse.io/) and Trunk Flaky Tests (https://trunk.io/) read the
  reports of tests, and find single tests that fail at random. Many of our random
  failures happen outside the tests. For example, a download fails.
- PyTorch has a tool named autorevert (https://github.com/pytorch/test-infra). It reads
  the results of the checks from a database that only PyTorch has.
"""

import argparse
import importlib.util
from collections import defaultdict
from datetime import UTC, datetime, timedelta
from pathlib import Path

# A person may run a failed job again a few days later.
DAYS = 7
# GitHub returns at most this many runs for one search.
MOST_RUNS = 1000
# If only these steps of a job failed, the script does not list the job:
#
# - The comparison of speed depends on the labels of the pull request, and the wording
#   check reads its description. Someone can edit the labels or the description between
#   two tries. The second try can then pass, and the first failure only looks random.
# - The step about the browsers fails only because another job failed. The script looks at
#   that job too.
NOT_RANDOM = {
    "Compare the speed with the main branch",
    "Refuse the change unless every browser passed or had nothing to check",
    "Wording of an agent's description",
}
# If a job takes too long, GitHub calls the job canceled. GitHub uses the same word if a
# person or a newer commit cancels a job. Only the message about a job that took too long
# has the words below.
TOO_SLOW = "exceeded the maximum execution time"


def load(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).resolve().parent / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


back_out = load("back-out-red-change")


def runs_of(github, day):
    """Lists the runs that started on one day."""
    runs = []
    # GitHub limits the number of runs in an answer, so each half of the day gets its own search.
    for hours in ("T00:00:00Z..{}T11:59:59Z", "T12:00:00Z..{}T23:59:59Z"):
        path = f"actions/runs?created={day}{hours.format(day)}&per_page=100"
        found = github.read_list(path, ".workflow_runs[]")
        if len(found) >= MOST_RUNS:
            raise LookupError(
                f"GitHub did not list every run of {day}. Change this script so that each search covers fewer hours."
            )
        runs += found
    return runs


def tried_again(group):
    """Finds out whether a job failed or was canceled, and was then tried again."""
    if any(run["run_attempt"] > 1 for run in group):
        return True
    return len(group) > 1 and any(run["conclusion"] not in back_out.PASSED for run in group)


def tries_of_the_same_files(runs):
    """Sorts the runs into lists, so that each list has the runs of one workflow on the same files."""
    groups = defaultdict(list)
    for run in runs:
        in_queue = run["event"] == "merge_group"
        groups[run["path"], run["head_commit"]["tree_id"] if in_queue else run["id"]].append(run)
    return [group for group in groups.values() if tried_again(group)]


def failed(github, job):
    """Finds out whether the job failed for a reason that could be random."""
    if job["conclusion"] == "cancelled":
        notes = github.read_list(f"check-runs/{job['id']}/annotations?per_page=100")
        return any(TOO_SLOW in note["message"] for note in notes)
    if job["conclusion"] not in back_out.FAILED:
        return False
    steps = {step["name"] for step in job["steps"] if step["conclusion"] in back_out.FAILED}
    # If GitHub's computer broke down, the job can fail without a failed step.
    return not steps or not steps <= NOT_RANDOM


def random_failures(github, group):
    """Returns each run that had a random failure, with the names of the jobs that failed."""
    jobs = [
        (run, job)
        for run in group
        for job in github.read_list(f"actions/runs/{run['id']}/jobs?filter=all&per_page=100", ".jobs[]")
    ]
    passed = defaultdict(str)
    for _, job in jobs:
        if job["conclusion"] == "success":
            passed[job["name"]] = max(passed[job["name"]], job["started_at"])

    found = []
    for run in group:
        names = {
            job["name"]
            for its_run, job in jobs
            if its_run is run and job["started_at"] < passed[job["name"]] and failed(github, job)
        }
        if names:
            found.append((run, names))
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])  # nomut - only the help text changes
    parser.add_argument(
        "--dry-run", action="store_true", help="print what the script would write on GitHub, and change nothing"
    )
    github = back_out.GitHub(parser.parse_args().dry_run)
    today = datetime.now(UTC).date()
    runs = [run for age in range(DAYS, -1, -1) for run in runs_of(github, today - timedelta(age))]
    for group in tries_of_the_same_files(runs):
        for run, jobs in random_failures(github, group):
            back_out.list_random_failure(github, run, jobs)


if __name__ == "__main__":
    main()
