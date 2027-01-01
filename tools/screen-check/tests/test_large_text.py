"""These tests make the text large on a phone, and move the keyboard focus through a page that has bars.

    python -m unittest discover tools/screen-check/tests

The tests start a browser. Install the tool's requirements first. The page in these tests has bars and scripts of its own.
"""

import unittest

from run_tool import of_check, run_tool

# With text at 200%, each bar is 128 px high. If the phone is held sideways, 134 px are left between the bars.
PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title><style>
body {margin: 0; font: 1rem sans-serif}
.bar {position: sticky; z-index: 1; height: 4rem; background: #ddd}
#top {top: 0}
#bottom {bottom: 0}
main button {display: block; height: %s; margin: 3rem 0}
</style></head><body><div class="bar" id="top">Top</div><main><h1>T</h1>
%s</main><div class="bar" id="bottom">Bottom</div><script>%s</script></body></html>"""
BUTTONS = "".join(f'<button data-control="b{number}">Button {number}</button>\n' for number in range(8))
# Each time a control gets the focus, this script moves the control into the space between the bars. The padding is in
# px. If a padding is in rem and the text size changes, WebKit (https://webkit.org/) keeps using the old size.
KEEP_IN_SIGHT = """
document.documentElement.style.scrollPadding = '130px 0';
addEventListener('focusin', (move) => move.target.scrollIntoView({block: 'nearest'}));
"""
SHOW_THE_START = KEEP_IN_SIGHT.replace("nearest", "start")
# Each time a control gets the focus, this script scrolls until the bottom bar covers the lowest 32 px of the control.
A_THIRD_UNDER_THE_BAR = """
addEventListener('focusin', (move) => {
  const bar = document.getElementById('bottom').getBoundingClientRect();
  scrollBy(0, move.target.getBoundingClientRect().bottom - bar.top - 32);
});
"""
OPTIONS = ("--widths", "1280", "--themes", "light", "--looks", "a", "--checks", "focus-not-obscured", "--jobs", "1")


def problems(height, script, content=BUTTONS):
    """Runs the check on a page with two bars. Returns the lines about hidden controls. `height` is for each button."""
    return of_check(run_tool(PAGE % (height, content, script), *OPTIONS), "focus-not-obscured")


class LargeText(unittest.TestCase):
    def test_controls_that_stay_between_the_bars_pass(self):
        self.assertEqual(problems("3rem", KEEP_IN_SIGHT), [])

    def test_a_control_partly_under_a_bar_is_flagged(self):
        found = problems("3rem", A_THIRD_UNDER_THE_BAR)
        self.assertTrue(any("844x390" in line and "is 96 px tall, but only" in line for line in found), found)

    def test_a_control_that_is_taller_than_the_space_between_the_bars_passes(self):
        self.assertEqual(problems("6rem", SHOW_THE_START), [])

    def test_a_control_whose_middle_is_under_a_bar_passes_if_it_fills_the_space(self):
        # The control starts 16 px below the top bar and ends below the window,
        # so the bottom bar is over its middle.
        self.assertEqual(problems("10rem", SHOW_THE_START.replace("130px", "144px")), [])

    def test_a_control_whose_middle_is_under_a_bar_is_flagged_if_it_leaves_space_empty(self):
        # The control starts 52 px below the top bar, so it fills only about
        # 80 px of the 134 px between the bars.
        found = problems("10rem", SHOW_THE_START.replace("130px", "180px"))
        self.assertTrue(any("is 320 px tall, but only" in line for line in found), found)

    def test_a_control_that_is_a_few_pixels_tall_and_under_a_bar_is_flagged(self):
        line = '<div role="button" tabindex="0" aria-label="Line" style="height: 3px; margin: 9rem 0"></div>'
        found = problems("3rem", A_THIRD_UNDER_THE_BAR, line * 4)
        self.assertTrue(any("844x390" in line and "Line" in line for line in found), found)

    def test_a_control_under_a_bar_at_the_side_is_flagged(self):
        side = '<div style="position: fixed; inset: 0 auto 0 0; width: 300px; z-index: 1">Side</div>'
        fields = '<input aria-label="Road" style="display: block; width: 200px; height: 3rem; margin: 3rem 0">' * 8
        found = problems("3rem", KEEP_IN_SIGHT, side + fields)
        self.assertTrue(any("844x390" in line and "Road" in line for line in found), found)

    def test_a_tall_control_with_room_for_its_outline_passes(self):
        # With a padding of 144 px, 16 px stay free below the top bar.
        self.assertEqual(problems("6rem", SHOW_THE_START.replace("130px", "144px")), [])

    def test_a_tall_control_with_its_name_under_the_top_bar_is_flagged(self):
        show_the_end = KEEP_IN_SIGHT.replace("block: 'nearest'", "block: 'end'")
        found = problems("6rem", show_the_end)
        self.assertTrue(any("the top of the focused control" in line for line in found), found)

    def test_a_control_that_is_drawn_over_a_bar_while_it_has_the_focus_is_flagged(self):
        # The bars have a z-index of 1, and they come before or after the
        # buttons in the page.
        style = "<style>button:focus-visible {position: relative; z-index: %s} #top {top: 0}</style>"
        bar_control = '<button data-control="more" style="position: fixed; top: 0; z-index: 1; margin: 0">More</button>'
        found = problems("3rem", KEEP_IN_SIGHT, style % 2 + bar_control + BUTTONS)
        self.assertTrue(any('"Button 0" covers' in line for line in found), found)
        self.assertEqual(problems("3rem", KEEP_IN_SIGHT, style % 0 + bar_control + BUTTONS), [])
        beside_the_page = bar_control.replace("top: 0;", "top: 50%; right: 0;")
        self.assertEqual(problems("3rem", KEEP_IN_SIGHT, style % 0 + beside_the_page + BUTTONS), [])

    def test_a_control_that_a_bar_covers_after_the_page_scrolls_to_it_is_flagged(self):
        only_the_focus = KEEP_IN_SIGHT.replace("'130px 0';", "'0';").replace(
            "move.target.scrollIntoView({block: 'nearest'})",
            "scrollBy(0, move.target.getBoundingClientRect().top - 130)",
        )
        found = problems("3rem", only_the_focus)
        message = 'the top of button "Button 0" is not in sight between the bars after the page scrolled to it'
        self.assertTrue(any(message in line for line in found), found)

    def test_one_view_with_many_hidden_controls_is_one_line_for_each_size(self):
        lines = problems("3rem", A_THIRD_UNDER_THE_BAR)
        found = [line for line in lines if "text at 200%" in line]
        self.assertTrue(all("more like this" in line for line in found), found)
        self.assertEqual(len(found), 2)

    def test_a_control_that_its_own_scrolling_box_cuts_off_passes(self):
        box = f'<div style="height: 3.5rem; overflow: auto">{BUTTONS}</div>'
        self.assertEqual(problems("5rem", KEEP_IN_SIGHT, box), [])

    def test_the_active_choice_of_a_list_is_checked(self):
        choices = """<ul role="listbox" id="l" aria-label="L" style="margin: 0; padding: 0">
          <li id="c" role="option" style="height: 3rem">A</li></ul>"""
        field = """<input role="combobox" aria-label="F" aria-expanded="true" aria-controls="l"
          aria-activedescendant="c" data-control="field">"""
        space = "<div style='height: 60rem'></div>"
        script = A_THIRD_UNDER_THE_BAR.replace("move.target", "document.getElementById('c')")
        content = space + field + choices + space
        found = problems("3rem", script, content)
        self.assertTrue(any("covers part of the open list" in line and "200%" in line for line in found), found)

    def test_a_list_that_a_script_brings_to_the_front_is_flagged_if_it_covers_a_bar(self):
        # A script can move the focus to a list with a `tabindex` of -1, but the
        # Tab key skips such a list.
        front = "<style>[role=table]:focus-visible {position: relative; z-index: 1}</style>"
        cars = '<div role="table" tabindex="-1" aria-label="Cars" style="height: 100rem">Cars</div>'
        page = PAGE.replace("Top</div>", "<button>Settings</button></div>")
        found = of_check(run_tool(page % ("3rem", front + cars, ""), *OPTIONS), "focus-not-obscured")
        self.assertTrue(any("covers #top" in line for line in found), found)
        kept = f'<div style="isolation: isolate">{front}{cars}</div>'
        found = of_check(run_tool(page % ("3rem", kept, ""), *OPTIONS), "focus-not-obscured")
        self.assertEqual([line for line in found if "covers #top" in line], [])

    def test_a_part_of_the_page_that_holds_its_own_bar_passes(self):
        head = '<div style="position: sticky; top: 0; z-index: 2"><button>Sort</button></div>'
        part = f'<section tabindex="-1" aria-label="Cars" style="height: 100rem">{head}</section>'
        self.assertEqual([line for line in problems("3rem", "", part) if "#" in line and " covers " in line], [])


if __name__ == "__main__":
    unittest.main()
