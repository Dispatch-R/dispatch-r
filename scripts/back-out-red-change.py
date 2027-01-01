#!/usr/bin/env python3
"""Finds the pull request that made main fail, and takes it out again.

The workflow .github/workflows/back-out-red-change.yml starts this script each
time the checks in ci.yml end on main or on a branch that the script pushed. It also
starts the script each time a check ends on a pull request that the script opened.
Each time, the script reads the runs and the branches from GitHub
(https://github.com/), takes the next step, and ends. These are the steps:

1. If the checks on main fail, the script runs the failed jobs once more. If
   they pass, it adds them to the issue "Checks that failed at random".
2. If they fail again, the script starts trials. A trial runs the checks on a
   branch that the script pushes. The first trial tests the last known good commit
   (the newest commit on main that passed). If this trial fails too, the cause is
   outside our files. Each pull request that merged since that commit gets a trial
   of its own.
3. If the trial of exactly one pull request fails, the script opens a new pull
   request that undoes that one. If the checks of the new pull request pass,
   the script puts it in the merge queue.

A pull request from this script may merge without the owner's approval. For that
reason, before the script puts the pull request in the queue, it undoes the change a
second time and compares the result with the files of the pull request. If they
differ in any way, the script does not put the pull request in the queue.

In each of these cases, the script takes nothing out and writes a comment on the pull
requests that could be the cause:

- The cause is outside our files.
- The trials do not show that exactly one pull request is the cause.
- Newer work edited the same lines as the pull request that broke main.
- After the change is taken out, a check fails.
- A job that fails on main did not run on the pull request that undoes the change.
- The change touched the code that saves data. An older version might not be able
  to read files that the newer version saved.
- The change edits a workflow. The token of this script may not push such an edit,
  so the script can neither test the change alone nor undo it.
- This script opened the pull request that broke main.

    python3 scripts/back-out-red-change.py --dry-run

With --dry-run, the script prints the next step and changes nothing. To run the
script, install gh (https://cli.github.com/) and sign in to GitHub. The clone needs
the whole history of main. GitHub starts no checks for a branch that a workflow
pushes with its own token. If APP_TOKEN is set, the script uses that token instead to
push branches, to open pull requests, and to run failed jobs again. APP_SLUG is the
short name of the app. The script puts only pull requests of that app in the queue. To
see that step with --dry-run, set APP_SLUG too.

We compared two similar tools:

- `gh pr revert` opens a pull request that undoes another one. A person has
  to find the cause first.
- The autorevert of PyTorch (https://github.com/pytorch/test-infra) finds the cause
  and undoes it. It reads the results of the checks from a database that only
  PyTorch has.
"""

import argparse
import json
import os
import re
import subprocess
import time
from dataclasses import dataclass

FAILED = {"failure", "timed_out", "startup_failure"}
PASSED = {"success", "skipped", "neutral"}
QUEUED = "This pull request is an exact revert and its checks passed, so a program put it in the merge queue."
# If GitHub does not answer, the script waits this many seconds before each new try.
WAITS = (2, 10, 30)
UNRELIABLE = "Checks that failed at random"
# git merge-tree exits with this status if it finds a merge conflict.
CONFLICT = 1
MAIN = "refs/remotes/origin/main"
TRIAL = "trial"
# The script deletes only branches with a name like this one. Someone else's branch can
# start with `trial/` too.
TRIAL_BRANCH = re.compile(rf"refs/heads/{TRIAL}/[0-9a-f]{{12}}/(good|[0-9]+)")
BACK_OUT = "back-out"
# These crates write files or a database, or they define the types that are saved there.
# A later version has to read what an earlier version saved.
DATA_CRATES = (
    "dispatchrr-core",
    "dispatchrr-equipment",
    "dispatchrr-equipment-server",
    "dispatchrr-jmri-storage",
    "dispatchrr-layout-data",
    "dispatchrr-layout-save",
    "dispatchrr-server",
    "dispatchrr-server-shell",
    "dispatchrr-web-shell",
    "jmri-records",
)
SAVES_DATA = re.compile(rf"^crates/({'|'.join(DATA_CRATES)})/(?!tests/)")
AUTHOR = ("github-actions[bot]", "41898282+github-actions[bot]@users.noreply.github.com")
# With these options, git signs in to GitHub with the token that gh uses.
LOGIN = (
    "-c",
    "credential.helper=",
    "-c",
    "credential.helper=!gh auth git-credential",
)  # nomut - only a push to GitHub itself needs the sign-in
ENQUEUE = """mutation($pull: ID!, $commit: GitObjectID!) {
  enqueuePullRequest(input: {pullRequestId: $pull, expectedHeadOid: $commit}) { clientMutationId }
}"""


class DoesNotFit(Exception):
    """Git cannot apply a change, because other work changed the same lines."""


@dataclass
class Change:
    """A pull request that merged after the last known good commit."""

    number: int
    title: str
    commits: list
    files: list


@dataclass
class Red:
    """What is known about main while its checks fail."""

    run: dict
    jobs: set
    good: str
    changes: list
    # Each trial has the key "good" or the number of a pull request. The value is
    # "missing", "running", "passed", "failed", "conflict", "unclear", or "untried".
    trials: dict


@dataclass
class Step:
    """The next thing to do. `about` holds pull requests or the names of trials."""

    action: str
    reason: str = ""
    about: tuple = ()


def names(jobs):
    return ", ".join(f"`{job}`" for job in sorted(jobs))


def next_step(red):
    """Decides what to do while the checks on main fail."""
    if red.run["run_attempt"] == 1:
        return Step("repeat")
    if not red.jobs:
        return Step("tell", "GitHub could not start the checks.", [change.number for change in red.changes])

    missing = [name for name, result in red.trials.items() if result == "missing"]
    if missing:
        return Step("try", about=missing)
    if "running" in red.trials.values():
        return Step("wait", "The trials are still running.")
    return judge_trials(red)


def judge_trials(red):
    """Finds the one pull request that broke main. If the trials do not show it, gives the reason."""
    numbers = [change.number for change in red.changes]
    if red.trials["good"] == "failed":
        return Step("tell", "The last known good commit fails now too, so the cause is outside our files.", numbers)
    if "unclear" in red.trials.values():
        return Step("tell", "In a trial, the job that fails on main did not finish.", numbers)
    if "conflict" in red.trials.values():
        return Step(
            "tell",
            "Some of these pull requests build on each other, so the script cannot test each one alone.",
            numbers,
        )

    failed = [change for change in red.changes if red.trials[change.number] == "failed"]
    untried = [number for number in numbers if red.trials[number] == "untried"]
    if not failed and untried:
        reason = "It changed a workflow, so the script cannot try it alone. No other pull request fails alone."
        return Step("tell", reason, untried)
    if not failed and len(numbers) == 1:
        return Step("tell", "The checks passed in a trial of this pull request, so it may not be the cause.", numbers)
    if not failed:
        return Step("tell", "Each of these pull requests passes alone, but they fail together.", numbers)
    if len(failed) > 1:
        return Step("tell", "More than one pull request fails alone.", [change.number for change in failed])

    reason = reason_to_keep(failed[0])
    if reason:
        return Step("tell", f"This pull request is the cause. {reason}", [failed[0].number])
    return Step("back out", about=[failed[0].number])


def edits_workflow(change):
    return any(file.startswith(".github/workflows/") for file in change.files)


def reason_to_keep(change):
    """Returns the reason for leaving a change on main. If there is none, returns `None`."""
    if change.title.startswith("Back out "):
        return "It undoes an earlier change, and the script never undoes its own work."
    if any(SAVES_DATA.match(file) for file in change.files):
        return (
            "It changed the code that saves data. If the script took the change out, Dispatch-R might not be able to "
            "read files that are already saved."
        )
    return None


def run_command(*command, env=None):
    return subprocess.run(command, stdout=subprocess.PIPE, text=True, check=True, env=env).stdout


def git(*arguments, env=None):
    return run_command("git", *arguments, env=env).strip()


def merge(base, ours, theirs):
    """Adds the difference between `base` and `theirs` to `ours`.

    Returns the tree of the result.
    """
    try:
        return git("merge-tree", "--write-tree", f"--merge-base={base}", ours, theirs)
    except subprocess.CalledProcessError as error:
        if error.returncode == CONFLICT:
            raise DoesNotFit(theirs) from error
        raise


def commit(tree, parent, message):
    """Makes a commit. With the date of the parent, the same step makes the same commit each time."""
    name, email = AUTHOR
    date = git("show", "--no-patch", "--format=%cI", parent)
    identity = {
        f"GIT_{role}_{key}": value
        for role in ("AUTHOR", "COMMITTER")
        for key, value in (("NAME", name), ("EMAIL", email), ("DATE", date))
    }
    return git("commit-tree", tree, "-p", parent, "-m", message, env={**os.environ, **identity})


def revert(change, parent):
    """Returns the tree of `parent` without the change."""
    result = parent
    for undone in reversed(change.commits):
        tree = merge(undone, result, f"{undone}^")
        result = commit(tree, parent, "Undo one commit")
    return git("rev-parse", f"{result}^{{tree}}")


def only(change, good):
    """Returns a commit that adds only this change to the good commit."""
    result = good
    for added in change.commits:
        result = commit(merge(f"{added}^", result, added), result, f"Try pull request {change.number} alone")
    return result


def is_ancestor(older, newer):
    return git("merge-base", older, newer) == older


def is_exact_revert(change, head):
    """Checks that `head` is one commit on top of main, and that it only undoes the change."""
    parents = git("rev-list", "--parents", "-n", "1", head).split()[1:]
    if len(parents) != 1:
        return False
    # The parent has to be on main, and it has to contain the whole change.
    if not is_ancestor(parents[0], MAIN) or not is_ancestor(change.commits[-1], parents[0]):
        return False
    try:
        return git("rev-parse", f"{head}^{{tree}}") == revert(change, parents[0])
    except DoesNotFit:
        return False


class GitHub:
    """Reads from GitHub and changes things there.

    With `dry_run`, prints each change and does not make it.
    """

    def __init__(self, dry_run):
        self.dry_run = dry_run
        self.app = {**os.environ, "GH_TOKEN": os.environ["APP_TOKEN"]} if os.environ.get("APP_TOKEN") else None
        self.app_login = f"{os.environ.get('APP_SLUG')}[bot]"

    def read(self, path, *options):
        command = ("gh", "api", f"repos/{{owner}}/{{repo}}/{path}", *options)
        for wait in WAITS:
            try:
                return run_command(*command)
            except subprocess.CalledProcessError:
                time.sleep(wait)

        return run_command(*command)

    def read_list(self, path, items=".[]"):
        # With --paginate and --jq, gh reads every page and prints one item on each line.
        lines = self.read(path, "--paginate", "--jq", items).splitlines()
        return [json.loads(line) for line in lines]

    def change(self, description, command, env):
        print(description)
        if not self.dry_run:
            run_command(*command, env=env)

    def send(self, description, path, *fields, env=None):
        options = [option for each in fields for option in ("-f", each)]
        command = ["gh", "api", "-X", "POST", f"repos/{{owner}}/{{repo}}/{path}", *options]
        return self.change(description, command, env)

    def push(self, description, commits):
        """Pushes new branches. `commits` maps the name of each branch to a commit."""
        pairs = [f"{commit}:refs/heads/{branch}" for branch, commit in commits.items()]
        self.change(description, ["git", *LOGIN, "push", "--quiet", "origin", *pairs], self.app)

    def delete(self, branches):
        command = ["git", *LOGIN, "push", "--quiet", "--delete", "origin", *branches]
        self.change(f"Delete these branches: {', '.join(branches)}", command, self.app)

    def runs(self, branch):
        """Lists the runs of ci.yml that a push to the branch started, newest first."""
        path = f"actions/workflows/ci.yml/runs?branch={branch}&event=push&per_page=100"
        return json.loads(self.read(path))["workflow_runs"]

    def failed_jobs(self, run, attempt):
        jobs = self.read_list(f"actions/runs/{run['id']}/jobs?filter=all&per_page=100", ".jobs[]")
        return {job["name"] for job in jobs if job["run_attempt"] == attempt and job["conclusion"] in FAILED}

    def results(self, run):
        """Returns the newest result of each job of a run."""
        jobs = self.read_list(f"actions/runs/{run['id']}/jobs?per_page=100", ".jobs[]")
        return {job["name"]: job["conclusion"] for job in jobs}

    def has_comment(self, number, text):
        """Looks only at comments from a workflow, because anyone can write the same text."""
        comments = self.read_list(f"issues/{number}/comments?per_page=100")
        return any(text in comment["body"] and comment["user"]["login"] == AUTHOR[0] for comment in comments)

    def comment(self, number, text):
        """Writes a comment. If the same comment is already there, writes nothing."""
        if not self.has_comment(number, text):
            self.send(f"Comment on {number}: {text}", f"issues/{number}/comments", f"body={text}")


def changes_since(github, good, newest):
    """Lists the pull requests that merged after the good commit, oldest first."""
    changes = {}
    # With --first-parent, a merge commit stands for all the commits that it merged.
    for sha in git("rev-list", "--reverse", "--first-parent", f"{good}..{newest}").splitlines():
        pulls = github.read_list(f"commits/{sha}/pulls")
        pulls = [pull for pull in pulls if pull["merged_at"] and pull["base"]["ref"] == "main"]
        if not pulls:
            raise LookupError(f"Commit {sha} came from no pull request.")
        number, title = pulls[0]["number"], pulls[0]["title"]
        change = changes.setdefault(number, Change(number, title, [], []))
        change.commits.append(sha)
        change.files += git("diff-tree", "-r", "--name-only", "--no-renames", f"{sha}^", sha).splitlines()
    return list(changes.values())


def trial_branch(good, name):
    return f"{TRIAL}/{good[:12]}/{name}"


def trial_result(github, red, name):
    runs = github.runs(trial_branch(red.good, name))
    if runs:
        run = runs[0]
        if run["status"] != "completed":
            return "running"
        results = github.results(run)
        # In a trial, a different job can fail first. GitHub then skips or cancels the job
        # that failed on main, and the trial shows nothing about it.
        results = {results.get(job) for job in red.jobs}
        if results & FAILED:
            return "failed"
        return "passed" if results == {"success"} else "unclear"

    change = next((change for change in red.changes if change.number == name), None)
    if change and edits_workflow(change):
        return "untried"
    try:
        if change:
            only(change, red.good)
    except DoesNotFit:
        return "conflict"
    return "missing"


def start_trials(github, red, trials):
    by_number = {change.number: change for change in red.changes}
    commits = {
        trial_branch(red.good, name): red.good if name == "good" else only(by_number[name], red.good) for name in trials
    }
    try:
        github.push(f"Start trials: {', '.join(map(str, trials))}", commits)
    except subprocess.CalledProcessError:
        # GitHub may refuse an old commit if its workflow files differ from those on main.
        text = f"These jobs fail on main: {names(red.jobs)}. The script could not push the branches for its trials. Someone has to repair main."
        for change in red.changes:
            github.comment(change.number, text)
        raise


def back_out(github, red, change):
    """Opens a pull request that undoes the change."""
    try:
        tree = revert(change, red.run["head_sha"])
    except DoesNotFit:
        text = f"This pull request makes {names(red.jobs)} fail on main. Newer work changed the same lines as this pull request, so the script cannot take it out."
        github.comment(change.number, text)
        return
    # GitHub starts no checks if a title contains `[skip ci]`.
    title = f'Back out "{change.title}"'.replace("[", "(").replace("]", ")")
    reason = f"Pull request #{change.number} makes these jobs fail on main: {names(red.jobs)}."
    body = f"{reason}\n\nThis pull request undoes that change and does nothing else. The failed run is {red.run['html_url']}."
    head = commit(tree, red.run["head_sha"], f"{title}\n\n{reason}")
    branch = f"{BACK_OUT}/{change.number}"
    github.push(f"Push {branch}", {branch: head})
    fields = (f"title={title}", f"body={body}", f"head={branch}", "base=main")
    try:
        github.send(f"Open a pull request: {title}", "pulls", *fields, env=github.app)
    except subprocess.CalledProcessError:
        # If the branch stayed, the next run could not push it again.
        github.delete([branch])
        raise
    text = f"{reason} A program opened a pull request that takes this change out. Repair the change, and send it in a new pull request."
    github.comment(change.number, text)


def passed_the_failed_jobs(github, red, runs):
    """GitHub also counts a skipped job as passed, so this function looks at each job by itself."""
    results = {}
    for run in runs:
        if run["path"] == ".github/workflows/ci.yml":
            results = github.results(run)
    return all(results.get(job) == "success" for job in red.jobs)


def still_fails(red, pull):
    """Finds out whether main still fails although this merged pull request took the change out."""
    return bool(pull["merged_at"]) and is_ancestor(pull["merge_commit_sha"], red.run["head_sha"])


def after_closing(github, red, pull):
    if still_fails(red, pull):
        text = f"{names(red.jobs)} failed on main after this pull request merged. Someone has to repair main."
        github.comment(pull["number"], text)
    else:
        print(f"#{pull['number']} was merged or closed, so the script does not take the change out again.")


def problem_with_the_checks(runs):
    """Returns the reason why the checks can never pass. If there is none, returns `None`."""
    if not runs:
        return (
            "GitHub started no checks for this pull request. It may have a merge conflict. Someone has to repair main."
        )
    failed = {run["name"] for run in runs if run["conclusion"] in FAILED}
    if not failed:
        return None
    text = f"These workflows fail here, although the change is taken out: {names(failed)}. The script does not merge this pull request. Someone has to repair main."
    if "Change size" in failed:
        text += ' If the revert is too large, the owner can add the label "large change".'
    return text


def reason_for_the_owner(github, red, pull, change, runs):
    """Returns the reason why only the owner may merge the pull request. If there is none, returns `None`."""
    if pull["user"]["login"] != github.app_login:
        return "The script did not open this pull request, so the owner has to approve it."
    if not passed_the_failed_jobs(github, red, runs):
        return "At least one job that fails on main did not run here, so the owner has to approve this pull request."
    if not is_exact_revert(change, pull["head"]["sha"]):
        return "This pull request is not an exact revert, so the owner has to approve it."
    reason = reason_to_keep(change)
    return f"The owner has to approve this pull request. {reason}" if reason else None


def enqueue(github, pull):
    number = pull["number"]
    if github.has_comment(number, QUEUED):
        return
    fields = ["-f", f"query={ENQUEUE}", "-f", f"pull={pull['node_id']}", "-f", f"commit={pull['head']['sha']}"]
    try:
        github.change(f"Put #{number} in the merge queue", ["gh", "api", "graphql", *fields], github.app)
    except subprocess.CalledProcessError:
        github.comment(number, "GitHub refused to put this pull request in the queue. The owner has to merge it.")
        raise
    github.comment(number, QUEUED)


def follow_up(github, red, pull, change):
    """Puts a pull request from this script in the merge queue after its checks have passed.

    The script does this only once. If the pull request leaves the queue again, a
    person or an agent has to find out why.
    """
    if pull["state"] == "closed":
        after_closing(github, red, pull)
        return

    path = f"actions/runs?event=pull_request&head_sha={pull['head']['sha']}&per_page=100"
    # The loop reads the list from the oldest run to the newest. Each run replaces the
    # earlier run of the same workflow.
    newest = {run["workflow_id"]: run for run in reversed(json.loads(github.read(path))["workflow_runs"])}
    runs = list(newest.values())
    problem = problem_with_the_checks(runs)
    if not problem and not {run["conclusion"] for run in runs} <= PASSED:
        print(f"The checks of #{pull['number']} have not all passed yet.")
        return
    problem = problem or reason_for_the_owner(github, red, pull, change, runs)
    if problem:
        github.comment(pull["number"], problem)
    else:
        enqueue(github, pull)


def list_random_failure(github, run, jobs):
    """Adds the jobs to the issue "Checks that failed at random". Skips each job that is already listed for this run."""
    # Anyone can open an issue with this title, so the script looks only at issues from a
    # workflow. A closed issue also counts, or its old failures would go on a new list.
    issues = github.read_list("issues?creator=github-actions%5Bbot%5D&state=all&per_page=100")
    issues = [issue for issue in issues if issue["title"] == UNRELIABLE]
    texts = [issue["body"] or "" for issue in issues]
    for issue in issues:
        comments = github.read_list(f"issues/{issue['number']}/comments?per_page=100")
        texts += [comment["body"] for comment in comments if comment["user"]["login"] == AUTHOR[0]]
    texts = [text for text in texts if text.endswith(f" {run['html_url']}")]
    jobs = {job for job in jobs if not any(f"`{job}`" in text for text in texts)}
    if not jobs:
        return

    text = f"{names(jobs)} failed and then passed, although no file changed: {run['html_url']}"
    still_open = [issue["number"] for issue in issues if issue["state"] == "open"]
    if still_open:
        github.comment(still_open[0], text)
    else:
        github.send(f"Open the issue {UNRELIABLE}: {text}", "issues", f"title={UNRELIABLE}", f"body={text}")


def after_success(github, run):
    """Writes down the jobs that passed only the second time. Deletes the branches of old trials."""
    # If someone canceled the first try, the list is empty.
    if run["run_attempt"] > 1 and (jobs := github.failed_jobs(run, 1)):
        list_random_failure(github, run, jobs)

    branches = [branch["ref"] for branch in github.read_list(f"git/matching-refs/heads/{TRIAL}/")]
    branches = [branch for branch in branches if TRIAL_BRANCH.fullmatch(branch)]
    if branches:
        github.delete(branches)


def look_at_main(github):
    """Finds out what is wrong with main. If nothing is wrong, returns `None`."""
    runs = [run for run in github.runs("main") if run["conclusion"] in FAILED | {"success"}]
    if not runs or runs[0]["conclusion"] == "success":
        if runs:
            after_success(github, runs[0])
        return None

    good = next((run["head_sha"] for run in runs if run["conclusion"] == "success"), None)
    if good is None:
        raise LookupError("None of the newest 100 runs on main passed.")
    run = runs[0]
    red = Red(run, github.failed_jobs(run, run["run_attempt"]), good, changes_since(github, good, run["head_sha"]), {})
    if run["run_attempt"] > 1:
        numbers = [change.number for change in red.changes]
        red.trials = {name: trial_result(github, red, name) for name in ["good", *numbers]}
    return red


def find_back_out(github, red):
    """Looks for a pull request that undoes one of the changes. Returns it and the change."""
    for change in red.changes:
        path = f"pulls?state=all&head={{owner}}:{BACK_OUT}/{change.number}"
        pulls = github.read_list(path)
        if pulls:
            return pulls[0], change
    return None


def take_next_step(github):
    red = look_at_main(github)
    if red is None:
        print("The newest finished run on main passed.")
        return

    found = find_back_out(github, red)
    if found and not (red.run["run_attempt"] == 1 and still_fails(red, found[0])):
        follow_up(github, red, *found)
        return

    step = next_step(red)
    print(f"Next step: {step.action}. {step.reason}".strip())
    if step.action == "repeat":
        github.send("Run the failed jobs again", f"actions/runs/{red.run['id']}/rerun-failed-jobs", env=github.app)
    elif step.action == "try":
        start_trials(github, red, step.about)
    elif step.action == "back out":
        back_out(github, red, next(change for change in red.changes if change.number == step.about[0]))
    elif step.action == "tell":
        failed = f"These jobs fail on main: {names(red.jobs)}." if red.jobs else "The checks fail on main."
        for number in step.about:
            github.comment(number, f"{failed} {step.reason} Someone has to repair main.")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])  # nomut - only the help text changes
    parser.add_argument("--dry-run", action="store_true", help="print the next step and change nothing")
    take_next_step(GitHub(parser.parse_args().dry_run))


if __name__ == "__main__":
    main()
