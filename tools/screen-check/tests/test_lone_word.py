"""Fixture tests for [lone-word]: one word alone on the last line of a short text, such as a heading.

    python -m unittest discover tools/screen-check/tests

The tests use a font that gives every character the same width, so the width of
each box is set in characters.
"""

import unittest
from pathlib import Path

from test_phone_checks import problems

FOUR_WORDS = "Find a railroad car"
FRAME_CSS = Path(__file__).parents[3] / "crates/dispatchrr-web-shell/src/frame.css"


def lone(body, width="15.5ch", more=""):
    css = f"h1, h2, h3, button, label, p {{ display: block; font: 16px monospace; inline-size: {width}; {more} }}"
    return problems("lone-word", css, body)


class LoneWord(unittest.TestCase):
    def test_one_word_on_the_last_line_is_flagged(self):
        found = lone(f"<h2>{FOUR_WORDS}</h2>")
        self.assertTrue(any("has only one word" in line for line in found), found)

    def test_a_button_and_a_label_are_flagged_too(self):
        self.assertTrue(lone(f'<button data-control="find">{FOUR_WORDS}</button>', "19ch", "box-sizing: border-box"))
        self.assertTrue(lone(f'<label for="car">{FOUR_WORDS}</label><input id="car">'))

    def test_a_choice_in_an_open_list_is_flagged(self):
        opens = "document.getElementById('list').hidden = false"
        body = (
            f'<button data-control="car" data-opens="#list" onclick="{opens}">Car</button>'
            f'<ul id="list" role="listbox" aria-label="Cars" hidden><li role="option" data-control="a"><p>{FOUR_WORDS}</p></li></ul>'
        )
        self.assertTrue(lone(body))

    def test_a_word_in_an_element_of_its_own_is_flagged(self):
        self.assertTrue(lone("<h2>Find a railroad <em>car</em></h2>"))

    def test_balanced_lines_pass(self):
        self.assertEqual(lone(f"<h2>{FOUR_WORDS}</h2>", more="text-wrap: balance"), [])

    def test_the_frame_of_our_page_balances_each_type_of_text(self):
        # With `text-wrap: auto`, only the rule for short texts can repair the lines.
        ours = "body { text-wrap: auto } main * { display: block; box-sizing: content-box; font: 16px monospace; inline-size: 15.5ch }"
        css = FRAME_CSS.read_text("utf-8") + ours
        tags = ("h1", "h2", "h3", "h4", "h5", "h6", "legend", "label", "button")
        roles = ("heading", "button", "option", "radio", "tab", "menuitem", "menuitemradio", "menuitemcheckbox")
        texts = [f"<{tag}>{FOUR_WORDS}</{tag}>" for tag in tags]
        texts += [f'<div role="{role}">{FOUR_WORDS}</div>' for role in roles]
        self.assertEqual(problems("lone-word", css, "".join(texts)), [])

    def test_a_line_that_the_page_ends_on_purpose_passes(self):
        self.assertEqual(lone("<h2>Find a railroad<br>car</h2>"), [])

    def test_one_line_passes(self):
        self.assertEqual(lone(f"<h2>{FOUR_WORDS}</h2>", "40ch"), [])

    def test_a_paragraph_passes(self):
        self.assertEqual(lone(f"<p>{FOUR_WORDS}</p>"), [])

    def test_two_long_words_pass(self):
        self.assertEqual(lone("<h2>Miscellaneous locomotives</h2>"), [])

    def test_three_words_on_two_lines_pass(self):
        # If three words take two lines, one of the lines always has only one word.
        self.assertEqual(lone("<h2>Find a car</h2>", "7.5ch"), [])

    def test_a_last_word_too_long_to_share_a_line_passes(self):
        self.assertEqual(lone("<h2>Sort all the miscellaneous</h2>"), [])


if __name__ == "__main__":
    unittest.main()
