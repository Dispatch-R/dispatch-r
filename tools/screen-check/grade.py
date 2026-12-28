#!/usr/bin/env python3
"""Grade: answers the questions in rubric.json about Dispatch-R, and prints one line for each.

    python tools/screen-check/grade.py
    python tools/screen-check/grade.py --save this-week.json --before last-week.json

The questions ask how good Dispatch-R is for the people who use it. The screen check asks whether each screen follows
the rules. First build the server as docs/install.md describes. The program starts its own copy of the server with a
made-up railroad, so no real train can move. If a part of Dispatch-R does not exist yet, the line shows "not built".

The grade is a report for a person to read. If an answer misses its goal, the program still exits with status 0. If the
program cannot run, it exits with status 2.
"""

import argparse
import json
import sys
import traceback
from collections import Counter
from pathlib import Path

try:
    from playwright.sync_api import Error as PlaywrightError
    from playwright.sync_api import sync_playwright
    from screencheck import rubric
    from screencheck.axe import axe_installed
    from screencheck.measures import App
    from screencheck.output import complain, say
    from screencheck.railroad import CannotGrade, made_up_railroad
except ImportError as error:
    sys.stderr.write(f"grade.py could not start ({error}): pip install -r tools/screen-check/requirements.txt\n")
    sys.exit(2)

COULD_NOT_RUN = 2


def show(answers, app, before):
    """Prints each answer, under the heading of its group."""
    group = None
    for question, result, value, where in answers:
        if question["group"] != group:
            group = question["group"]
            say(f"\n{group}")
        change = rubric.change(question, before.get(question["id"], {}).get("value"), value)
        measured = [rubric.show_value(question, value), rubric.show_goal(question, app), where, change]
        parts = [result, *(measured if value is not None else [where])]
        say(f"  {question['question']}\n      " + " | ".join(part for part in parts if part))

    say()
    for result, count in Counter(answer.result for answer in answers).most_common():
        say(f"{count:3} {result}")


def read_older_run(file):
    """Reads the values that an older run wrote with --save."""
    try:
        return json.loads(Path(file).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise CannotGrade(f"cannot read {file}: {error}") from error


def grade(browser_type, options):
    """Starts the server and a browser, and answers every question."""
    questions, jobs = rubric.read(rubric.RUBRIC), rubric.read(rubric.JOBS)
    before = read_older_run(options.before) if options.before else {}
    if options.save and not Path(options.save).parent.is_dir():
        raise CannotGrade(f"the folder of {options.save} does not exist")
    with made_up_railroad(jobs["railroad"]) as address:
        browser = browser_type.launch()
        app = App(browser, address, questions, jobs["jobs"])
        answers = rubric.answer_all(app, questions)
        say("Sizes are for a phone of 390 by 844 px in the light theme, unless the question names more.")
        show(answers, app, before)
        for name in rubric.unknown_controls(app, questions):
            say(f"note: rubric.json does not list the control {name}. Decide if it needs a question or a job.")

        for name, why in app.not_reached.items():
            say(f"note: The screen {name} did not open, so its values are missing: {why}.")

        browser.close()
    if options.save:
        saved = {answer.question["id"]: answer._asdict() for answer in answers}
        Path(options.save).write_text(json.dumps(saved, indent=2) + "\n", encoding="utf-8")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--save", metavar="FILE", help="write the values to this file, for a later --before")
    ap.add_argument("--before", metavar="FILE", help="show what got better or worse since the run that wrote this file")
    options = ap.parse_args()
    if not axe_installed():
        return COULD_NOT_RUN
    with sync_playwright() as playwright:
        try:
            grade(playwright.chromium, options)
        except (CannotGrade, PlaywrightError) as error:
            complain(str(error))
            return COULD_NOT_RUN
        except Exception:  # noqa: BLE001 - a mistake in this tool is not a grade either
            traceback.print_exc()
            return COULD_NOT_RUN
    return 0


if __name__ == "__main__":
    sys.exit(main())
