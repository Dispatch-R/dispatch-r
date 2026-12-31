#!/usr/bin/env python3
"""Tests scripts/check-temporary-wording.py: pre-commit run temporary-wording-tests --all-files"""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-temporary-wording.py"
LIST = "scripts/temporary-wording.toml"
PAGE = "docs/yard.md"
SENTENCE = "Until sign-in is built, anyone can see the list."
BY_ROADMAP = 'roadmap = "Sign-in, and roles"'
BY_PATH = 'path = "crates/*-sign-in"'
BY_GONE = 'gone = { file = "yard.yml", words = "TODO: turn the lights on" }'

# During a commit, git sets variables that lead to the real repository. The test
# drops them. It then cannot change that repository.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}


def entry(end, words=SENTENCE, file=PAGE):
    return f'[[part]]\nname = "sign-in"\n{end}\nsentences = [{{ file = "{file}", words = "{words}" }}]\n'


def out_of_date(words):
    return f'{PAGE}: The part "sign-in" is built, so "{words}" is out of date. Rewrite or remove that sentence.'


class CheckTemporaryWording(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        subprocess.run(["git", "init", "--quiet", str(self.root)], env=ENVIRONMENT, check=True)
        self.write("docs/ROADMAP.md", "| Piece | Status |\n|---|---|\n| Sign-in, and roles | in progress |\n")
        self.write("yard.yml", "# TODO: turn the\n# lights on again.\n")

    def write(self, name, text):
        file = self.root / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")

    def findings(self, text, listed="", name=PAGE):
        self.write(name, text)
        self.write(LIST, listed)
        subprocess.run(["git", "add", "--all"], cwd=self.root, env=ENVIRONMENT, check=True)
        command = [sys.executable, str(SCRIPT)]
        result = subprocess.run(command, cwd=self.root, env=ENVIRONMENT, capture_output=True, text=True, check=False)
        found = result.stdout.splitlines()
        self.assertEqual(result.returncode, 1 if found else 0, result.stderr)
        self.assertEqual(LIST in result.stderr, bool(found))
        return found

    def test_a_temporary_sentence_that_is_not_listed_is_reported(self):
        for sentence in (
            SENTENCE,
            "The names repeat until the new list has been designed.",
            "The names repeat until the train list is built.",
            "Dispatch-R has no sign-in yet.",
            "For now, everyone has the same buttons.",
        ):
            with self.subTest(sentence):
                self.assertEqual(self.findings(f"# Yard\n\n{sentence}\n"), [f"{PAGE}:3: {sentence}"])

    def test_a_sentence_about_the_running_program_passes(self):
        for sentence in (
            "The train waits until the block is clear.",
            "The check waits until a screen is built.",
            "The train is waiting until the path is built.",
            "The route stays locked until the warrant is released.",
            "Dispatch-R keeps the old file until the new one has been written.",
            "The button stays off until a car is added.",
            "The switch list stays empty until the train is built.",
            "Nobody can print the switch lists until all trains have been built.",
            "This car has no label code yet.",
            "Until someone takes the area, that signal works by itself.",
            "    for now in changes:",
        ):
            with self.subTest(sentence):
                self.assertEqual(self.findings(f"{sentence}\n"), [])

    def test_the_report_names_the_line_of_a_sentence_in_a_comment(self):
        code = "/// Lists the cars. Until\n/// sign-in is built, anyone can ask.\nfn list() {}\n"
        expected = "crates/yard.rs:1: Until sign-in is built, anyone can ask."
        self.assertEqual(self.findings(code, name="crates/yard.rs"), [expected])

    def test_the_report_names_the_line_of_a_later_sentence(self):
        text = f"The yard is full.\nThe train waits. For now,\nthe switch is locked. The yard is full.\n{SENTENCE}\n"
        expected = [f"{PAGE}:2: For now, the switch is locked.", f"{PAGE}:4: {SENTENCE}"]
        self.assertEqual(self.findings(text), expected)

    def test_a_repeated_sentence_is_reported_on_both_lines(self):
        text = f"{SENTENCE}\n{SENTENCE}\n"
        self.assertEqual(self.findings(text), [f"{PAGE}:1: {SENTENCE}", f"{PAGE}:2: {SENTENCE}"])

    def test_each_list_item_is_read_by_itself(self):
        text = "- The yard is full.\n- For now, trains wait\n- The switch is locked\n"
        self.assertEqual(self.findings(text), [f"{PAGE}:2: For now, trains wait"])

    def test_a_folder_without_git_is_an_error(self):
        self.write(LIST, "")
        shutil.rmtree(self.root / ".git")
        command = [sys.executable, str(SCRIPT)]
        result = subprocess.run(command, cwd=self.root, env=ENVIRONMENT, capture_output=True, check=False)
        self.assertNotEqual(result.returncode, 0)

    def test_a_todo_is_skipped(self):
        self.assertEqual(self.findings(f"// TODO: check the sender. {SENTENCE}\n", name="crates/yard.rs"), [])

    def test_a_todo_hides_nothing_in_the_next_comment(self):
        code = "// TODO: check the sender.\nfn list() {}\n// For now, anyone can ask.\n"
        self.assertEqual(len(self.findings(code, name="crates/yard.rs")), 1)

    def test_a_listed_sentence_passes_until_its_part_is_built(self):
        for end in (BY_ROADMAP, BY_PATH, BY_GONE):
            with self.subTest(end):
                self.assertEqual(self.findings(f"{SENTENCE}\n", entry(end)), [])

    def test_a_listed_sentence_is_reported_once_the_roadmap_line_is_done(self):
        self.write("docs/ROADMAP.md", "| Sign-in, and roles | done |\n")
        self.assertEqual(self.findings(f"{SENTENCE}\n", entry(BY_ROADMAP)), [out_of_date(SENTENCE)])

    def test_a_listed_sentence_is_reported_once_the_path_exists(self):
        self.write("crates/yard-sign-in/Cargo.toml", "")
        self.assertEqual(self.findings(f"{SENTENCE}\n", entry(BY_PATH)), [out_of_date(SENTENCE)])

    def test_a_listed_sentence_is_reported_once_the_words_are_gone(self):
        self.write("yard.yml", "# The lights are on.\n")
        self.assertEqual(self.findings(f"{SENTENCE}\n", entry(BY_GONE)), [out_of_date(SENTENCE)])

    def test_a_listed_sentence_can_use_other_words(self):
        self.write("docs/ROADMAP.md", "| Sign-in, and roles | done |\n")
        words = "Anyone can back up the layout."
        self.assertEqual(self.findings(f"{words}\n", entry(BY_ROADMAP, words)), [out_of_date(words)])

    def test_an_entry_for_another_file_does_not_count(self):
        self.write("docs/shop.md", f"{SENTENCE}\n")
        found = self.findings(f"{SENTENCE}\n", entry(BY_ROADMAP, file="docs/shop.md"))
        self.assertEqual(found, [f"{PAGE}:1: {SENTENCE}"])

    def test_an_entry_whose_words_are_gone_is_reported(self):
        expected = f'{LIST}: {PAGE} does not have the words "{SENTENCE}". Correct the entry or delete it.'
        self.assertEqual(self.findings("Only members can see the list.\n", entry(BY_ROADMAP)), [expected])

    def test_an_entry_for_a_missing_file_is_reported(self):
        self.assertEqual(len(self.findings("# Yard\n", entry(BY_ROADMAP, file="docs/gone.md"))), 1)

    def test_a_roadmap_line_that_does_not_exist_is_reported(self):
        found = self.findings(f"{SENTENCE}\n", entry('roadmap = "Signing in"'))
        self.assertEqual(len(found), 1)
        self.assertIn("no line that begins with", found[0])

    def test_words_that_run_over_two_lines_are_found(self):
        text = SENTENCE.replace("built, ", "built,\n")
        self.assertEqual(self.findings(f"{text}\n", entry(BY_ROADMAP)), [])


if __name__ == "__main__":
    unittest.main()
