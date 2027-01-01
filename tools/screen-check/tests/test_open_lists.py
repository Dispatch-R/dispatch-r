"""These tests run the check of open lists on a phone, with text of the usual size and with large text.

    python -m unittest discover tools/screen-check/tests

The tests start a browser. Install the tool's requirements first.
"""

import unittest

from run_tool import of_check, run_tool

# The button opens a list. The arrow keys move the active choice, and the Tab key or Escape closes the list.
PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title><style>
body {margin: 0; font: 1rem sans-serif}
#bar {position: fixed; inset: auto 0 0; height: 4rem; background: #ddd}
#list {height: 6rem; overflow: auto; margin: 0; padding: 0; %s}
li {height: 3rem}
</style></head><body><main><h1>T</h1>
<button data-control="road" aria-haspopup="dialog">Road</button>
<ul id="list" role="listbox" aria-label="Road" tabindex="0" hidden></ul>
<button data-control="next">Next</button></main><div id="bar">Bar</div><script>
const button = document.querySelector('button'), list = document.getElementById('list');
let active = 0;
function show() {
  list.setAttribute('aria-activedescendant', 'c' + active);
  %s
}
for (let n = 0; n < 9; n++) list.insertAdjacentHTML('beforeend', `<li id="c${n}" role="option">Choice ${n}</li>`);
button.onclick = () => { list.hidden = false; list.focus({preventScroll: true}); show(); };
list.onblur = () => { list.hidden = true; };
list.onkeydown = (press) => {
  if (press.key === 'Escape') button.focus();
  if (press.key === 'Tab') return;
  const step = { ArrowDown: 1, ArrowUp: -1 }[press.key] || 0;
  press.preventDefault();
  active = Math.min(8, Math.max(0, active + step));
  show();
};
</script></body></html>"""
# The bar is 128 px high. If the phone is held sideways, the window is 390 px high. These margins let the page scroll
# the whole list above the bar.
ROOM_FOR_THE_BAR = "scroll-margin-bottom: 5rem; margin-bottom: 9rem"


OPTIONS = ("--widths", "1280", "--themes", "light", "--looks", "a", "--checks", "focus-not-obscured", "--jobs", "1")


def problems(css, script):
    """Returns the lines about hidden choices and hidden controls on a page with one list."""
    return of_check(run_tool(PAGE % (css, script), *OPTIONS), "focus-not-obscured")


# The button in the bar opens a list that belongs to the bar. If a link in the
# list gets the focus, the page runs a script. Each test chooses whether that
# script moves the page.
BAR_PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title><style>
body {margin: 0} main {height: 3000px} .bar {position: fixed; inset: auto 0 0; background: #ddd}
</style></head><body><main><h1>T</h1></main><div class="bar">
<button data-control="more" aria-expanded="false" onclick="jobs.hidden = false">More</button>
<div id="jobs" hidden><a href="#a">Shop</a> <a href="#b">Yard</a></div></div>
<script>jobs.addEventListener('focusin', () => {%s});</script></body></html>"""


class ListInABar(unittest.TestCase):
    def problems(self, script):
        return of_check(run_tool(BAR_PAGE % script, *OPTIONS), "focus-not-obscured")

    def test_a_page_that_stays_in_place_passes(self):
        self.assertEqual(self.problems(""), [])

    def test_a_page_that_moves_behind_the_list_is_flagged(self):
        found = self.problems("scrollBy(0, 100)")
        self.assertTrue(any("moved the page behind the list by 100 px" in line for line in found), found)

    def test_a_list_that_only_its_bar_can_close_is_opened_again_with_large_text(self):
        # The list comes before its button. If a person presses Tab on the
        # button, the focus leaves the bar. The button opens and closes the
        # list. If a person presses Escape in the bar, the list closes too.
        bar = """<div class="bar" onkeydown="if (event.key === 'Escape') jobs.hidden = true">
<div id="jobs" hidden tabindex="-1"><a href="#a">Shop</a> <a href="#b">Yard</a></div>
<button data-control="more" aria-expanded="false" onclick="jobs.hidden = !jobs.hidden; jobs.focus()">More</button></div>"""
        start, rest = BAR_PAGE.split('<div class="bar">')
        page = start + bar + rest.split("</div></div>")[1]
        page %= "if (getComputedStyle(document.documentElement).fontSize === '32px') scrollBy(0, 100)"
        found = of_check(run_tool(page, *OPTIONS), "focus-not-obscured")
        self.assertTrue(any("moved the page behind the list" in line and "200%" in line for line in found), found)

    def test_the_emergency_stop_never_gets_the_escape_key(self):
        # Tab moves the focus from the list to the emergency stop, and leaves it
        # there.
        stop = '</div></div><button data-estop onkeydown="console.error(`the stop got ${event.key}`)">Stop</button>'
        hide_the_opener = "document.querySelector('button').style.display = 'none'"
        for script in ("", hide_the_opener):
            with self.subTest(script):
                page = BAR_PAGE.replace("</div></div>", stop) % script
                lines = run_tool(page, *OPTIONS[:-3], "focus-not-obscured,console")
                self.assertEqual([line for line in lines if "the stop got Escape" in line], [])

    def test_a_page_that_moves_when_a_person_leaves_a_list_of_choices_is_flagged(self):
        # The keyboard focus stays on the list. Tab moves it to the link after
        # the list. The list stops the other keys, so that they do not scroll
        # the page.
        plain = '<div id="jobs" hidden><a href="#a">Shop</a> <a href="#b">Yard</a></div>'
        choices = (
            '<div id="jobs" hidden role="listbox" tabindex="0" aria-label="Jobs" aria-activedescendant="shop" '
            "onkeydown=\"return ['Tab', 'Escape'].includes(event.key)\">"
            '<div role="option" id="shop">Shop</div></div><a href="#b" id="yard">Yard</a>'
        )
        page = BAR_PAGE.replace(plain, choices).replace("jobs.hidden = false", "jobs.hidden = false; jobs.focus()")
        page = page.replace("jobs.addEventListener", "yard.addEventListener")
        found = of_check(run_tool(page % "scrollBy(0, 100)", *OPTIONS), "focus-not-obscured")
        self.assertTrue(any("moved the page behind the list by 100 px" in line for line in found), found)
        self.assertEqual(of_check(run_tool(page % "", *OPTIONS), "focus-not-obscured"), [])


class OpenLists(unittest.TestCase):
    def test_a_choice_that_stays_in_sight_passes(self):
        script = "list.scrollIntoView({block: 'nearest'}); list.scrollTop = active * list.children[0].offsetHeight;"
        self.assertEqual(problems(ROOM_FOR_THE_BAR, script), [])

    def test_a_choice_under_a_bar_is_flagged(self):
        found = problems("margin-top: 2rem", "list.scrollTop = active * list.children[0].offsetHeight;")
        self.assertTrue(any("#bar covers" in line and "in the list that road opens" in line for line in found), found)

    def test_a_bar_over_another_part_of_the_list_is_flagged(self):
        # The top of the bar is at 262 px. The first row of the list is above the bar. The bar covers the second row.
        found = problems("position: absolute; top: 160px", "list.scrollTop = active * list.children[0].offsetHeight;")
        self.assertTrue(any("#bar covers part of the open list" in line for line in found), found)

    def test_a_page_with_many_lists_says_which_lists_were_not_opened(self):
        button = '<button data-control="more-%d" aria-haspopup="dialog">More</button>'
        page = PAGE.replace("<h1>T</h1>", "<h1>T</h1>" + "".join(button % number for number in range(10)))
        found = of_check(run_tool(page % ("", ""), *OPTIONS), "cut-short")
        self.assertTrue(any("did not open these lists: road" in line for line in found), found)

    def test_a_choice_that_the_list_does_not_scroll_to_is_flagged(self):
        found = problems(ROOM_FOR_THE_BAR, "list.scrollIntoView({block: 'nearest'});")
        self.assertTrue(any("is out of sight" in line for line in found), found)

    def test_one_list_with_many_hidden_choices_is_one_line(self):
        found = problems("margin-top: 2rem", "list.scrollTop = active * list.children[0].offsetHeight;")
        self.assertTrue(all("more like this" in line for line in found), found)
        self.assertEqual(len(found), 1)

    def test_the_tool_waits_before_it_opens_a_list(self):
        # The page logs an error if the tool presses Enter less than 30 ms after
        # the focus. The page ignores the Tab key, because another check presses
        # Tab without a wait.
        watch = """let focused;
        button.onfocus = () => { focused = performance.now(); };
        button.onkeydown = (press) => {
          if (press.key === 'Enter' && performance.now() - focused < 30) console.error('opened too soon');
        };
        </script>"""
        page = (PAGE % ("", "")).replace("</script>", watch)
        found = of_check(run_tool(page, *OPTIONS[:-3], "focus-not-obscured,console"), "console")
        self.assertEqual(found, [])

    def test_a_control_under_a_bar_after_the_list_closes_is_flagged(self):
        css = f"{ROOM_FOR_THE_BAR}}} [data-control=next] {{position: absolute; top: 300px"
        found = problems(
            css, "list.scrollIntoView({block: 'nearest'}); list.scrollTop = active * list.children[0].offsetHeight;"
        )
        self.assertTrue(any("the focused control" in line for line in found), found)


if __name__ == "__main__":
    unittest.main()
