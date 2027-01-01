#!/usr/bin/env python3
"""Turns a pull request into a draft if its checks fail, and marks it as ready after a repair.

    python3 scripts/draft-failing-pull-requests.py COMMIT
    python3 scripts/draft-failing-pull-requests.py COMMIT --dry-run

COMMIT is the full hash of the newest commit of a pull request. The workflow
.github/workflows/draft-failing-pull-requests.yml runs the script each time a check of
a pull request ends. With --dry-run, the script prints what it would do and changes
nothing. To run the script, install gh (https://cli.github.com/) and sign in to GitHub
(https://github.com/).

If a check fails, the script turns the pull request into a draft and writes a comment
with the reason. The owner can allow a change that is too large or too slow by adding a
label. A check that fails only because such a label is missing does not count as a failure.

After a repair, the script marks the pull request as ready again. A person
can also turn a pull request into a draft, and that draft has to stay a draft. The script
reads the history of the pull request on GitHub. It marks a draft as ready only if the
script itself made that draft. If a person has since asked in a comment to keep the draft,
the script leaves the draft alone.

GitHub turns off auto-merge when a pull request becomes a draft. The script does not turn
it on again, because GitHub starts no checks in the merge queue for a pull request that a
workflow put there with its own token.

We compared two similar tools:

- Mark Ready When Ready (https://github.com/kenyonj/mark-ready-when-ready) marks a draft
  as ready when its checks pass. It does not look at who made the draft, and it never
  turns a pull request into a draft.
- Mergify (https://mergify.com/) is a service that can do both by rules. Someone outside
  the project would then have the right to change our pull requests.
"""

import argparse
import json
import re
import subprocess

FAILED = {"failure", "timed_out", "startup_failure"}
PASSED = {"success", "skipped", "neutral"}
# Each of these steps fails only if the change is too large or too slow. The owner can
# allow such a change with a label. After someone adds the label, the failed run stays on
# GitHub until the check runs again. For that reason, the script never counts a failure
# of these steps, even if the pull request has the label.
NEED_A_LABEL = {
    "At most 400 changed lines of the program",
    "Compare the speed with the main branch",
}
# This workflow checks every pull request. If the list of runs does not have a run of this
# workflow yet, other runs can be missing too.
MAIN_WORKFLOW = ".github/workflows/ci.yml"
# If a workflow changes something with its own token, the history on GitHub shows the login
# below. No person can have a login with square brackets.
OUR_LOGIN = "github-actions[bot]"
DRAFT, READY = "convert_to_draft", "ready_for_review"
KEEP = re.compile(r"\bkeep\b.*\bdraft\b", re.IGNORECASE)
AUTO_MERGE_IS_OFF = (
    "The checks passed, so this pull request is ready for review again. GitHub turned off auto-merge when it became a "
    "draft. To merge it automatically, turn on auto-merge again."
)
CHANGE = "mutation($pull: ID!) {{ {name}(input: {{pullRequestId: $pull}}) {{ clientMutationId }} }}"


class GitHub:
    """Reads from GitHub and changes things there.

    With `dry_run`, prints each change and does not make it.
    """

    def __init__(self, dry_run):
        self.dry_run = dry_run

    def read_list(self, path, items=".[]"):
        # With --paginate and --jq, gh reads every page and prints one item on each line.
        command = ["gh", "api", f"repos/{{owner}}/{{repo}}/{path}", "--paginate", "--jq", items]
        lines = subprocess.run(command, stdout=subprocess.PIPE, encoding="utf-8", check=True).stdout.splitlines()
        return [json.loads(line) for line in lines]

    def history(self, pull):
        """Lists the events of a pull request, from the oldest to the newest."""
        return self.read_list(f"issues/{pull['number']}/timeline?per_page=100")

    def send(self, description, path, **fields):
        print(description)
        if not self.dry_run:
            options = [option for name, value in fields.items() for option in ("-f", f"{name}={value}")]
            subprocess.run(["gh", "api", path, *options], stdout=subprocess.DEVNULL, check=True)

    def make_draft(self, pull):
        query = CHANGE.format(name="convertPullRequestToDraft")
        self.send(f"Turn #{pull['number']} into a draft", "graphql", query=query, pull=pull["node_id"])

    def mark_ready(self, pull):
        query = CHANGE.format(name="markPullRequestReadyForReview")
        self.send(f"Mark #{pull['number']} as ready", "graphql", query=query, pull=pull["node_id"])

    def comment(self, pull, text):
        path = f"repos/{{owner}}/{{repo}}/issues/{pull['number']}/comments"
        self.send(f"Comment on #{pull['number']}: {text}", path, body=text)


def newest_runs(github, commit):
    """Returns the newest run of each workflow that checked the commit for a pull request."""
    path = f"actions/runs?event=pull_request&head_sha={commit}&per_page=100"
    runs = sorted(github.read_list(path, ".workflow_runs[]"), key=lambda run: run["id"])
    return list({run["workflow_id"]: run for run in runs}.values())


def needs_only_a_label(job):
    """Finds out whether the job failed only because a label was missing."""
    steps = {step["name"] for step in job["steps"] if step["conclusion"] in FAILED}
    return bool(steps) and steps <= NEED_A_LABEL


def link(item):
    return f"[{item['name']}]({item['html_url']})"


def failures(github, runs):
    """Returns a link to each failed job. Leaves out a job that needs only a label."""
    links = []
    for run in runs:
        if run["conclusion"] not in FAILED:
            continue
        jobs = github.read_list(f"actions/runs/{run['id']}/jobs?per_page=100", ".jobs[]")
        failed = [job for job in jobs if job["conclusion"] in FAILED]
        # If GitHub cannot start a workflow, the run has no jobs.
        if not failed:
            links.append(link(run))
        links += [link(job) for job in failed if not needs_only_a_label(job)]
    return sorted(links)


def have_all_ended(runs):
    """Finds out whether each run passed or failed. A canceled run did neither."""
    ended = all(run["conclusion"] in PASSED | FAILED for run in runs)
    return ended and any(run["path"] == MAIN_WORKFLOW for run in runs)


def events_since_our_draft(history):
    """Returns the events since the script made the draft. If a person made it, returns nothing."""
    changes = [place for place, event in enumerate(history) if event["event"] in {DRAFT, READY}]
    # If the list is empty, the pull request was a draft from the start.
    if not changes:
        return []
    newest = changes[-1]
    return history[newest:] if history[newest]["event"] == DRAFT and is_ours(history[newest]) else []


def is_kept(events):
    """Finds out whether a person asked in a comment to keep the draft."""
    comments = [event["body"] for event in events if event["event"] == "commented" and not is_ours(event)]
    return any(KEEP.search(body) for body in comments)


def is_ours(event):
    # If GitHub deleted the account of a person, the event has no actor.
    return (event.get("actor") or {}).get("login") == OUR_LOGIN


def reason(links):
    return (
        f"These checks failed: {', '.join(links)}.\n\n"
        "This pull request is a draft until the checks pass. Push a repair to the same branch. When the checks pass, a "
        "program marks the pull request as ready for review again.\n\n"
        'If you want to keep the draft for longer, write a comment here with the words "keep draft". '
        'When you are done, choose "Ready for review".'
    )


def look_at(github, pull):
    runs = newest_runs(github, pull["head"]["sha"])
    links = failures(github, runs)
    if links and not pull["draft"]:
        github.make_draft(pull)
        github.comment(pull, reason(links))
    if not pull["draft"]:
        return

    since_draft = events_since_our_draft(github.history(pull))
    if not since_draft:
        return
    if links:
        # If GitHub had a problem right after the script made the draft, the comment is missing.
        if not any(event["event"] == "commented" and is_ours(event) for event in since_draft):
            github.comment(pull, reason(links))
    elif have_all_ended(runs) and not is_kept(since_draft):
        github.mark_ready(pull)
        if any(event["event"] == "auto_merge_disabled" for event in since_draft):
            github.comment(pull, AUTO_MERGE_IS_OFF)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])  # nomut - only the help text changes
    parser.add_argument("commit", help="the full hash of the newest commit of a pull request")
    parser.add_argument("--dry-run", action="store_true", help="print what the script would do and change nothing")
    arguments = parser.parse_args()
    github = GitHub(arguments.dry_run)
    # If someone has pushed a newer commit, the script has nothing to do. The checks of the
    # newer commit start the script again.
    for pull in github.read_list("pulls?state=open&per_page=100"):
        if pull["head"]["sha"] == arguments.commit:
            look_at(github, pull)


if __name__ == "__main__":
    main()
