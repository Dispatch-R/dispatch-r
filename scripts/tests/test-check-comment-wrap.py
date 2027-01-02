#!/usr/bin/env python3
"""Tests scripts/check-comment-wrap.py: python3 scripts/tests/test-check-comment-wrap.py"""

import os
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-comment-wrap.py"
# When a commit starts this test, git sets variables such as GIT_DIR. Those
# variables would send the git commands below to the real repository.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
WORKFLOW = ".github/workflows/ci.yml"
EIGHTY = "// " + "word " * 14 + "the end"


class CommentWrap(unittest.TestCase):
    def check(self, source, name="lib.rs"):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(source, encoding="utf-8")
            command = [sys.executable, str(SCRIPT), str(path)]
            result = subprocess.run(command, capture_output=True, text=True, check=False)
        return result.returncode, result.stdout

    def assert_reported(self, source, reason, name="lib.rs"):
        status, output = self.check(source, name)
        self.assertEqual(status, 1, f"{source!r} was not reported")
        self.assertIn(reason, output)

    def assert_passes(self, source, name="lib.rs"):
        status, output = self.check(source, name)
        self.assertEqual(status, 0, output)

    def test_a_line_ending_at_column_80_passes(self):
        self.assertEqual(len(EIGHTY), 80)
        self.assert_passes(EIGHTY + "\n")

    def test_a_line_past_column_80_is_reported(self):
        self.assert_reported(EIGHTY + "s\n", "past column 80")

    def test_indentation_counts_toward_column_80(self):
        self.assert_reported("fn f() {\n    " + EIGHTY + "\n}\n", "past column 80")

    def test_an_indented_comment_filled_at_column_80_passes(self):
        words = "Long address 0 can be encoded, but it is refused by every constructor that reads"
        filled = textwrap.fill(words + " a number from a person.", 80, initial_indent="    /// ")
        self.assert_passes("impl A {\n" + filled.replace("\n", "\n    /// ") + "\n}\n")

    def test_a_line_past_column_80_in_a_paragraph_is_reported(self):
        source = (
            "/// A prefix, such as `home:`, that can start a path setting. Each one stands for a folder JMRI\n"
            "/// knows.\n"
        )
        self.assert_reported(source, "past column 80")

    def test_a_line_broken_early_is_reported(self):
        source = (
            "// JMRI uses a computer's own user-files setting only when the shared setting\n"
            "// does not start with `profile:` (see the section\n"
            '// "The folder" in docs/reference/jmri-inventory-files.md).\n'
        )
        self.assert_reported(source, '"The" fits on it')

    def test_a_filled_paragraph_passes(self):
        source = (
            "/// A prefix, such as `home:`, that can start a path setting. Each one stands\n"
            "/// for a folder JMRI knows.\n"
        )
        self.assert_passes(source)

    def test_a_long_link_on_its_own_line_passes(self):
        self.assert_passes("// See\n// https://example.com/" + "a" * 80 + "\n")

    def test_a_list_item_continued_past_column_80_is_reported(self):
        self.assert_reported("/// - first item with some words\n///   " + "word " * 20 + "\n", "past column 80")

    def test_a_list_item_broken_early_is_reported(self):
        self.assert_reported("/// - first\n///   item continues here\n", '"item" fits on it')

    def test_prose_after_a_code_block_is_checked(self):
        self.assert_reported("/// ```\n/// let a = 1;\n/// ```\n/// short\n/// line\n", '"line" fits on it')

    def test_a_number_sign_inside_prose_is_not_a_heading(self):
        self.assert_reported("/// short\n/// #42 is the issue\n", '"#42" fits on it')

    def test_tables_links_quotes_and_indented_lines_are_kept_as_written(self):
        source = (
            "/// [a]: https://example.com/" + "a" * 90 + "\n"
            "/// | Column | " + "Another column | " * 5 + "\n"
            "/// > A quote.\n"
            "/// > More of it.\n"
            "// Byte layout:\n"
            "//   0: opcode\n"
            "//   1: address, with a note long enough to run well past column eighty here\n"
            "///     let a = 1;\n"
        )
        self.assert_passes(source)

    def test_lists_headings_and_code_blocks_start_new_paragraphs(self):
        source = (
            "/// # Errors\n"
            "/// Fails.\n"
            "///\n"
            "/// Returns an error:\n"
            "/// - when the file is bad.\n"
            "/// [a]: https://example.com/a\n"
            "/// [b]: https://example.com/b\n"
            "///\n"
            "/// ```\n"
            "/// let folders = ProfileFolders::from_properties(shared_settings, Some(computer_settings));\n"
            "/// let x = 1;\n"
            "/// ```\n"
        )
        self.assert_passes(source)

    def test_shell_scripts_and_workflows_are_checked(self):
        long_line = "  #" + EIGHTY[2:] + "\n"
        self.assertEqual(len(long_line), 82)

        for name in ("tool.sh", WORKFLOW):
            with self.subTest(name):
                self.assert_reported(long_line, ":1: comment line runs past column 80", name)
                self.assert_reported("# short\n# line\n", ':1: comment line broken early; "line" fits on it', name)
                self.assert_passes(long_line.removeprefix("  "), name)

    def test_other_files_are_skipped(self):
        for name in ("settings.yml", "notes.md"):
            with self.subTest(name):
                self.assert_passes("# short\n# line\n", name)

    def test_the_first_line_of_a_shell_script_is_not_a_comment(self):
        self.assert_passes("#!/bin/sh\n# Prints the time.\n", "tool.sh")

    def test_an_instruction_for_shellcheck_is_not_part_of_a_paragraph(self):
        self.assert_passes("# Short.\n# shellcheck disable=SC2016 # " + "word " * 20 + "\n# Short.\n", "tool.sh")
        self.assert_reported("# short\n# shellcheck finds this\n", '"shellcheck" fits on it', "tool.sh")

    def test_text_for_a_command_in_a_shell_script_is_skipped(self):
        for start in ("<<END", "<<'END'", "<<-END", '<<"END"'):
            with self.subTest(start):
                text = f"END\ncat >a.toml {start}\n# short\n# line\nEND\n"
                self.assert_passes(text, "tool.sh")
                self.assert_reported(text + "# short\n# line\n", ":6: ", "tool.sh")

    def test_text_for_a_command_ends_at_its_own_last_line(self):
        text = "cat >tool.sh <<END\ncat <<INNER\nEND\n# short\n# line\nINNER\n"
        self.assert_reported(text, ":4: ", "tool.sh")

    def test_a_line_that_only_looks_like_text_for_a_command_hides_nothing(self):
        for line in ("echo '<<<<<<< a'", "sed '/<<word/d' file", "# cat <<END", "echo $((1 << 2))"):
            with self.subTest(line):
                self.assert_reported(line + "\n\n# short\n# line\nEND\n", ":3: ", "tool.sh")

    def test_without_file_names_every_tracked_file_is_read(self):
        with tempfile.TemporaryDirectory() as folder:
            names = ["crates/a/lib.rs", "scripts/tool.sh", WORKFLOW]

            for name in names:
                path = Path(folder) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(
                    "// short\n// line\n" if name.endswith(".rs") else "# short\n# line\n", encoding="utf-8"
                )

            subprocess.run(["git", "init", "--quiet"], cwd=folder, check=True, env=ENVIRONMENT)
            subprocess.run(["git", "add", "."], cwd=folder, check=True, env=ENVIRONMENT)
            command = [sys.executable, str(SCRIPT)]
            result = subprocess.run(command, capture_output=True, text=True, check=False, cwd=folder, env=ENVIRONMENT)
        self.assertEqual(result.returncode, 1)
        reported = [line.partition(":1: comment line broken early")[0] for line in result.stdout.splitlines()]
        self.assertEqual(sorted(reported), sorted(names))
        self.assertEqual(result.stdout.count("broken early"), len(names))

    def test_a_folder_without_git_is_an_error(self):
        with tempfile.TemporaryDirectory() as folder:
            command = [sys.executable, str(SCRIPT)]
            result = subprocess.run(command, capture_output=True, text=True, check=False, cwd=folder, env=ENVIRONMENT)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("git", result.stderr)


if __name__ == "__main__":
    unittest.main()
