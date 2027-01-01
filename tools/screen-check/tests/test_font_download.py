"""Tests that the screen checker tries a failed font download again."""

import http.client
import io
import os
import sys
import unittest
from pathlib import Path
from unittest import mock
from urllib.error import URLError

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from screencheck import phone_font


class FontDownload(unittest.TestCase):
    def setUp(self):
        phone_font.font_or_error.cache_clear()
        self.addCleanup(phone_font.font_or_error.cache_clear)
        self.sleep = self.enterContext(mock.patch.object(phone_font.time, "sleep"))

    def answers(self, *answers):
        return mock.patch.object(phone_font.urllib.request, "urlopen", side_effect=answers)

    def test_a_download_works_after_three_failed_tries(self):
        busy, cut_off = URLError("busy"), http.client.IncompleteRead(b"half")
        with self.answers(busy, cut_off, busy, io.BytesIO(b"font")):
            self.assertEqual(phone_font.download(), b"font")
        self.assertEqual([call.args[0] for call in self.sleep.call_args_list], [10, 30, 60])

    def test_the_fourth_failure_is_reported(self):
        with self.answers(*[URLError("busy")] * 4), self.assertRaises(URLError):
            phone_font.download()

    def test_every_page_reports_the_missing_font_but_only_the_first_one_waits(self):
        run, target = mock.Mock(), mock.Mock()
        cut_off = http.client.IncompleteRead(b"half")
        with self.answers(*[cut_off] * 4), mock.patch.dict(os.environ, XDG_CACHE_HOME="/no/such/folder"):
            phone_font.check_phone_font(run, target, [], "plain")
            phone_font.check_phone_font(run, target, [], "plain")
        report = mock.call(mock.ANY, "tool-error", f"no Roboto font: {cut_off}")
        self.assertEqual(run.report.add.call_args_list, [report, report])
        self.assertEqual(self.sleep.call_count, 3)


if __name__ == "__main__":
    unittest.main()
