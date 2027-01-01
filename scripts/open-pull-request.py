#!/usr/bin/env python3
"""Checks your work, and then opens a pull request on GitHub (https://github.com/) or edits its description.

Save the description in a file and push your branch. Then run one of these
commands from the repository root:

    python3 scripts/open-pull-request.py description.md --title "Sort the car list"
    python3 scripts/open-pull-request.py description.md --edit 123

The first command opens a pull request for the current branch. The second
command replaces the description of pull request 123. The script looks for
conflicts only when it opens a pull request. If the script finds a problem, it
changes nothing on GitHub and exits with status 1. If it cannot finish a check,
it changes nothing and exits with status 2.

If an LLM agent wrote the description or works in your clone, the script runs
the same wording check that .github/workflows/description.yml runs. The check
reads the title too.

In such a description, the script also writes one `Assisted-by:` line for each
model that the commits name. Your file stays as it is.

The script also asks git to merge your branch with its base branch and with
every other open pull request. git writes the result into its own database and
leaves your files alone. If your branch has a conflict with the base branch, the
script does not open the pull request. If your branch has a conflict with other
open pull requests, the script still opens yours. At the end, the script lists
those pull requests and the files that have a conflict.

With --dry-run, the script makes every check and stops before it changes
anything on GitHub. The branch has to be in the repository of the project, and
the remote `origin` has to point there. The GitHub CLI chooses the repository. If
it chooses a fork, the script stops with an error.

The script needs pre-commit (https://pre-commit.com/), Git 2.38 or newer
(https://git-scm.com/), and the GitHub CLI (https://cli.github.com/). It uses
only `gh api`, because `gh pr create` needs GitHub's GraphQL interface, and some
cloud computers refuse that interface to an agent. The checks on GitHub start
only after the pull request is open, and a git hook cannot read the description.
For those reasons, the checks are in this script.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
REPOSITORY = "repos/{owner}/{repo}"
PULL_REQUESTS = f"{REPOSITORY}/pulls"
CONFLICT = 1
# Finds the exit code that pre-commit prints for a failed hook. If Vale
# (https://vale.sh/) refuses a text, the code is 1. If Vale cannot run, the code
# is 2.
EXIT_CODE = re.compile(r"^- exit code: (\d+)$", re.MULTILINE)
REFUSED = "1"
WORDING_RULES = (
    ".vale",
    ".vale.ini",
    "scripts/check-agent-wording.py",
    "scripts/find-agent-description.sh",
    "scripts/run-for-agents.sh",
    "scripts/vale-sync.sh",
)


class CheckError(Exception):
    """A check could not run."""


def run(*command, **settings):
    return subprocess.run(command, capture_output=True, encoding="utf-8", check=False, **settings)


def output(*command, **settings):
    """Runs a command and returns what it printed. If the command fails, raises a CheckError."""
    done = run(*command, **settings)
    if done.returncode != 0:
        raise CheckError(f"{' '.join(command[:3])}: {(done.stderr or done.stdout).strip()}")

    return done.stdout.strip()


def git(*arguments):
    return output("git", *arguments)


def agent_wrote(path):
    """Returns true if an LLM agent wrote the description or works in this clone."""
    marked = output("sh", str(SCRIPTS / "find-agent-description.sh"), str(path)) == "true"
    return marked or output("sh", str(SCRIPTS / "run-for-agents.sh"), "echo", "agent") == "agent"


def name_models(text, commits):
    """Returns the description with one `Assisted-by:` line for each model that wrote the commits."""
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder, "description.md")
        path.write_text(text, encoding="utf-8")
        output(sys.executable, str(SCRIPTS / "name-models.py"), "--commits", commits, str(path))
        return path.read_text(encoding="utf-8")


def commits_of(number):
    """Returns the range of the commits in a pull request."""
    address = f"{PULL_REQUESTS}/{number}"
    base = output("gh", "api", "--jq", ".base.ref", address)
    newest = newest_commits(base)[base]
    head = output("gh", "api", "--jq", ".head.sha", address)
    fetch(newest, head)
    return f"{newest}..{head}"


def commits_since(base):
    """Returns the range of the commits that your branch adds to its base branch."""
    newest = newest_commits(base)[base]
    fetch(newest)
    return f"{newest}..HEAD"


def wording_problems(text, title):
    """Checks the wording of the title and the description. If the check fails, returns a list that holds the report. Otherwise returns an empty list."""
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder, "description.md")
        path.write_text(f"# {title}\n\n{text}", encoding="utf-8")
        if not agent_wrote(path):
            return []

        # This command runs every hook whose ID is `vale`. One of them checks the wording
        # rules for agents, and it runs only if the git setting dispatchr.agent is true.
        # We don't want to change the person's git settings, so these variables
        # turn the setting on for this one command.
        count = int(os.environ.get("GIT_CONFIG_COUNT") or 0)
        setting = {
            "GIT_CONFIG_COUNT": str(count + 1),
            f"GIT_CONFIG_KEY_{count}": "dispatchr.agent",
            f"GIT_CONFIG_VALUE_{count}": "true",
            "PRE_COMMIT_COLOR": "never",
        }
        output("pre-commit", "run", "vale-sync")
        done = run("pre-commit", "run", "vale", "--files", str(path), env=os.environ | setting)

    if done.returncode == 0:
        return []

    report = f"{done.stdout}{done.stderr}"
    if set(EXIT_CODE.findall(done.stdout)) != {REFUSED}:
        raise CheckError(f"The wording check could not run:\n{report}")

    return [f"The wording check refuses this text:\n{report}"]


def vale_version(commit):
    """Returns the lines that name Vale and its version in .pre-commit-config.yaml."""
    vale = "repo: https://github.com/vale-cli/vale$"
    return git("grep", "-h", "--no-line-number", "-A1", vale, commit, "--", ".pre-commit-config.yaml")


def old_wording_rules(mine, base, newest):
    """If the base branch has newer wording rules or a newer Vale than your branch, returns a list with one message. Otherwise returns an empty list."""
    # GitHub merges your branch with the base branch before it checks the description.
    # Your branch needs the newest wording rules from the base branch, so that the
    # script and GitHub use the same rules.
    split = git("merge-base", mine, newest)
    same_rules = not git("diff", "--name-only", split, newest, "--", *WORDING_RULES)
    if same_rules and vale_version(newest) in (vale_version(split), vale_version(mine)):
        return []

    old = f"The branch {base} has newer wording rules or a newer version of Vale than your branch."
    return [f"{old} Merge {base} into your branch first."]


def conflicts(one, other):
    """Returns the names of the files in which two commits have a conflict."""
    done = run("git", "merge-tree", "--write-tree", "--name-only", "--no-messages", one, other)
    if done.returncode not in (0, CONFLICT):
        raise CheckError(f"git merge-tree: {done.stderr.strip()}")

    return set(done.stdout.splitlines()[1:]) if done.returncode == CONFLICT else set()


def open_pull_requests():
    lines = output("gh", "api", "--paginate", "--jq", ".[]", f"{PULL_REQUESTS}?state=open&per_page=100")
    return [json.loads(line) for line in lines.splitlines()]


def newest_commits(base, *branches):
    """Asks `origin` for the newest commit of each branch. If `origin` does not have the base branch, raises a CheckError."""
    lines = git("ls-remote", "origin", *(f"refs/heads/{branch}" for branch in (base, *branches))).splitlines()
    newest = {name.removeprefix("refs/heads/"): commit for commit, name in map(str.split, lines)}
    if base not in newest:
        raise CheckError(f"`origin` has no branch {base}.")

    return newest


def fetch(*commits):
    if git("rev-parse", "--is-shallow-repository") == "true":
        # In a shallow clone, git may not find the commit where two branches split.
        git("fetch", "--quiet", "--no-tags", "--unshallow", "origin")

    git("fetch", "--quiet", "--no-tags", "origin", *commits)


def check_edit(number, description):
    """If an agent edits a description in a clone with old wording rules, returns a list with one message. Otherwise returns an empty list."""
    if not agent_wrote(description):
        return []

    base = output("gh", "api", "--jq", ".base.ref", f"{PULL_REQUESTS}/{number}")
    newest = newest_commits(base)[base]
    fetch(newest)
    return old_wording_rules(git("rev-parse", "HEAD"), base, newest)


def newest_mvp_commits():
    """Asks `origin` for the newest commit of each MVP branch."""
    return [line.split()[0] for line in git("ls-remote", "origin", "refs/heads/mvp/*").splitlines()]


def commits_from_mvp(base, mine, mvp):
    """Returns the commits that your branch shares with an MVP branch and that the base branch does not have.

    If an MVP branch merged your branch, the function also returns your own commits. After a merge, git does not
    record on which branch a commit was made.
    """
    if not mvp:
        return []

    on_mvp = set(git("rev-list", *mvp, f"^{base}").splitlines())
    return [commit for commit in git("rev-list", mine, f"^{base}").splitlines() if commit in on_mvp]


def check_branch(branch, base):
    """Returns two lists. The first list names the problems. The second list names each pull request that has a conflict with your branch."""
    if branch.startswith("mvp/"):
        return [
            "An MVP branch is never merged into main. To bring a part of your MVP to main, put that part on a new branch."
        ], []

    newest = newest_commits(base, branch)
    mine = git("rev-parse", "HEAD")
    others = open_pull_requests()
    mvp = newest_mvp_commits()
    fetch(newest[base], *mvp, *(other["head"]["sha"] for other in others))
    problems = old_wording_rules(mine, base, newest[base])
    if newest.get(branch) != mine:
        problems.append(f"The newest commit of {branch} is not on GitHub. Push the branch first.")

    if copied := commits_from_mvp(newest[base], mine, mvp):
        problems.append(
            "These commits are also on an MVP branch. Squash them into new commits, and have those reviewed:\n"
            + listed(git("log", "-1", "--format=%h %s", commit) for commit in copied)
        )

    if files := conflicts(newest[base], mine):
        problems.append(f"Your branch has a conflict with {base} in these files:\n{listed(files)}")

    changed = set(git("diff", "--name-only", "--no-renames", f"{newest[base]}...{mine}").splitlines())
    messages = []
    for other in others:
        # If another pull request has a conflict with the base branch in a file, git can
        # also report that file when it merges your branch with that pull request. If you
        # did not change the file, the code below removes it from the list.
        head = other["head"]["sha"]
        files = conflicts(mine, head) - (conflicts(newest[base], head) - changed)
        if files:
            messages.append(f"Pull request {other['number']}, {other['title']}:\n{listed(files)}")

    return problems, messages


def listed(files):
    return "\n".join(f"  {name}" for name in sorted(files))


def send(method, path, fields):
    """Sends the fields to GitHub and returns the address of the pull request."""
    done = output("gh", "api", "-X", method, path, "--input", "-", input=json.dumps(fields))
    return json.loads(done)["html_url"]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("description", type=Path, help="the file with the description")
    what = parser.add_mutually_exclusive_group(required=True)
    what.add_argument("--title", help="open a pull request with this title")
    what.add_argument("--edit", type=int, metavar="NUMBER", help="replace the description of this pull request")
    parser.add_argument("--base", help="the branch to merge into (default: main)")
    parser.add_argument("--draft", action="store_true", help="open the pull request as a draft")
    parser.add_argument("--dry-run", action="store_true", help="only make the checks")
    options = parser.parse_args()
    for name in ("base", "draft"):
        if options.edit and getattr(options, name):
            parser.error(f"--{name} works only with --title")

    if output("gh", "api", "--jq", ".fork", REPOSITORY) == "true":
        raise CheckError(
            "The GitHub CLI chose a fork as the repository. Set `origin` to the repository of the project. "
            "If the GitHub CLI still chooses the fork, run `gh repo set-default`."
        )

    text = options.description.read_text(encoding="utf-8")
    if agent_wrote(options.description):
        text = name_models(text, commits_of(options.edit) if options.edit else commits_since(options.base or "main"))

    title = options.title or output("gh", "api", "--jq", ".title", f"{PULL_REQUESTS}/{options.edit}")
    problems, messages = wording_problems(text, title), []
    if options.edit:
        problems += check_edit(options.edit, options.description)
        method, path, fields = "PATCH", f"{PULL_REQUESTS}/{options.edit}", {"body": text}
    else:
        branch = git("symbolic-ref", "--short", "HEAD")
        base = options.base or "main"
        more, messages = check_branch(branch, base)
        problems += more
        method, path = "POST", PULL_REQUESTS
        fields = {"title": options.title, "body": text, "head": branch, "base": base, "draft": options.draft}

    if problems:
        print("\n\n".join(problems))
    else:
        print("Every check passed." if options.dry_run else send(method, path, fields))

    if messages:
        print("\nYour branch has a conflict with these open pull requests:\n" + "\n".join(messages))
        print("Ask the person who merges pull requests whether to merge yours or one of these first.")

    return 1 if problems else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (CheckError, OSError) as error:
        print(f"open-pull-request: {error}", file=sys.stderr)
        sys.exit(2)
