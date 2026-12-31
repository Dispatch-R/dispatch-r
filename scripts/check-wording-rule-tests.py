#!/usr/bin/env python3
"""Checks that each of our wording rules has two examples.

A rule for Vale (https://vale.sh/) is a pattern. A pattern that is too narrow
misses bad wording, and a pattern that is too wide reports good wording. For
those reasons, each rule needs an example that it must report and an example
that it must leave alone. The examples are cases in the `.test.yml` file beside
the rule:

    - name: an order with a reason after a colon
      input: |
        Do not retry here: a repeated write could move a train.
      contains: DispatchR.DontThenColon

    - name: an order with no colon
      input: |
        Never send a command twice.
      want: ""
      absent: DispatchR.DontThenColon

`contains`, or a line of `want`, names a rule that must report the input.
`absent` names a rule that must leave the input alone. A case with only
`want: ""` does not count, because no rule is named in it.

This script reads the cases in the `.test.yml` files and does not run them.
`vale test` runs them. Its option `--coverage` fails a rule that reports nothing
in any case. This script also covers the rules that run without that option, and
it asks for a case that names the rule. The script cannot tell whether an
example to leave alone is close to the rule's pattern. A reviewer judges that.
Run the script from the repository root:

    pre-commit run check-wording-rule-tests --all-files

Lists every found problem. If anything is wrong, the script exits with status 1.
"""

import re
import subprocess
import sys
from pathlib import Path

import yaml

# The path of a rule file has three parts, as in .vale/<style>/<name>.yml.
RULE_PARTS = 3
# A line of `want` has the line number, the column, the rule, and the message.
WANT_LINE = re.compile(r"^\d+:\d+:([\w-]+\.[\w-]+):", re.MULTILINE)


def tracked_files():
    """Returns each file under .vale that git tracks.

    Git does not track the packages that Vale installs there.
    """
    listed = subprocess.run(["git", "ls-files", "-z", "--", ".vale"], capture_output=True, check=True).stdout.decode()
    return [Path(name) for name in listed.split("\0") if name]


def names(value):
    """Returns a `contains` or `absent` value as a list, as Vale reads it."""
    if value is None:
        return []
    return [value] if isinstance(value, str) else list(value)


def read_tracked():
    """Returns our rules, by name, and each test case with the file that holds it."""
    rules, cases = {}, []
    for path in tracked_files():
        # .vale/<style>/<name>.yml is a rule, and .vale/config holds no rules.
        if len(path.parts) != RULE_PARTS or path.parts[1] == "config" or path.suffix != ".yml":
            continue
        if path.name.endswith(".test.yml"):
            cases += [(path, case) for case in yaml.safe_load(path.read_text("utf-8")) or []]
        else:
            rules[f"{path.parts[1]}.{path.stem}"] = path
    return rules, cases


def misspelled(rules, cases):
    """Returns a problem for each misspelled name in a case.

    Such a name starts with one of our style names, but no rule has that name.
    """
    styles = {name.split(".")[0] for name in rules}
    problems = []
    for path, case in cases:
        # A misspelled name in `absent` always passes in `vale test`.
        # An entry of `contains` may add a colon and words of the message.
        entries = [entry.split(":")[0] for entry in names(case.get("contains"))]
        for name in entries + names(case.get("absent")):
            if name.split(".")[0] in styles and name not in rules:
                problems.append(f"{path}: case {case.get('name')!r} names {name}. No rule has that name.")
    return problems


def missing(rules, cases):
    """Returns a problem for each example that a rule lacks."""
    reported, left_alone = set(), set()
    for _, case in cases:
        if str(case.get("input") or "").strip():
            left_alone.update(names(case.get("absent")))
            reported.update(entry.split(":")[0] for entry in names(case.get("contains")))
            reported.update(WANT_LINE.findall(case.get("want") or ""))
    problems = []
    for name, path in sorted(rules.items()):
        if name not in reported:
            problems.append(f"{path}: no case shows text that {name} must report. Add a case with `contains: {name}`.")
        if name not in left_alone:
            problems.append(
                f"{path}: no case shows text that {name} must leave alone. Add a case with `absent: {name}`."
            )
    return problems


def main():
    rules, cases = read_tracked()
    if not rules:
        print(f"{sys.argv[0]}: found no rules under .vale", file=sys.stderr)
        return 1
    problems = misspelled(rules, cases) + missing(rules, cases)
    for problem in problems:
        print(problem, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
