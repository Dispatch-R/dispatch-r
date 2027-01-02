#!/usr/bin/env python3
"""Finds each open pull request that passes our checks by itself but fails them after your change merges.

    python3 scripts/check-open-pull-requests.py

Suppose that your change adds a wording rule, and another open pull request has a
sentence that breaks the rule. Both pass their checks. After one of them merges, the
merge queue refuses the other change. The same happens if the pull request adds the rule
and your change has the sentence. This script finds both cases early. It takes the last
commit of your branch and names each pull request that would fail after that commit
merges.

If an LLM agent pushes, a git hook runs the script. The script never refuses the push,
and it changes nothing on GitHub (https://github.com/). If it cannot finish, it prints
the reason.

The script first asks GitHub for the open pull requests. It skips a pull request if
neither that pull request nor your change edits a check. Otherwise, it joins the two
changes with the newest main branch in a temporary folder and runs the quick checks
there. If a check fails, the script runs the checks on each change alone. If both
changes pass the check alone, the script reports the failure. It works on up to four
pull requests at once.

The script runs the checks of each pull request on your computer, so it runs code that
nobody may have reviewed yet. It skips a pull request from a fork, because anyone can
write one. It also skips a pull request that a program opened. For example, Dependabot
(https://docs.github.com/code-security/dependabot) can ask for a new release of a check
from another project. The script prints the numbers of the pull requests that it skips.

The quick checks are hooks in .pre-commit-config.yaml. A hook is a quick check if it has
no `stages` setting of its own and does not test our scripts. Clippy
(https://github.com/rust-lang/rust-clippy) and the checks of a commit message have that
setting, so the script does not run them.

After a person has approved a pull request, GitHub's merge queue runs every check on the
joined changes. The script needs the GitHub CLI (https://cli.github.com/), pre-commit
(https://pre-commit.com/), and Git 2.38 or newer (https://git-scm.com/).
"""

import argparse
import importlib.util
import os
import re
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from fnmatch import fnmatchcase
from pathlib import Path

import yaml

SPEC = importlib.util.spec_from_file_location("open_pull_request", Path(__file__).with_name("open-pull-request.py"))
github = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(github)
git = github.git

HOOKS = ".pre-commit-config.yaml"
# The quick checks read their rules from these files. A `*` also matches a slash.
CHECK_FILES = (
    ".ast-grep/*",
    ".gitignore",
    ".markdownlint-cli2.yaml",
    ".vale.ini",
    ".vale/*",
    "_typos.toml",
    "l10n.toml",
    "ruff.toml",
    "rustfmt.toml",
    "scripts/*.toml",
    "scripts/check-*",
)
# The script leaves out the hooks that only test our own scripts.
TESTS_A_SCRIPT = re.compile(r"scripts/tests/|\bvale test\b")
AT_ONCE = 4
FAILED = re.compile(r"^(.*?)\.\.+.*Failed$", re.MULTILINE)
RESULT = re.compile(r"\.\.+.*(Passed|Skipped|Failed)$")
IDENTITY = ("-c", "user.name=check", "-c", "user.email=check@example.invalid", "-c", "commit.gpgsign=false")


def read_hooks(commit):
    """Reads the settings of pre-commit. Returns the version, the name, and the settings of each hook."""
    text = git("show", f"{commit}:{HOOKS}")
    try:
        return [
            (repository.get("rev"), hook.get("alias", hook["id"]), hook)
            for repository in yaml.safe_load(text)["repos"]
            for hook in repository["hooks"]
        ]
    except (yaml.YAMLError, KeyError, TypeError, AttributeError) as error:
        raise github.CheckError(f"{HOOKS} has a mistake in commit {commit}: {error!r}") from error


def hooks_at(commit):
    """Returns a list of the quick checks and the names of the other hooks."""
    quick, skipped = [], set()
    for version, name, hook in read_hooks(commit):
        if "stages" in hook or name == "program-tests" or TESTS_A_SCRIPT.search(hook.get("entry", "")):
            skipped.add(name)
        else:
            quick.append((version, hook))

    return quick, skipped


def edits_a_check(main, commit):
    """Finds out whether a change edits a quick check or the rules of one."""
    files = git("diff", "--name-only", "--no-renames", f"{main}...{commit}").splitlines()
    if any(fnmatchcase(file, pattern) for file in files for pattern in CHECK_FILES):
        return True

    start = git("merge-base", main, commit)
    return HOOKS in files and hooks_at(start)[0] != hooks_at(commit)[0]


def join(one, other):
    """Merges two commits and returns the new commit. If the two have a conflict, returns `None`."""
    if github.conflicts(one, other):
        return None

    tree = git("merge-tree", "--write-tree", one, other)
    return git(*IDENTITY, "commit-tree", tree, "-p", one, "-p", other, "-m", "Joined changes")


class Copy:
    """A temporary clone. The checks run there, so your own files stay as they are."""

    def __init__(self, folder):
        self.folder = folder
        # A git hook sets variables that would make git change your own repository
        # instead of the temporary clone.
        self.environment = {
            name: value
            for name, value in os.environ.items()
            if name == "PRE_COMMIT_HOME" or not name.startswith(("GIT_", "PRE_COMMIT"))
        }
        yours = git("rev-parse", "--path-format=absolute", "--git-common-dir")
        # With --shared, git reads the commits from your own repository and makes no copy of them.
        self.git("clone", "--quiet", "--shared", "--no-checkout", yours, folder)
        # Some wording rules are only for LLM agents. This setting turns them on.
        self.git("config", "dispatchr.agent", "true")

    def git(self, *arguments):
        github.output("git", *arguments, cwd=self.folder, env=self.environment)

    def failures(self, main, commit):
        """Runs the quick checks on the files that differ from main. Returns the names of the failed checks and what pre-commit printed."""
        self.git("checkout", "--quiet", "--force", "--detach", commit)
        environment = self.environment | {"SKIP": ",".join(sorted(hooks_at(commit)[1]))}
        command = ("pre-commit", "run", "--color", "never", "--from-ref", main, "--to-ref", commit)
        # A check can print a line of a file that has bytes that are not UTF-8.
        done = github.run(*command, cwd=self.folder, env=environment, errors="replace")
        report = done.stdout + done.stderr
        names = set(FAILED.findall(report))
        if done.returncode and not names:
            raise github.CheckError(f"pre-commit could not run:\n{report}")

        return names, report


def report_of(name, report):
    """Returns the part of the report that belongs to one check."""
    _, _, rest = f"\n{report}".partition(f"\n{name}..")
    lines = rest.splitlines()[1:]
    end = next((number for number, line in enumerate(lines) if RESULT.search(line)), None)
    return "\n".join(f"    {line}" for line in lines[:end] if line)


def is_trusted(pull):
    """Finds out whether a person opened the pull request from a branch in the repository of the project."""
    # If someone deleted the fork, the answer from GitHub has no repository in it.
    repository = pull["head"]["repo"]
    in_project = repository is not None and repository["full_name"] == pull["base"]["repo"]["full_name"]
    return in_project and pull["user"]["type"] == "User"


def failures_together(joined, alone, main):
    """Returns a list of check names and what pre-commit printed.

    Each check on the list fails on the joined changes and passes on each change alone.
    """
    with tempfile.TemporaryDirectory() as folder:
        copy = Copy(folder)
        failed, report = copy.failures(main, joined)
        for change in alone:
            if failed:
                failed -= copy.failures(main, change)[0]

    return sorted(failed), report


def compare(other, main, mine, mine_edits_a_check):
    """Checks a pull request together with your change. Returns a message for each problem."""
    title = f"Pull request {other['number']}, {other['title']}"
    head = other["head"]["sha"]
    try:
        if not mine_edits_a_check and not edits_a_check(main, head):
            return []

        with_main, theirs = join(main, mine), join(main, head)
        joined = with_main and theirs and join(with_main, theirs)
        if not joined:
            return [f"{title}: the script checked nothing, because git found a conflict."]

        failed, report = failures_together(joined, (theirs, with_main), main)
    except github.CheckError as error:
        return [f"{title}: the script could not finish. {error}"]

    return [f"{title}: this check fails: {name}\n{report_of(name, report)}" for name in failed]


def main():
    argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter).parse_args()
    # pre-commit sets these variables before a push.
    mine = git("rev-parse", os.environ.get("PRE_COMMIT_TO_REF") or "HEAD")
    branch = os.environ.get("PRE_COMMIT_REMOTE_BRANCH") or git("rev-parse", "--symbolic-full-name", "HEAD")
    others = [other for other in github.open_pull_requests() if f"refs/heads/{other['head']['ref']}" != branch]
    skipped = [str(other["number"]) for other in others if not is_trusted(other)]
    others = [other for other in others if is_trusted(other)]
    if skipped:
        print(f"The script skips these pull requests from a fork or from a program: {', '.join(skipped)}.")

    newest = github.newest_commits("main")["main"]
    github.fetch(newest, *(other["head"]["sha"] for other in others))
    mine_edits_a_check = edits_a_check(newest, mine)
    with ThreadPoolExecutor(AT_ONCE) as pool:
        found = pool.map(lambda other: compare(other, newest, mine, mine_edits_a_check), others)
        messages = [message for group in found for message in group]

    if not messages:
        print("No open pull request fails our quick checks because of your change.")
        return

    print("These problems can push a pull request out of the merge queue:\n")
    print("\n\n".join(messages))
    print("\nTell the people who work on these pull requests. If a line above is in your change, repair it.")


if __name__ == "__main__":
    try:
        main()
    except (github.CheckError, OSError, subprocess.SubprocessError) as error:
        print(f"The script could not check the open pull requests. {error}")
