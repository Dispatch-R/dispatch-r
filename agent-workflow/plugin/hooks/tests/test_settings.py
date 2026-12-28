"""Tests for settings.py: python3 -m unittest discover agent-workflow/plugin/hooks/tests"""

import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path[:0] = [str(Path(__file__).resolve().parent), str(Path(__file__).resolve().parent.parent)]
import settings
from made_up_project import SETTINGS, MadeUpProject


class Settings(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory()
        self.addCleanup(made.cleanup)
        self.folder = Path(made.name)

    def test_read(self):
        file = self.folder / "settings.toml"
        self.assertEqual(settings.read(file), {})
        file.write_text('[owner]\nname = "Alex"\n')
        self.assertEqual(settings.read(file), {"owner": {"name": "Alex"}})

    def in_project(self, mark, files):
        mounts = self.folder / "mounts"
        with mock.patch.multiple(settings, MARK=mark, FILES=files, MOUNTS=mounts):
            before = settings.in_project()
            mounts.write_text("store:our-project /srv fuse rw 0 0\n")
            after = settings.in_project()
            mounts.unlink()
        return before, after

    def test_the_mark_says_which_computers_belong_to_the_project(self):
        self.assertEqual(self.in_project("our-project", self.folder), (False, True))
        self.assertEqual(self.in_project("another-project", self.folder), (False, False))

    def test_without_a_mark_the_folder_says_it(self):
        self.assertEqual(self.in_project("", self.folder), (True, True))
        self.assertEqual(self.in_project("", self.folder / "none"), (False, False))


class Constants(MadeUpProject):
    def constants(self, settings_text):
        copy = self.copy_of_the_plugin(settings_text)
        names = "str(FILES), MARK, str(CLONES), REPOSITORY, OWNER, OWNER_WORDS, DECIDE, DECISIONS, CHECK_REVIEWERS, in_project()"
        done = self.run_program(
            sys.executable, "-c", f"import sys\nsys.path[0] = {str(copy)!r}\nfrom settings import *\nprint({names})"
        )
        self.assertEqual(done.stderr, "")
        return done.stdout.strip()

    def test_each_setting_arrives(self):
        wanted = (
            "/a",
            "our-project",
            "/a/clones",
            "OWNER/NAME",
            "Alex",
            "words.md",
            "python3 /x/costs.py",
            "decisions",
            True,
            False,
        )
        written = SETTINGS.replace("FOLDER", "/a").replace('mark = ""', 'mark = "our-project"')
        self.assertEqual(self.constants(written), " ".join(map(str, wanted)))

    def test_each_setting_can_be_missing(self):
        self.assertEqual(self.constants(""), "/no/settings  /no/settings      False False")


if __name__ == "__main__":
    unittest.main()
