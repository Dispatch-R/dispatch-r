"""Runs the [focus-not-obscured] check on the choices of each open list.

In an open list, the keyboard focus stays on the list or on a text field. `aria-activedescendant` names the choice
that the Enter key would pick. The code in explore.py presses Tab again and again, and looks only at the control that
has the focus. This check looks at the active choice. It makes the text twice as large as usual. The bars of a page
can then take up much of a phone's window. The check tries a phone held upright and a phone held sideways.
"""

import json

from .explore import wait_until_still
from .report import Place
from .session import each_view, js

SIZES = ("390x844", "844x390")  # a phone held upright, and the same phone held sideways
MOST_OPENED = 10  # On each view, the check opens at most this many lists. Each list takes a few seconds.
# The check presses these keys only in a list with an active choice. In another control, such as a throttle, an arrow
# key could change a value.
KEYS = ("ArrowDown", "ArrowDown", "ArrowDown", "PageDown", "End", "ArrowUp", "PageUp")
NOTE = " (text at 200%)"


def problems_of(page, control):
    """Opens the list of a control, and closes it again. Returns a sentence for each choice that a person cannot see."""
    if not js(page, f"focusControl({json.dumps(control)})"):
        return []
    page.keyboard.press("Enter")
    wait_until_still(page)
    found = problems_in_list(page) if js(page, "hasActiveChoice()") else []
    page.keyboard.press("Escape")
    wait_until_still(page)
    return found


def problems_in_list(page):
    """Moves through the open list, and then leaves it with Tab.

    Returns a sentence for each hidden choice or control.
    """
    found = [js(page, "hiddenFocus()")]
    for key in KEYS:
        if not js(page, "hasActiveChoice()"):
            return found
        page.keyboard.press(key)
        wait_until_still(page)
        found.append(js(page, "hiddenFocus()"))
    page.keyboard.press("Tab")
    wait_until_still(page)
    found.append(js(page, "hiddenFocus()"))
    return found


def sum_up(found):
    """Takes sentences that describe problems. Returns the first sentence and the number of other sentences.

    The problems of one list or one view often have the same cause. The function skips empty strings.
    """
    problems = list(dict.fromkeys(text for text in found if text))
    if not problems:
        return ""
    more = f", and {len(problems) - 1} more like this" if problems[1:] else ""
    return f"{problems[0]}{more}{NOTE}"


def report_list(run, here, control, found):
    """Reports the problems of one list on one line."""
    if problem := sum_up(found):
        run.report.add(here, "focus-not-obscured", f"in the list that {control} opens: {problem}")


def check_open_lists(run, target, views, look):
    """Opens every list on every view, and reports each choice or control that a person cannot see."""
    for size in SIZES:
        with run.browsing(size, "light", look) as ctx:
            start = Place(target.name, size, "light", look)
            for page, here in each_view(run, ctx, target, start, views):
                check_view(run, page, here)


def check_view(run, page, here):
    """Opens the lists on one view."""
    js(page, "doubleRootText()")
    controls = js(page, "popupOpeners()")
    for control in controls[:MOST_OPENED]:
        report_list(run, here, control, problems_of(page, control))
    if left := controls[MOST_OPENED:]:
        run.report.add(
            here, "cut-short", f"opened {MOST_OPENED} lists with text at 200%. Not opened: {', '.join(left)}"
        )
