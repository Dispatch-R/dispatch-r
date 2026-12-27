#!/usr/bin/env python3
"""Tests scripts/check-page-size.py on made-up pages.

python3 scripts/tests/test-check-page-size.py

"""

import hashlib
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-page-size.py"


class PageSize(unittest.TestCase):
    def run_on(self, main_bytes, new_bytes):
        """Compares two pages that each have one file. Gzip cannot shrink the hash bytes in the file."""
        with tempfile.TemporaryDirectory() as folder:
            for name, size in (("main", main_bytes), ("new", new_bytes)):
                page = Path(folder) / name / "assets"
                page.mkdir(parents=True)

                if size:
                    (page / "page.wasm").write_bytes(hashlib.shake_128(b"page").digest(size))

            command = [sys.executable, str(SCRIPT), str(Path(folder) / "main"), str(Path(folder) / "new")]
            return subprocess.run(command, capture_output=True, text=True, check=False)

    def test_a_page_that_grows_by_2_percent_passes(self):
        self.assertEqual(self.run_on(100_000, 102_000).returncode, 0)

    def test_a_page_that_grows_by_4_percent_fails(self):
        result = self.run_on(100_000, 104_000)
        self.assertEqual(result.returncode, 1)
        self.assertIn("may grow by 3%", result.stderr)

    def test_a_smaller_page_passes(self):
        self.assertEqual(self.run_on(100_000, 50_000).returncode, 0)

    def test_a_folder_without_a_page_fails(self):
        self.assertEqual(self.run_on(100_000, 0).returncode, 1)


if __name__ == "__main__":
    unittest.main()
