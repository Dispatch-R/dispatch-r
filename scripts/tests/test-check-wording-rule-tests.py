#!/usr/bin/env python3
"""Tests scripts/check-wording-rule-tests.py on small made-up rule folders."""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "check-wording-rule-tests.py"

REPORTS = """- name: reports
  input: bad words
  contains: Ours.Rule
"""
LEAVES = """- name: leaves
  input: good words
  want: ""
  absent: Ours.Rule
"""


# Git sets variables such as GIT_INDEX_FILE while a hook runs. With them, the
# git commands below would write into the real repository.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}


def run(cases, rules=("Rule",), others=(), extra=()):
    """Runs the script in a new repository that holds the rules and the cases."""
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        style = root / ".vale" / "Ours"
        style.mkdir(parents=True)
        for rule in rules:
            (style / f"{rule}.yml").write_text("extends: existence\n", "utf-8")
        (style / "Ours.test.yml").write_text(cases, "utf-8")
        for name, text in others:
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(text, "utf-8")
        subprocess.run(["git", "init", "-q"], cwd=root, env=ENVIRONMENT, check=True)
        subprocess.run(["git", "add", "."], cwd=root, env=ENVIRONMENT, check=True)
        # The files in `extra` stand in for the packages that Vale
        # (https://vale.sh/) installs. Git does not track them.
        for name in extra:
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text("extends: existence\n", "utf-8")
        done = subprocess.run(
            [sys.executable, str(SCRIPT)], check=False, cwd=root, env=ENVIRONMENT, capture_output=True, text=True
        )
    return done.returncode, done.stderr


class WordingRuleTests(unittest.TestCase):
    def test_a_rule_with_both_examples_passes(self):
        self.assertEqual(run(REPORTS + LEAVES), (0, ""))

    def test_a_line_of_want_and_a_list_count(self):
        cases = """- name: reports
  input: bad words
  want: |
    1:1:Ours.Rule:A message.
- name: leaves
  input: good words
  absent: [Ours.Rule, Theirs.Other]
"""
        self.assertEqual(run(cases), (0, ""))

    def test_a_rule_with_nothing_to_report_is_refused(self):
        code, output = run(LEAVES)
        self.assertEqual(code, 1)
        self.assertIn("Ours.Rule must report", output)
        self.assertNotIn("Ours.Rule must leave alone", output)

    def test_a_rule_with_nothing_to_leave_alone_is_refused(self):
        # No rule is named in a case with only an empty `want`.
        code, output = run(REPORTS + '- name: any\n  input: good words\n  want: ""\n')
        self.assertEqual(code, 1)
        self.assertIn("Ours.Rule must leave alone", output)
        self.assertNotIn("Ours.Rule must report", output)

    def test_an_example_with_no_text_does_not_count(self):
        # `input:` with nothing after it is no text either.
        for empty in ('""', ""):
            case = f"- name: empty\n  input: {empty}\n  absent: Ours.Rule\n"
            code, output = run(REPORTS + case)
            self.assertEqual(code, 1)
            self.assertIn("Ours.Rule must leave alone", output)

    def test_a_misspelled_rule_name_is_refused(self):
        code, output = run(REPORTS + LEAVES + "- name: typo\n  input: x\n  absent: Ours.Other\n")
        self.assertEqual(code, 1)
        self.assertIn("names Ours.Other. No rule has that name", output)

    def test_a_name_with_a_colon_does_not_hide_a_mistake(self):
        cases = REPORTS + LEAVES + '- name: typo\n  input: x\n  absent: "Ours.Rule: x"\n'
        code, output = run(cases)
        self.assertEqual(code, 1)
        self.assertIn("names Ours.Rule: x. No rule has that name", output)

    def test_a_contains_entry_may_quote_the_message(self):
        cases = REPORTS.replace("contains: Ours.Rule", 'contains: "Ours.Rule:A message."')
        self.assertEqual(run(cases + LEAVES), (0, ""))

    def test_each_rule_needs_its_own_examples(self):
        code, output = run(REPORTS + LEAVES, rules=("Rule", "RuleTwo"))
        self.assertEqual(code, 1)
        self.assertIn("Ours.RuleTwo must report", output)
        self.assertIn("Ours.RuleTwo must leave alone", output)

    def test_an_installed_package_needs_no_examples(self):
        self.assertEqual(run(REPORTS + LEAVES, extra=(".vale/Theirs/Rule.yml",)), (0, ""))

    def test_a_folder_with_no_rules_is_refused(self):
        code, output = run("[]\n", rules=())
        self.assertEqual(code, 1)
        self.assertIn("found no rules", output)

    def test_files_that_are_not_rules_need_no_examples(self):
        # git lists `.vale/AAA` first, so the script has to carry on after it.
        others = (
            (".vale/AAA/note.txt", "A note."),
            (".vale/Ours/note.txt", "A note."),
            (".vale/config/Views.yml", "engine: tree-sitter\n"),
            (".vale/config/views/Rust.yml", "engine: tree-sitter\n"),
        )
        self.assertEqual(run(REPORTS + LEAVES, others=others), (0, ""))

    def test_the_cases_of_every_test_file_count(self):
        others = ((".vale/Ours/Aside.test.yml", LEAVES.replace("leaves", "aside")),)
        self.assertEqual(run(REPORTS, others=others), (0, ""))

    def test_a_folder_that_git_cannot_list_stops_the_script(self):
        with tempfile.TemporaryDirectory() as folder:
            done = subprocess.run(
                [sys.executable, str(SCRIPT)],
                check=False,
                cwd=folder,
                env=ENVIRONMENT | {"GIT_CEILING_DIRECTORIES": str(Path(folder).parent)},
                capture_output=True,
                text=True,
            )
        self.assertEqual(done.returncode, 1)
        self.assertIn("CalledProcessError", done.stderr)


if __name__ == "__main__":
    unittest.main()
