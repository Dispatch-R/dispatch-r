"""These tests run a check on an open list, with large text on a phone.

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


class OpenLists(unittest.TestCase):
    def test_a_choice_that_stays_in_sight_passes(self):
        script = "list.scrollIntoView({block: 'nearest'}); list.scrollTop = active * 96;"
        self.assertEqual(problems(ROOM_FOR_THE_BAR, script), [])

    def test_a_choice_under_a_bar_is_flagged(self):
        found = problems("margin-top: 2rem", "list.scrollTop = active * 96;")
        self.assertTrue(any("#bar covers" in line and "in the list that road opens" in line for line in found), found)

    def test_a_bar_over_another_part_of_the_list_is_flagged(self):
        # The top of the bar is at 262 px. The first row of the list is above the bar. The bar covers the second row.
        found = problems("position: absolute; top: 180px", "list.scrollTop = active * 96;")
        self.assertTrue(any("#bar covers part of the open list" in line for line in found), found)

    def test_a_page_with_many_lists_says_which_lists_were_not_opened(self):
        button = '<button data-control="more-%d" aria-haspopup="dialog">More</button>'
        page = PAGE.replace("<h1>T</h1>", "<h1>T</h1>" + "".join(button % number for number in range(10)))
        found = of_check(run_tool(page % ("", ""), *OPTIONS), "cut-short")
        self.assertTrue(any("Not opened: road" in line for line in found), found)

    def test_a_choice_that_the_list_does_not_scroll_to_is_flagged(self):
        found = problems(ROOM_FOR_THE_BAR, "list.scrollIntoView({block: 'nearest'});")
        self.assertTrue(any("is out of sight" in line for line in found), found)

    def test_one_list_with_many_hidden_choices_is_one_line(self):
        found = problems("margin-top: 2rem", "list.scrollTop = active * 96;")
        self.assertTrue(all("more like this" in line for line in found), found)
        self.assertEqual(len(found), 1)

    def test_a_control_under_a_bar_after_the_list_closes_is_flagged(self):
        css = f"{ROOM_FOR_THE_BAR}}} [data-control=next] {{position: absolute; top: 300px"
        found = problems(css, "list.scrollIntoView({block: 'nearest'}); list.scrollTop = active * 96;")
        self.assertTrue(any("the focused control" in line for line in found), found)


if __name__ == "__main__":
    unittest.main()
