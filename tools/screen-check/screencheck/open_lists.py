"""Runs the [focus-not-obscured] check on each open list.

In an open list, the keyboard focus stays on the list or on a text field. `aria-activedescendant` names the choice
that the Enter key would pick. The code in explore.py presses Tab again and again, and looks only at the control that
has the focus. This check looks at the active choice. It checks each list with text of the usual size, and again with
text that is twice as large. With large text, the bars of a page can take up much of a phone's window. The check tries
a phone held upright and a phone held sideways.

Some lists belong to a bar and have no active choice. In such a list, the check presses Tab. The page behind the bar
has to stay in place.
"""

import json

from .explore import wait_until_still
from .report import Place
from .session import each_view, js

SIZES = ("390x844", "844x390")  # a phone held upright, and the same phone held sideways
MOST_OPENED = 10  # On each view, the check opens at most this many lists. Each list takes a few seconds.
MOST_TABS = 10  # The check presses Tab at most this many times in a list that belongs to a bar.
# The check presses these keys only in a list with an active choice. In another control, such as a throttle, an arrow
# key could change a value.
KEYS = ("ArrowDown", "ArrowDown", "ArrowDown", "PageDown", "End", "ArrowUp", "PageUp")
NOTE = " (text at 200%)"


def problems_of(page, control):
    """Opens the list of a control, and closes it again.

    Returns a sentence for each choice that a person cannot see, and for a page that moves behind the list.
    """
    if not js(page, f"focusControl({json.dumps(control)})"):
        return []
    # After a control gets the focus, WebKit (https://webkit.org/) scrolls to it
    # a moment later. If the tool opened the list before that, WebKit would
    # scroll to the list instead.
    wait_until_still(page)
    page.keyboard.press("Enter")
    wait_until_still(page)
    was_in_bar = js(page, "scrollIfFocusInBar()") is not None
    found = problems_in_list(page) if js(page, "hasActiveChoice()") else page_moves(page)
    # Some lists in a bar close only if the bar gets the Escape key. If the
    # focus has left the bar, or is on a control that the tool must not press,
    # move it back to the button that opened the list.
    left_bar = was_in_bar and js(page, "scrollIfFocusInBar()") is None
    if left_bar or not js(page, "mayPress(document.activeElement)"):
        js(page, f"focusControl({json.dumps(control)})")
    if js(page, "mayPress(document.activeElement)"):
        page.keyboard.press("Escape")
        wait_until_still(page)
    return found


def press_tab(page):
    """Presses Tab. Returns a sentence if the focus stays in the bars and the page behind them scrolls."""
    before = js(page, "scrollIfFocusInBar()")
    page.keyboard.press("Tab")
    wait_until_still(page)
    now = js(page, "scrollIfFocusInBar()")
    if before is None or now is None or now == before:
        return ""
    return f"a press of Tab moved the page behind the list by {abs(round(now - before))} px"


def page_moves(page):
    """Presses Tab in an open list that belongs to a bar. Stops if the page moves or the focus leaves the bars."""
    for _ in range(MOST_TABS):
        if js(page, "scrollIfFocusInBar()") is None:
            return []
        if problem := press_tab(page):
            return [problem]
    return []


def problems_in_list(page):
    """Moves through the open list, and then leaves it with Tab.

    Returns a sentence for each hidden choice or control, and for a page that moves when a person leaves the list.
    """
    found = [js(page, "hiddenFocus()")]
    for key in KEYS:
        if not js(page, "hasActiveChoice()"):
            return found
        page.keyboard.press(key)
        wait_until_still(page)
        found.append(js(page, "hiddenFocus()"))
    found.append(press_tab(page))
    found.append(js(page, "hiddenFocus()"))
    return found


def sum_up(found, note=NOTE):
    """Takes sentences that describe problems. Returns the first sentence and the number of other sentences.

    The problems of one list or one view often have the same cause. The function skips empty strings.
    """
    problems = list(dict.fromkeys(text for text in found if text))
    if not problems:
        return ""
    more = f", and {len(problems) - 1} more like this" if problems[1:] else ""
    return f"{problems[0]}{more}{note}"


def report_list(run, here, control, problem):
    """Reports the problems of one list on one line."""
    if problem:
        run.report.add(here, "focus-not-obscured", f"in the list that {control} opens: {problem}")


def check_open_lists(run, target, views, look):
    """Opens every list on every view, and reports each choice or control that a person cannot see."""
    for size in SIZES:
        with run.browsing(size, "light", look) as ctx:
            start = Place(target.name, size, "light", look)
            for page, here in each_view(run, ctx, target, start, views):
                check_view(run, page, here)


def check_view(run, page, here):
    """Opens the lists on one view, first with text of the usual size, and then with large text."""
    controls = js(page, "popupOpeners()")
    usual = {control: sum_up(problems_of(page, control), "") for control in controls[:MOST_OPENED]}
    js(page, "doubleRootText()")
    for control, problem in usual.items():
        report_list(run, here, control, problem or sum_up(problems_of(page, control)))
    if left := controls[MOST_OPENED:]:
        names = ", ".join(left)
        problem = f"the check opened only {MOST_OPENED} lists. It did not open these lists: {names}"
        run.report.add(here, "cut-short", problem)
