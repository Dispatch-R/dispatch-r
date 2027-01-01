"""These tests check that a control stays in its place when a person clicks it.

    python -m unittest discover tools/screen-check/tests

The tests start a browser. Install the tool's requirements first.
"""

import unittest

from run_tool import QUICK_RUN, of_check, run_tool

PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title></head><body><main><h1>T</h1>
<input id="road" aria-label="Road"><p id="above" hidden style="height: 200px">Nothing is saved yet.</p>
<button data-control="show" %s onclick="%s">Show</button><p id="below" hidden>Two cars wait.</p></main></body></html>"""


def problems(script, mark="", page=PAGE):
    lines = run_tool(page % (mark, script), *QUICK_RUN, "--widths", "412", "--looks", "a", "--checks", "click-moves")
    return of_check(lines, "click-moves")


class ClickMoves(unittest.TestCase):
    def test_a_button_that_moves_down_is_flagged(self):
        found = problems("above.hidden = false")
        self.assertEqual(len(found), 1, found)

    def test_a_button_that_stays_passes(self):
        self.assertEqual(problems("below.hidden = false"), [])

    def test_a_button_that_goes_away_passes(self):
        self.assertEqual(problems("this.hidden = true; below.hidden = false"), [])

    def test_a_page_that_goes_back_to_the_top_of_a_list_on_purpose_passes(self):
        # A Next button below a long list shows the top of the list.
        rows = '<ul id="cars" tabindex="-1">' + '<li style="height: 60px">Car</li>' * 20 + "</ul>"
        page = PAGE.replace("<button", rows + "<button")
        go = "cars.firstChild.textContent = 'Next car'; cars.focus({preventScroll: true});"
        self.assertEqual(problems(go + " cars.scrollIntoView()", page=page), [])

    def test_a_button_that_moves_down_is_flagged_even_if_the_focus_moves(self):
        found = problems("above.hidden = false; road.focus()")
        self.assertEqual(len(found), 1, found)

    def test_a_button_that_moves_because_the_page_scrolls_is_flagged(self):
        page = PAGE.replace("</main>", '<p style="height: 2000px">Cars</p></main>')
        found = problems("below.hidden = false; window.scrollBy(0, 200)", page=page)
        self.assertEqual(len(found), 1, found)

    def test_a_button_that_saves_a_form_may_move_only_if_the_focus_moves(self):
        # A short page does not scroll. A list of mistakes above the fields
        # moves the button down.
        page = PAGE.replace('<p id="above"', '<p id="above" tabindex="-1"')
        self.assertEqual(problems("above.hidden = false; above.focus()", "data-submits", page), [])
        self.assertEqual(len(problems("above.hidden = false", "data-submits", page)), 1)

    def test_a_link_to_a_place_on_the_page_may_move(self):
        link = PAGE.replace("<button", '<a href="#road"').replace("</button>", "</a>")
        self.assertEqual(problems("above.hidden = false", page=link), [])


if __name__ == "__main__":
    unittest.main()
