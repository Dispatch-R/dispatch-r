#!/usr/bin/env python3
"""Checks that the roadmap covers every accepted record and inventory requirement.

A person who plans the next piece of work reads docs/ROADMAP.md. If the roadmap
leaves out a requirement, that person does not see it. If the roadmap has no
link to an accepted decision record, the script reports that record. If the
roadmap never names a requirement from docs/requirements/inventory.md, the
script reports that requirement. The script reads "INV-1 to INV-3" as INV-1,
INV-2, and INV-3.

The column "Expected" gives the month in which each piece will probably be
ready. A cell in that column holds "ready", "no date yet", a month, a range of
months, or a month with "(goal)". The script reports any other text in
that column. If the status of a piece is "done", its expected date has to be
"ready".

A person has to check each status in the roadmap against the code. Run the
script from the repository root:

    python3 scripts/check-roadmap.py

The workflow .github/workflows/update-roadmap.yml opens pull requests that merge
without an approval. Their branches start with "roadmap-dates/". GitHub
(https://github.com/) puts the name of the branch in GITHUB_HEAD_REF. If the
name starts with "roadmap-dates/", the script also compares the newest commit
with the commit before it. Only the expected dates and the day of the update may
differ. An update may not set, change, or remove a goal. To compare the commits on any other branch, run the script with
--only-dates.

Lists every found problem. If anything is wrong, the script exits with status 1.

Similar tools: lychee (https://lychee.cli.rs/) checks that each link leads
somewhere. scripts/check-doc-paths.py checks the files and headings that our
documents name. Both read only what a document already has in it.
"""

import os
import re
import subprocess
import sys
from pathlib import Path

ROADMAP = Path("docs/ROADMAP.md")
RECORDS = "docs/architecture/0*.md"
REQUIREMENTS = Path("docs/requirements/inventory.md")
MONTH = "(?:January|February|March|April|May|June|July|August|September|October|November|December)"
EXPECTED = re.compile(rf"ready|no date yet|(?:{MONTH}(?: 20\d\d)? to )?{MONTH} 20\d\d|{MONTH} 20\d\d \(goal\)")
# A row of a table with the columns "Piece", "Expected", and "Status".
ROW = re.compile(r"\| (?P<piece>.+) \| (?P<expected>[^|]+) \| (?P<status>[^|]+) \|")
HEADINGS = ("Piece", "Expected", "Status")
UPDATED = re.compile(rf"A program last updated the expected dates on {MONTH} \d{{1,2}}, 20\d\d\.")


def requirements_named_in(text):
    for first, last in re.findall(r"\bINV-(\d+)(?:\s+to\s+INV-(\d+))?", text):
        yield from range(int(first), int(last or first) + 1)


def rows_in(text):
    """Yields each row that has an expected date, with the number of its line."""
    for number, line in enumerate(text.splitlines(), 1):
        row = ROW.fullmatch(line)
        if row and row.groups() != HEADINGS:
            yield number, row


def wrong_dates(text):
    for number, row in rows_in(text):
        expected = row["expected"]
        if not EXPECTED.fullmatch(expected):
            yield f'{ROADMAP}:{number}: "{expected}" is not an expected date. Write a month, such as "March 2027".'
        elif (expected == "ready") != (row["status"] == "done"):
            yield f'{ROADMAP}:{number}: the status is "{row["status"]}", but the expected date is "{expected}". Correct one of them.'


def git(*arguments):
    return subprocess.run(["git", *arguments], stdout=subprocess.PIPE, text=True, check=True).stdout


def may_become(old, new):
    """Returns True if an update of the dates may turn `old` into `new`."""
    if UPDATED.fullmatch(old) and UPDATED.fullmatch(new):
        return True
    before, after = ROW.fullmatch(old), ROW.fullmatch(new)
    if not before or not after or before.groups() == HEADINGS:
        return False
    if before["expected"].endswith("(goal)") or after["expected"].endswith("(goal)"):
        return False
    same_words = (before["piece"], before["status"]) == (after["piece"], after["status"])
    return same_words and bool(EXPECTED.fullmatch(after["expected"]))


def more_than_dates():
    """Yields each change in the newest commit that is not allowed in an update of the dates."""
    for file in git("diff", "--name-only", "--no-renames", "HEAD^", "HEAD").splitlines():
        if file != str(ROADMAP):
            yield f"{file}: an update of the dates may change only {ROADMAP}."
    old, new = (git("show", f"{commit}:{ROADMAP}").split("\n") for commit in ("HEAD^", "HEAD"))
    if len(old) != len(new):
        yield f"{ROADMAP}: an update of the dates may not add or remove a line."
        return
    for number, (before, after) in enumerate(zip(old, new), 1):
        if before != after and not may_become(before, after):
            yield f"{ROADMAP}:{number}: only the expected date may differ here."


def main():
    roadmap = ROADMAP.read_text(encoding="utf-8")
    problems = list(wrong_dates(roadmap))
    if "--only-dates" in sys.argv or os.environ.get("GITHUB_HEAD_REF", "").startswith("roadmap-dates/"):
        problems += more_than_dates()
    for record in sorted(Path().glob(RECORDS)):
        link = f"architecture/{record.name}"
        is_accepted = "**Status:** Accepted" in record.read_text(encoding="utf-8")
        if is_accepted and f"({link}" not in roadmap:
            problems.append(f"{ROADMAP}: no line links to {link}. Add a line for this record.")

    written = re.findall(r"\*\*INV-(\d+)\.\*\*", REQUIREMENTS.read_text(encoding="utf-8"))
    for number in sorted({int(number) for number in written} - set(requirements_named_in(roadmap))):
        problems.append(f"{ROADMAP}: no line names INV-{number}. Add INV-{number} to the piece that builds it.")

    for problem in problems:
        print(problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
