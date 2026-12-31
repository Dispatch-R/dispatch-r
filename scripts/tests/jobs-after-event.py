#!/usr/bin/env python3
"""Prints the jobs of a workflow file that GitHub (https://github.com/) runs after an event.

test-documents-only.sh uses this script to compare the merge queue, the run on
main, and the nightly run:

    python3 scripts/tests/jobs-after-event.py .github/workflows/ci.yml schedule

The script reads the condition of each job as GitHub does. If GitHub skips a job,
it also skips the jobs that need it. A job with `always()` or `cancelled()` in its
condition is an exception. The script treats every output of a job as `false`. In
ci.yml, that value means that a job has to run. The merge queue may skip a job if
the changed files do not need it, but the test needs the longest list.

If a condition has a word that `VALUES` does not list, the script fails with a
`KeyError`. Add the word to `VALUES`.

We compared two tools:

- actionlint (https://github.com/rhysd/actionlint) finds mistakes in a condition.
  It does not list the jobs that run.
- act (https://github.com/nektos/act) can list the jobs for an event, but its list
  also has the jobs that their conditions skip.
"""

import re
import sys
from pathlib import Path

import yaml

VALUES = {
    "&&": " and ",
    "||": " or ",
    "!": " not ",
    "always()": "True",
    "cancelled()": "False",
    "github.ref": "'refs/heads/main'",
    "vars.MIRROR_URL": "'an address'",
    "vars.WINDOWS_TESTS": "'true'",
}
WORD = re.compile(r"'[^']*'|[\w.-]+(?:\(\))?|&&|\|\||!(?!=)")


def is_met(condition, event):
    def in_python(word):
        text = word[0]
        if text.startswith("'"):
            return text
        if re.fullmatch(r"needs\.[\w-]+\.outputs\.\w+", text):
            return "'false'"
        return repr(event) if text == "github.event_name" else VALUES[text]

    condition = condition.removeprefix("${{").removesuffix("}}")
    return bool(eval(WORD.sub(in_python, condition).strip(), {}))  # noqa: S307 - the text is from our own workflow file


def jobs_after(event, jobs):
    runs = {}
    for name, job in jobs.items():
        needs = job.get("needs", [])
        needs = [needs] if isinstance(needs, str) else needs
        condition = job.get("if", "'true'")
        ignores_needs = re.search(r"(always|cancelled)\(\)", condition)
        runs[name] = is_met(condition, event) and (bool(ignores_needs) or all(runs[need] for need in needs))
    return sorted(name for name, run in runs.items() if run)


if __name__ == "__main__":
    workflow, event = sys.argv[1:]
    print(*jobs_after(event, yaml.safe_load(Path(workflow).read_text(encoding="utf-8"))["jobs"]), sep="\n")
