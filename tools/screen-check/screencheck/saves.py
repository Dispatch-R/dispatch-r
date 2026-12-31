"""Runs the [refused-save] check, which looks at what a page does when it refuses to save a form."""

import json

from .session import click, js

SAVE_WAIT_MS = 300


def check_refused_save(report, place, page, control):
    """Presses a button marked `data-submits` twice, and looks at the list of errors after each press.

    The check leaves every field as it is between the two presses, so the page
    finds the same mistakes and has to announce them again.
    """
    for press in (f"a press of {control}", f"the second press of {control}"):
        point = js(page, f"center({json.dumps(control)})")
        if not point:
            return
        js(page, f"watchAnnouncements({json.dumps(control)})")
        if not click(page, *point):
            return
        page.wait_for_timeout(SAVE_WAIT_MS)
        problems = js(page, f"afterSave({json.dumps(press)})")
        if problems is None:
            report.add(place, "refused-save", f"after {press}, the browser loaded the page again")
            return
        report.add_all(place, [("refused-save", problem) for problem in problems])
