"""Runs the [focus-not-obscured] check on every control of a view. The check uses large text and a phone's window.

The code in explore.py presses Tab at the usual text size. This check makes the text twice as large. The bars of a page
can then take up more than half of a phone's window, and the control with the focus can end up partly under a bar. If a
person presses Tab, the next control scrolls in from the bottom of the window. If a person presses Shift+Tab, the
control before it scrolls in from the top. The check presses Tab and then Shift+Tab. Then the check scrolls to each
control without moving the focus. At the end, it scrolls each control under the bars while the control has the focus.
The bars have to stay in front.
"""

from .explore import TAB_LIMIT, wait_until_still
from .open_lists import SIZES, sum_up
from .report import Place
from .session import each_view, js


def problems_of(page, key):
    """Presses `key` once for each control on the page. Returns a sentence for each control that a bar covers."""
    found = []
    for _ in range(min(js(page, "focusables().length"), TAB_LIMIT)):
        page.keyboard.press(key)
        wait_until_still(page)
        found.append(js(page, "hiddenFocus()") or js(page, "focusUnderBar()"))
    return found


def check_view(run, page, here):
    """Moves the focus forward and backward through one view, and then scrolls to each control."""
    js(page, "doubleRootText()")
    found = problems_of(page, "Tab") + problems_of(page, "Shift+Tab")
    found += js(page, f"scrolledUnderBar({TAB_LIMIT})") + js(page, f"drawnOverBar({TAB_LIMIT})")
    if problem := sum_up(found):
        run.report.add(here, "focus-not-obscured", problem)


def check_large_text(run, target, views, look):
    """Checks every view. Reports each control that a bar covers while the control has the focus."""
    for size in SIZES:
        with run.browsing(size, "light", look) as ctx:
            start = Place(target.name, size, "light", look)
            for page, here in each_view(run, ctx, target, start, views):
                check_view(run, page, here)
