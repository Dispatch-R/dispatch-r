"""Tests for owner_words.py: python3 -m unittest discover agent-workflow/plugin/hooks/tests"""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import owner_words

FILE = """# Messages

## 2026-12-01 10:00 UTC, one message

> First.

## 2026-12-01 11:00 to 11:30 UTC, a range

> In the range.

- 11:20, about something else

> Its own time.

## 2026-12-01 15:00-15:30 UTC, a short range

> In the short range.

## 2026-12-02 12:00 and 12:05 UTC, two messages

> Both times.

**December 3, a new group:**

## 2026-12-03 about 13:00 UTC, with a later message

At 13:10 UTC, the answer:

> Later.

**December 4, the next group:**

> Not this.

## 2026-12-05 14:00 UTC, a time inside a line

> Hello. The owner added this at 14:44 UTC.

## 2026-12-06, no time
"""


class WordsAt(unittest.TestCase):
    def words(self, date, time):
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder, "words.md")
            file.write_text(FILE)
            return "\n".join(owner_words.words_at(owner_words.entries(file), date, time))

    def assert_found(self, date, time, there, not_there=()):
        words = self.words(date, time)
        for text in there:
            self.assertIn(text, words)
        for text in not_there:
            self.assertNotIn(text, words)

    def test_the_time_of_a_heading(self):
        self.assert_found("2026-12-01", "10:00", ["First."], ["In the range."])

    def test_a_time_in_a_range(self):
        self.assert_found("2026-12-01", "11:15", ["In the range."], ["Its own time."])
        self.assert_found("2026-12-01", "11:30", ["In the range."])
        self.assert_found("2026-12-01", "15:15", ["In the short range."])
        self.assertEqual(self.words("2026-12-01", "14:59"), "")

    def test_a_message_with_its_own_time_wins_over_the_range(self):
        self.assert_found("2026-12-01", "11:20", ["Its own time."], ["In the range."])

    def test_two_times_are_no_range(self):
        self.assert_found("2026-12-02", "12:05", ["Both times."])
        self.assertEqual(self.words("2026-12-02", "12:03"), "")

    def test_a_later_message_ends_where_the_next_group_starts(self):
        self.assert_found("2026-12-03", "13:10", ["Later."], ["Not this."])
        title = (
            '## 2026-12-03 13:10 UTC, a later message in the entry "2026-12-03 about 13:00 UTC, with a later message"'
        )
        self.assertTrue(self.words("2026-12-03", "13:10").startswith(title))

    def test_a_heading_without_words_gives_the_whole_entry(self):
        self.assert_found("2026-12-03", "13:00", ["Later."])

    def test_a_time_inside_a_line(self):
        self.assert_found("2026-12-05", "14:44", ["Hello."])

    def test_an_unknown_time(self):
        self.assertEqual(self.words("2026-12-01", "10:01"), "")
        self.assertEqual(self.words("2026-12-06", "10:00"), "")


if __name__ == "__main__":
    unittest.main()
