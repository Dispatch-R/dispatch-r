#!/usr/bin/env python3
"""Checks the form of a commit message.

Write the summary like an instruction, such as "Add the roster", and leave off
the final period. Then leave a blank line and explain why you made the change.
The message also has to cover these points about the staged change:

- Name each package that is new to the repository.
- If you change an `at_most` limit of a benchmark, give the count that you
  measured.

To check a message, use this command from the repository root:

    python3 scripts/check-commit-form.py message.txt

Our commit hook checks only the messages of LLM agents. See
scripts/run-for-agents.sh for how the hook recognizes an agent. The hook adds the
argument --agent. With --agent, the message must also end with a paragraph of
credits. The credits must name each model that wrote the change, in a line such
as `Assisted-by: Claude Sonnet 5.6 Low`. See scripts/name-models.py, which writes
these lines for Claude Code (https://claude.com/product/claude-code).

Other tools do a similar job. The tool named committed (version 1.1.12) catches
"added" but misses "Added". The tool named git-sumi has no rule for a missing
body. We could use gitlint to check for the period and the body, but we would
still have to write our own list of words to catch "Added".
"""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

if sys.version_info >= (3, 11):
    import tomllib
else:
    import tomli as tomllib

VERBS = {
    "add", "change", "clean", "correct", "create", "fix", "implement", "keep", "make", "move",
    "refuse", "remove", "rename", "replace", "support", "update", "use",
}  # fmt: skip
WRONG_ENDINGS = ("s", "es", "d", "ed", "ing")
# Merge commits and fixup commits need only a summary. Git writes the message
# for a merge, and a fixup gets folded into an earlier commit.
# Git puts the name of a branch, tag, or commit in quotes. A summary that a person
# or an agent writes, such as "Merge the two lists", does not match.
NEEDS_ONLY_SUMMARY = re.compile(
    r"Merge ((remote-tracking )?branch(es)?|tags?|commits?) '|Merge pull request #|(fixup|squash)! "
)
BODY = re.compile(r"\n+(?!#|(?i:[\w-]+-by: ))[^\n]")
# Finds the value of each `Assisted-by:` line.
ASSISTED_BY = re.compile(r"^Assisted-by:[ \t]*(.*?)[ \t]*$", re.IGNORECASE | re.MULTILINE)
NAMES_NO_MODEL = {"", "ai", "llm"}
CREDIT = re.compile(r"(?i)[\w-]+-by:")
# Git writes this line above the diff that `git commit --verbose` adds.
SCISSORS = re.compile(r"^. -+ >8 -+$.*", re.MULTILINE | re.DOTALL)

MANIFEST = re.compile(r"(^|/)(Cargo\.toml|package\.json|requirements[\w-]*\.txt)$")
CARGO_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")
REQUIREMENT = re.compile(r"^([A-Za-z][\w.-]*)", re.MULTILINE)

# A digit that stands alone. The digits of an ID such as ACC-12 and of an issue
# such as #12 do not count. The digits of a version such as 3.10 still count.
FIGURE = re.compile(r"(?<![\w#.])(?<!\w-)\d")

LIMIT = re.compile(r"\bat_most\(([\d_]+)\)[\s\S]*?\bfn\s+(\w+)")


def has_wrong_ending(word):
    stems = {word.removesuffix(ending) for ending in WRONG_ENDINGS if word.endswith(ending)}
    return any(stem in VERBS or f"{stem}e" in VERBS for stem in stems)


def trailers(message):
    """Returns the lines that git reads as trailers, such as "Co-Authored-By: Sam"."""
    command = ["git", "interpret-trailers", "--parse", "--no-divider"]
    return subprocess.run(command, input=message, stdout=subprocess.PIPE, encoding="utf-8", check=True).stdout


def git(*arguments, check=True):
    command = ["git", "-c", "core.quotePath=false", *arguments]
    return subprocess.run(command, stdout=subprocess.PIPE, encoding="utf-8", errors="replace", check=check).stdout


def staged_files(*paths):
    """Returns the status, old path, and new path of each staged file."""
    lines = git("diff", "--cached", "--name-status", "-M", "--", *paths).splitlines()
    return [(status[0], names[0], names[-1]) for status, *names in (line.split("\t") for line in lines)]


def words_of(message):
    """Returns the message without git's comments and the credits."""
    command = ["git", "stripspace", "--strip-comments"]
    text = subprocess.run(
        command, input=SCISSORS.sub("", message), stdout=subprocess.PIPE, encoding="utf-8", check=True
    ).stdout
    return "\n".join(line for line in text.splitlines() if not CREDIT.match(line))


def cargo_packages(table):
    for key, value in table.items():
        if not isinstance(value, dict):
            continue

        if key not in CARGO_TABLES:
            yield from cargo_packages(value)
            continue

        for name, wanted in value.items():
            wanted = wanted if isinstance(wanted, dict) else {}

            # A dependency with a `path` key is one of our own crates. If an entry
            # has `workspace = true`, it is skipped here and counted in the
            # workspace's list.
            if "path" not in wanted and "workspace" not in wanted:
                yield wanted.get("package", name)


def packages(path, text):
    """Returns the names of the outside packages that a file of dependencies
    asks for.
    """
    if path.endswith("Cargo.toml"):
        return set(cargo_packages(tomllib.loads(text)))

    if path.endswith("package.json"):
        manifest = json.loads(text)
        return {*manifest.get("dependencies", {}), *manifest.get("devDependencies", {})}

    return set(REQUIREMENT.findall(text))


def all_packages(listing, revision):
    paths = [path for path in git(*listing).splitlines() if MANIFEST.search(path)]
    return set().union(*(packages(path, git("show", f"{revision}:{path}")) for path in paths))


def unnamed_packages(words):
    if not any(MANIFEST.search(new) for _, _, new in staged_files()):
        return

    added = all_packages(["ls-files"], "") - all_packages(["ls-tree", "-r", "--name-only", "HEAD"], "HEAD")
    said = words.lower().replace("_", "-")
    missing = [
        name
        for name in sorted(added)
        if not re.search(rf"(?<![\w-]){re.escape(name.lower().replace('_', '-'))}(?![\w-])", said)
    ]

    if missing:
        yield f"Name each new package in the message: {', '.join(missing)}."


def limits(text):
    return {name: number for number, name in LIMIT.findall(text)}


def limits_without_figure(words):
    if FIGURE.search(words):
        return

    for status, old, new in staged_files("*/benches/*.rs"):
        if status in "AD":
            continue

        before, after = limits(git("show", f"HEAD:{old}")), limits(git("show", f":{new}"))

        for name in sorted(before.keys() & after.keys()):
            if before[name] != after[name]:
                yield f"You changed the `at_most` limit of {name}. Put the count that you measured in the message."


def staged_problems(message):
    """Checks the message against the staged change, with one rule for each
    point in the module's opening comment.
    """
    # If the repository has no commit yet, these checks are skipped.
    if not git("rev-parse", "--quiet", "--verify", "HEAD", check=False):
        return

    words = words_of(message)
    yield from unnamed_packages(words)
    yield from limits_without_figure(words)


def names_models(message):
    """Returns true if the credits have an `Assisted-by:` line and each such line names a model."""
    values = ASSISTED_BY.findall(trailers(message))
    return bool(values) and not any(value.lower() in NAMES_NO_MODEL for value in values)


def problems(message, by_agent):
    summary, _, rest = message.lstrip("\n").partition("\n")
    first_word = re.match(r"[\w-]*", summary).group().lower()
    if has_wrong_ending(first_word):
        yield 'Start the summary with a word such as "Add" or "Fix", not "Added" or "Fixes".'

    if summary.endswith("."):
        yield "Remove the period at the end of the summary."

    if NEEDS_ONLY_SUMMARY.match(summary):
        return

    # A revert is skipped, because the message of the undone commit already
    # describes the change.
    if not summary.startswith('Revert "'):
        yield from staged_problems(message)

    if not BODY.match(rest):
        yield "Leave a blank line below the summary, then write the reason for the change."

    if by_agent and not names_models(message):
        yield (
            "Write one line for each model that wrote the change, such as `Assisted-by: Claude Sonnet 5.6 Low`. The line "
            "gives the model, its version, and the effort. If you are not sure of them, look them up. If the message "
            "already ends with a line such as `Co-Authored-By: Sam`, write yours on the next line. Otherwise, leave a "
            "blank line after the message and then write yours."
        )


def main():
    parser = argparse.ArgumentParser(description="Checks the form of a commit message.")
    parser.add_argument("message", type=Path, help="the file with the commit message")
    parser.add_argument("--agent", action="store_true", help="also require an `Assisted-by:` line")
    arguments = parser.parse_args()
    found = list(problems(arguments.message.read_text(encoding="utf-8"), arguments.agent))
    for problem in found:
        print(problem)

    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
