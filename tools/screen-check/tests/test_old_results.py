"""These tests check the contrast of a list that shows old results while the page waits for new ones.

    python -m unittest discover tools/screen-check/tests

The tests start a browser. Install the tool's requirements first.
"""

import unittest

from run_tool import QUICK_RUN, of_check, run_tool

PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title><style>
body {background: #fff; color: #000} %s</style></head>
<body><main><h1>Cars</h1><ul %s><li>Santa Fe 1234</li></ul></main></body></html>"""
MARK = 'data-stale="false"'
FAINT = '[data-stale="true"] li {color: #bbb}'
OVER_A_PICTURE = "li {background: linear-gradient(#fff, #eee)} "


class OldResults(unittest.TestCase):
    def reported(self, css, mark=MARK, check="axe"):
        lines = run_tool(PAGE % (css, mark), *QUICK_RUN, "--widths", "412", "--looks", "a", "--checks", check)
        return [line for line in lines if "old results" in line]

    def test_faint_old_rows_are_reported(self):
        found = self.reported(FAINT)
        self.assertEqual(len(found), 1, found)
        self.assertIn("color-contrast", found[0])

    def test_faint_old_rows_over_a_picture_are_reported(self):
        found = of_check(self.reported(OVER_A_PICTURE + FAINT, check="axe,pixel-contrast"), "pixel-contrast")
        self.assertEqual(len(found), 1, found)

    def test_old_rows_that_are_easy_to_read_pass(self):
        self.assertEqual(self.reported('[data-stale="true"] li {color: #555}'), [])

    def test_a_list_without_the_mark_is_not_checked_twice(self):
        self.assertEqual(self.reported("li {color: #bbb}", mark=""), [])

    def test_a_problem_that_new_rows_have_too_is_reported_once(self):
        self.assertEqual(self.reported("li {color: #bbb}"), [])
        over_a_picture = "h1 {color: #bbb; background: linear-gradient(#fff, #eee)}"
        self.assertEqual(self.reported(over_a_picture, check="axe,pixel-contrast"), [])


if __name__ == "__main__":
    unittest.main()
