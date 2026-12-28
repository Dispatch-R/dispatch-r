"""Answers the questions in rubric.json about the web page. grade.py prints the answers."""

import json
import os
import re
from collections import defaultdict
from pathlib import Path
from typing import NamedTuple

from . import cli
from .measures import Measured, measure
from .railroad import TOP, CannotGrade
from .report import ALWAYS_REPORTED, Report

FOLDER = Path(__file__).resolve().parent.parent
RUBRIC = FOLDER / "rubric.json"
JOBS = FOLDER / "jobs.json"
ROADMAP = TOP / "docs" / "ROADMAP.md"

MEETS, MISSES = "meets the goal", "misses the goal"
MEASURED = "measured only"
NO_VALUE = "COULD NOT MEASURE"
NOT_BUILT, NOT_MEASURED = "not built", "NOT MEASURED YET"
# The narrowest phone that Dispatch-R supports, and a common one.
PROBLEM_WIDTHS = "320,390"
# In the contrast theme, one faint text can break both contrast rules of axe. Only these words differ between them.
FAINT = re.compile("Elements must meet (minimum|enhanced) color contrast ratio thresholds")


class Answer(NamedTuple):
    """The answer to one question."""

    question: dict
    result: str
    value: object = None
    where: str = ""


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def roadmap_status(piece):
    """Returns the status of a piece in docs/ROADMAP.md, such as "later". `piece` is part of the text of one row."""
    rows = [line for line in ROADMAP.read_text(encoding="utf-8").splitlines() if line.startswith("|") and piece in line]
    if len(rows) != 1:
        raise CannotGrade(f"{len(rows)} rows of docs/ROADMAP.md have {piece!r}. Correct waits_for in rubric.json.")
    return rows[0].strip("| ").rsplit("|", 1)[1].strip()


def is_built(app, question):
    """False if the part of Dispatch-R that a question is about does not exist yet."""
    if "waits_for" in question and roadmap_status(question["waits_for"]) in {"later", "next"}:
        return False
    return "on_page" not in question or app.has(question["on_page"])


def goal(question, app):
    """Returns the goal as ("at_least" or "at_most", number). If the project has no goal for the value, returns `None`."""
    for side in ("at_least", "at_most"):
        if side in question:
            return side, len(app.jobs) if question[side] == "all" else question[side]
    return None


def judge(value, target):
    """Compares a value with the goal. A question without a goal is only measured."""
    if value is None:
        return NO_VALUE
    if target is None:
        return MEASURED
    side, number = target
    met = value >= number if side == "at_least" else value <= number
    return MEETS if met else MISSES


class Problems(NamedTuple):
    """The result of one run of the screen check. `views[check][text]` holds the views that have the problem."""

    views: dict
    unfinished: str  # what the screen check could not do, or "" if it finished


def problems_found(address, questions):
    """Runs the screen check once for all questions that use it."""
    checks = sorted({check for question in questions for check in question.get("checks", [])})
    # A name such as axe:color-contrast stands for one rule of the check axe.
    options = ",".join(sorted({check.split(":")[0] for check in checks}))
    # With one job, the screen check would start Playwright (https://playwright.dev/) in this process, where grade.py has already started it.
    jobs = str(max(2, (os.cpu_count() or 2) // 2))
    args = cli.parse([address, "--simulated", "--widths", PROBLEM_WIDTHS, "--jobs", jobs, "--checks", options])
    report = Report(args.only, args.skip)
    if cli.collect(args, report):
        raise CannotGrade("the screen check could not run")
    views = defaultdict(lambda: defaultdict(set))
    for _page, check, view, text in report.groups():
        views[check][FAINT.sub("has too little contrast", text)].add(view)

    unfinished = sorted(text for check in ALWAYS_REPORTED for text in views[check])
    return Problems(views, "; ".join(unfinished))


def count_problems(question, problems):
    """Counts each problem once, even if several views, widths, or themes have it."""
    if problems.unfinished:
        return Measured(None, "the screen check did not finish: " + problems.unfinished)
    found = defaultdict(set)
    for check in question["checks"]:
        for text, views in problems.views[check].items():
            found[text] |= views

    return Measured(len(found), "; ".join(f"{text} on {', '.join(sorted(found[text]))}" for text in sorted(found)))


def answer(app, question, problems):
    """Answers one question."""
    built = is_built(app, question)
    if not built and "on_page" in question and app.not_reached:
        return Answer(question, NO_VALUE, None, app.missing())  # the part could be on a screen that did not open
    if "measure" in question:
        measured = measure(app, question["measure"])
    elif "checks" in question and built:
        measured = count_problems(question, problems)
    else:
        return Answer(question, NOT_MEASURED if built else NOT_BUILT)

    result = judge(measured.value, goal(question, app)) if built else NOT_BUILT
    return Answer(question, result, *measured)


def answer_all(app, rubric):
    """Answers every question, in the order of rubric.json."""
    problems = problems_found(app.address, rubric["questions"])
    return [answer(app, question, problems) for question in rubric["questions"]]


def unknown_controls(app, rubric):
    """Lists the controls on the screens that are missing from known_controls in rubric.json."""
    return sorted(app.controls() - set(rubric["known_controls"]))


def show_value(question, value):
    if value is None:
        return "-"
    if isinstance(value, bool):
        return "yes" if value else "no"
    return re.sub(r"\.0+$", "", f"{value}") + (f" {question['unit']}" if question.get("unit") else "")


def show_goal(question, app):
    target = goal(question, app)
    if target is None:
        return f"no goal, suggested: {question['suggested']}" if "suggested" in question else "no goal"
    side, number = target
    if isinstance(number, bool):
        return "goal: yes"
    words = {"at_least": "at least", "at_most": "at most"}[side]
    suggested = f", suggested: {question['suggested']}" if "suggested" in question else ""
    return f"goal: {words} {number}{suggested}"


def wants_higher(question):
    """True if a higher value is better for people."""
    return question.get("better") == "higher" or "at_least" in question


def change(question, before, now):
    """Compares a value with the last run. Returns "better" or "worse".

    If the value did not change, or if one of the values is missing, returns "".
    """
    if before is None or now is None or before == now:
        return ""
    return "better" if (now > before) == wants_higher(question) else "worse"
