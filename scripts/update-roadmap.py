#!/usr/bin/env python3
"""Writes new expected dates into docs/ROADMAP.md.

The workflow .github/workflows/update-roadmap.yml starts this script. The script
reads the dates as JSON from standard input. Each key is the beginning of one row
in the roadmap:

    echo '{"Speed matching": "March 2027"}' | python3 scripts/update-roadmap.py

A row that the JSON leaves out keeps its date. If the status of a row is "done",
the expected date becomes "ready". The script also writes the day of the update
into the page. With --dry-run, it prints the new page and changes nothing.

Nobody reads the dates before they reach the main branch. For that
reason, scripts/check-roadmap.py refuses an expected date with any words that the
roadmap does not explain. Each key must match exactly one row. Otherwise this
script exits with status 1 and leaves the page as it was.

Similar tools: git-cliff (https://git-cliff.org/) writes a page about the work
that is already finished. It reads the commits. This script is for work that is
still to come. Such work has no commits.
"""

import argparse
import datetime
import importlib.util
import json
import sys
from pathlib import Path

FILE = Path(__file__).with_name("check-roadmap.py")
SPEC = importlib.util.spec_from_file_location("check_roadmap", FILE)
check_roadmap = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(check_roadmap)


def updated(text, dates, today):
    lines = text.split("\n")
    rows = dict(check_roadmap.rows_in(text))
    found = {}
    for beginning in dates:
        numbers = [number for number, row in rows.items() if row["piece"].startswith(beginning)]
        if len(numbers) != 1:
            raise ValueError(
                f'{len(numbers)} rows of the roadmap begin with "{beginning}". The key must match exactly one row.'
            )
        found[numbers[0]] = dates[beginning]

    for number, row in rows.items():
        expected = "ready" if row["status"] == "done" else found.get(number, row["expected"])
        lines[number - 1] = f"| {row['piece']} | {expected} | {row['status']} |"

    day = f"A program last updated the expected dates on {today:%B} {today.day}, {today.year}."
    return check_roadmap.UPDATED.sub(day, "\n".join(lines))


def main():
    parser = argparse.ArgumentParser(description="Writes new expected dates into docs/ROADMAP.md.")
    parser.add_argument("--dry-run", action="store_true", help="print the new page and change nothing")
    arguments = parser.parse_args()
    roadmap = check_roadmap.ROADMAP
    try:
        text = updated(roadmap.read_text(encoding="utf-8"), json.load(sys.stdin), datetime.date.today())
    except ValueError as error:
        print(error)
        return 1
    problems = list(check_roadmap.wrong_dates(text))
    if problems:
        print("\n".join(problems))
        return 1
    if arguments.dry_run:
        print(text, end="")
    else:
        roadmap.write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
