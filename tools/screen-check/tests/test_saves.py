"""These tests run the [refused-save] check on a form with a mistake.

    python -m unittest discover tools/screen-check/tests

The tests start a browser. Install the tool's requirements first.
"""

import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from run_tool import of_check, run_tool

# The form refuses each save, and writes a list of errors above the field.
PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title></head><body><main><h1>T</h1>
<form novalidate><div id="errors" role="status" data-announce></div><p id="calls" role="status" data-announce></p><label>Road <input id="road"></label>
<div style="height: 3000px"></div><button data-control="save" data-submits>Save</button></form></main><script>
document.querySelector('form').onsubmit = (event) => {
  event.preventDefault();
  errors.innerHTML = '<ul tabindex="-1"><li><a href="#road" data-control="to-road">Enter the road.</a></li></ul>';
  road.setAttribute('aria-invalid', 'true');
  const list = errors.firstChild;
  list.focus({preventScroll: true});
  list.scrollIntoView();
};
</script></body></html>"""


class SlowAnswer(BaseHTTPRequestHandler):
    """Sends the page after the check has already begun to look at the result of the press."""

    def do_GET(self):
        time.sleep(0.6)
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.end_headers()
        self.wfile.write(PAGE.encode())

    def log_message(self, *_args):
        """Keeps the test server from printing a line for each request."""


def problems(*change):
    """Makes one change to the HTML of the page, runs the check on the result, and returns the problems."""
    page = PAGE.replace(*change) if change else PAGE
    options = ("--widths", "412", "--deep-widths", "412", "--themes", "light", "--looks", "a", "--simulated")
    return of_check(run_tool(page, *options, "--checks", "refused-save"), "refused-save")


class RefusedSave(unittest.TestCase):
    def assert_flagged(self, words, *change):
        self.assertIn(change[0], PAGE)
        found = problems(*change)
        self.assertTrue([line for line in found if words in line], found)

    def test_a_form_that_shows_its_errors_passes(self):
        self.assertEqual(problems(), [])

    def test_a_form_that_saves_passes(self):
        self.assertEqual(problems("event.preventDefault();", "event.preventDefault(); return;"), [])

    def test_a_list_that_is_no_list_of_errors_passes(self):
        # In each page, the form saves. The first page adds a line to a list of radio calls. The second page shows a list
        # that was there before. The third page adds a line to a list of moves.
        saves = "event.preventDefault(); return;"
        log = PAGE.replace('role="status"', 'role="log"').replace("list.focus({preventScroll: true});", "")
        log = log.replace("road.setAttribute('aria-invalid', 'true');", "")
        before = PAGE.replace("data-announce></div>", "data-announce><ul><li>Two cars wait.</li></ul></div>")
        before = before.replace("event.preventDefault();", saves)
        moves = PAGE.replace(
            "event.preventDefault();", "event.preventDefault(); errors.innerHTML = '<ul><li>Moved</li></ul>'; return;"
        )
        # These two lists of moves have a link, but the link leads to no field.
        view = moves.replace("Moved</li>", '<a href="#yard">See the yard</a></li>')
        car = moves.replace("Moved</li>", '<a href="#save-row">See the car</a></li>').replace(
            "<button", '<p id="save-row"><button'
        )
        for page in (log, before, moves, view, car):
            with self.subTest(page):
                self.assertEqual(problems(PAGE, page), [])

    def test_a_wrong_field_without_a_list_of_errors_is_flagged(self):
        in_log = PAGE.replace('role="status"', 'role="log"')
        old_list = PAGE.replace("data-announce></div>", "data-announce><ul><li>Two cars wait.</li></ul></div>")
        old_list = old_list.replace("errors.innerHTML =", "const unused =")
        for page in (in_log, old_list):
            with self.subTest(page):
                self.assert_flagged("no list of errors shows", PAGE, page)

    def test_a_list_below_the_form_is_flagged(self):
        self.assert_flagged("is not above the form", "const list =", "event.target.append(errors); const list =")

    def test_a_list_between_two_fields_is_flagged(self):
        self.assert_flagged("is not above the form", "<form novalidate>", "<form novalidate><label>Car <input></label>")

    def test_a_wrong_field_of_another_form_does_not_count(self):
        # The form saves, and a field above it was marked as wrong before.
        page = PAGE.replace("<form", '<input aria-label="Find" aria-invalid="true"><form')
        self.assertEqual(problems(PAGE, page.replace("event.preventDefault();", "event.preventDefault(); return;")), [])

    def test_a_list_without_a_link_to_the_field_is_flagged(self):
        self.assert_flagged("has no link to", 'href="#road"', 'href="#save"')
        whole_form = PAGE.replace("<form", '<form id="form"').replace('href="#road"', 'href="#form"')
        self.assert_flagged("has no link to", PAGE, whole_form)

    def test_a_page_that_loads_again_is_flagged(self):
        self.assert_flagged("loaded the page again", "event.preventDefault();", "return;")

    def test_a_page_that_takes_long_to_load_again_is_flagged(self):
        with ThreadingHTTPServer(("127.0.0.1", 0), SlowAnswer) as server:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            address = f"http://127.0.0.1:{server.server_port}/"
            self.assert_flagged(
                "loaded the page again", "event.preventDefault();", f"location = '{address}'; return false;"
            )
            server.shutdown()

    def test_a_focus_that_stays_on_the_button_is_flagged(self):
        self.assert_flagged("the focus is not on the list", "list.focus({preventScroll: true});", "")

    def test_a_list_out_of_view_is_flagged(self):
        self.assert_flagged("is not in view", "list.scrollIntoView();", "")

    def test_a_second_save_that_changes_nothing_is_flagged(self):
        once = "if (!errors.firstChild) errors.innerHTML ="
        self.assert_flagged("the second press of save, the list of errors did not change", "errors.innerHTML =", once)

    def test_a_change_in_another_part_does_not_count(self):
        once = "calls.textContent += '.'; if (!errors.firstChild) errors.innerHTML ="
        self.assert_flagged("the second press of save, the list of errors did not change", "errors.innerHTML =", once)


if __name__ == "__main__":
    unittest.main()
