"""Tests for handoff.py and find_words.py: python3 -m unittest discover agent-workflow/plugin/hooks/tests"""

import subprocess
import sys
from pathlib import Path

from made_up_project import SETTINGS, MadeUpProject

WORDS = """# The owner's messages

## 2026-12-05 10:15 UTC, the boxcars

An agent asked: "May I paint every car blue?"

> Please paint the red boxcars first. Do not sell the caboose if it still rolls.

At 10:40 UTC, about the window:

> Yes

## 2026-12-06 09:00 UTC, the labels

> Yes, but leave out the tank cars.
"""
QUOTED = '"Please paint the red boxcars first." (Alex 2026-12-05 10:15)'
NOTE = f"""# Paint the boxcars

## Goal
The boxcars get new paint.

## Done
- The first boxcar: https://example.com/pull/1

## Next
Step: Paint the second boxcar.
Finished when: the second boxcar is red.

## Saved, not finished
- The list of colors, `drafts/colors.md`. The color blue is missing.

## Decided
- The red boxcars come first,
  because their paint is old: {QUOTED}

## Tried and failed
none yet

## Waits for the owner
- Should the roof be black? Asked 2026-12-06 08:00 UTC.

## Read first
- `guide.md`
- `repo:README.md`

## Old session
https://example.com/session/1
Search words: boxcar, paint, roof
"""


class Program(MadeUpProject):
    def start_project(self):
        super().start_project()
        self.plugin = self.copy_of_the_plugin(SETTINGS.replace("FOLDER", str(self.folder)))
        (self.folder / "words.md").write_text(WORDS)
        (self.folder / "guide.md").write_text("Guide\n")
        (self.folder / "drafts").mkdir()
        (self.folder / "drafts/colors.md").write_text("Red\n")

    def run_file(self, name, *arguments):
        return self.run_program(sys.executable, str(self.plugin / name), *arguments)


class Handoff(Program):
    def handoff(self, command, note=NOTE):
        (self.folder / "note.md").write_text(note)
        return self.run_file("handoff.py", command, "note.md", "--repo", str(self.folder / "clone"))

    def assert_refused(self, old, new, problem):
        self.assertIn(old, NOTE)
        done = self.handoff("check", NOTE.replace(old, new))
        self.assertIn(problem, done.stdout)
        self.assertEqual(done.returncode, 1)

    def assert_accepted(self, old, new):
        self.assertIn(old, NOTE)
        done = self.handoff("check", NOTE.replace(old, new))
        self.assertEqual((done.returncode, done.stdout, done.stderr), (0, "", ""))

    def test_a_good_note_passes_without_a_word(self):
        self.assert_accepted("", "")

    def test_the_empty_form_needs_no_settings_and_has_every_part(self):
        (self.plugin / "settings.toml").unlink()
        form = self.run_file("handoff.py", "form")
        self.assertEqual(form.returncode, 0)
        headings = [line for line in NOTE.splitlines() if line.startswith("## ")]
        self.assertEqual([line for line in form.stdout.splitlines() if line.startswith("## ")], headings)

    def test_without_settings_the_program_names_the_missing_file(self):
        (self.plugin / "settings.toml").unlink()
        done = self.handoff("check")
        self.assertIn("settings.toml", done.stderr)
        self.assertEqual(done.returncode, 1)

    def test_a_note_or_a_file_of_messages_that_is_not_there(self):
        done = self.run_file("handoff.py", "check")
        self.assertEqual(done.returncode, 2)
        self.assertIn("give the path of the note", done.stderr)
        done = self.run_file("handoff.py", "check", "gone.md")
        self.assertEqual((done.returncode, done.stderr), (1, "There is no note gone.md.\n"))
        (self.folder / "words.md").unlink()
        done = self.handoff("check")
        self.assertIn("cannot read the file with the owner's messages", done.stderr)
        self.assertEqual(done.returncode, 1)

    def test_every_part_has_to_be_there_once_and_have_text(self):
        self.assert_refused("## Tried and failed\nnone yet\n", "", "Tried and failed: this part is missing")
        self.assert_refused("none yet", "<!-- What did not work? -->", "Tried and failed: this part is empty")
        self.assert_refused("## Done", "## Ready", "Ready: the form has no such part")
        self.assert_refused("## Next", "## Goal\nPaint.\n\n## Next", "Goal: this part is there twice")

    def test_a_part_may_have_nothing(self):
        self.assert_accepted("- The first boxcar: https://example.com/pull/1", "None yet")
        self.assert_accepted("- Should the roof be black? Asked 2026-12-06 08:00 UTC.", "none yet")

    def test_the_goal_may_not_be_empty(self):
        self.assert_refused("The boxcars get new paint.", "none yet", "Goal: describe the purpose of the work")

    def test_a_note_has_at_most_one_page(self):
        self.assert_refused("none yet", "- " + "word " * 500, "A note may have at most 500 words")
        self.assert_refused("none yet", "- word\n" * 60, "A note may have at most 500 words")

    def test_the_next_step_says_how_to_see_that_it_is_done(self):
        self.assert_refused("Finished when: the second boxcar is red.\n", "", '"Finished when:"')
        self.assert_refused("Step: Paint the second boxcar.", "Step:", '"Step:"')

    def test_finished_and_saved_work_needs_a_link_or_a_path(self):
        self.assert_refused("https://example.com/pull/1", "in the shop", "Done: this item needs a link")
        self.assert_refused("`drafts/colors.md`", "on my desk", "Saved, not finished: this item needs a link")

    def test_a_question_needs_the_time_when_it_was_asked(self):
        self.assert_refused("Asked 2026-12-06 08:00 UTC.", "", "Waits for the owner: say when you asked")

    def test_the_old_session_needs_three_words_to_search_for(self):
        self.assert_refused("boxcar, paint, roof", "boxcar, paint", "Old session: give 3 words")
        self.assert_refused("Search words: boxcar, paint, roof\n", "", '"Search words:"')

    def test_every_file_has_to_be_there(self):
        self.assert_refused("`guide.md`", "`gone.md`", "Read first: there is no file gone.md")
        self.assert_refused("`guide.md`", "guide.md", "Read first: put the path in `backticks`")
        self.assert_refused("`repo:README.md`", "`repo:gone.md`", "Read first: there is no file repo:gone.md")
        self.assert_refused("none yet", "- `cat drafts/gone.md` failed", "there is no file drafts/gone.md")
        self.assert_refused(
            "- `guide.md`", "- `guide.md`\n" * 5, "Read first: this part names 6 files. It may name at most 5"
        )

    def test_text_in_backticks_that_is_no_file(self):
        self.assert_accepted(
            "none yet",
            "- `git push origin/main` failed, and so did `other:/home/someone/paint.py` and `https://example.com/a.html`",
        )

    def test_a_note_is_in_this_folder_or_in_the_shared_folder(self):
        here = self.folder / "drafts"
        (here / "here.md").write_text("# Here\n")
        (self.folder / "shared.md").write_text("# Shared\n")
        for name, text in (("here.md", "# Here\n"), ("shared.md", "# Shared\n")):
            with self.subTest(name):
                command = [sys.executable, str(self.plugin / "handoff.py"), "archive", name]
                done = subprocess.run(command, capture_output=True, text=True, check=False, cwd=here)
                self.assertEqual(Path(done.stdout.strip()).read_text(), text)

    def test_a_file_of_the_repository_needs_a_clone(self):
        (self.folder / "note.md").write_text(NOTE)
        done = self.run_file("handoff.py", "check", "note.md")
        self.assertIn("Name a clone with --repo", done.stdout)

    def test_a_decision_needs_a_time_and_a_quotation(self):
        self.assert_refused(QUOTED, "", "Decided: give the date and the time")
        self.assert_refused("2026-12-05 10:15)", "2026-12-05 11:15)", "no entry at 2026-12-05 11:15")
        self.assert_refused(
            '"Please paint the red boxcars first." ', "", "quote what the owner wrote at 2026-12-05 10:15"
        )

    def test_each_time_in_a_decision_needs_its_own_quotation(self):
        self.assert_refused(
            QUOTED, f"{QUOTED} (Alex 2026-12-05 10:40)", "quote what the owner wrote at 2026-12-05 10:40"
        )
        self.assert_accepted(QUOTED, f'{QUOTED} "Yes" (Alex 2026-12-05 10:40)')

    def test_a_quotation_has_only_words_that_the_owner_wrote_then(self):
        for wrong in ("Paint every car blue.", "May I paint every car blue?", "Yes, but leave out the tank cars."):
            with self.subTest(wrong):
                self.assert_refused("Please paint the red boxcars first.", wrong, "do not have it")

    def test_a_wrong_quotation_beside_a_correct_one(self):
        self.assert_refused(QUOTED, f'"Sell it." {QUOTED}', 'the quotation "Sell it." is not correct')
        self.assert_accepted(QUOTED, f"The sign has the text `Sell it.` {QUOTED}")

    def test_a_quotation_may_not_turn_a_sentence_around(self):
        self.assert_refused(
            "Please paint the red boxcars first.", "sell the caboose if it still rolls", "does not have whole sentences"
        )
        self.assert_refused(
            "Please paint the red boxcars first.", "Do not sell the caboose", "does not have whole sentences"
        )
        self.assert_refused(QUOTED, '"Yes" (Alex 2026-12-06 09:00)', "does not have whole sentences")
        (self.folder / "words.md").write_text(WORDS + "> Stop painting the roof. Avoid the tank cars in winter.\n")
        for part in ("painting the roof", "the tank cars in winter"):
            with self.subTest(part):
                self.assert_refused(QUOTED, f'"{part}" (Alex 2026-12-06 09:00)', "does not have whole sentences")

    def test_where_a_sentence_of_the_owner_starts_and_ends(self):
        """Each case has the owner's lines, the quotations that are correct, and the quotations that are wrong."""
        decision = '"Please paint the red boxcars first." (Alex 2026-12-05 10:15)'
        for lines, correct, wrong in (
            (
                "> Paint the boxcars first\n\nAn agent asked about the caboose.\n\n> Keep the caboose",
                ("Paint the boxcars first", "Keep the caboose."),
                ("Paint the boxcars first keep the caboose",),
            ),
            (
                "> Paint the boxcars first\n> > Or the roof?\n> Keep the caboose",
                ("Paint the boxcars first",),
                ("Paint the boxcars first keep the caboose", "Or the roof?"),
            ),
            ("> 1. Yes\n> 2. No", ("Yes", "1. Yes", "No", "2. No"), ("Yes, no",)),
            ("> 1) Yes\n> 2) No", ("Yes", "No"), ("Yes, no",)),
            (
                "> Nobody may do these jobs\n> - Paint the roof\n> - Sell the caboose",
                ("Nobody may do these jobs: paint the roof, sell the caboose.",),
                ("Paint the roof", "Sell the caboose", "Nobody may do these jobs"),
            ),
            (
                "> **Nobody may do these jobs:**\n> - Paint the roof\n> - Sell the caboose",
                ("Nobody may do these jobs: paint the roof, sell the caboose.",),
                ("Paint the roof", "Sell the caboose", "Nobody may do these jobs"),
            ),
            (
                "> Nobody may do these jobs:\n>\n> \u2022 Paint the roof\n> \u2022 Sell the caboose",
                ("Nobody may do these jobs: paint the roof, sell the caboose.",),
                ("Paint the roof", "Sell the caboose", "Nobody may do these jobs"),
            ),
            (
                "> - Nobody may do these jobs\n>   - Paint the roof\n>   - Sell the caboose",
                ("Nobody may do these jobs: paint the roof, sell the caboose.",),
                ("Paint the roof", "Sell the caboose", "Nobody may do these jobs"),
            ),
            (
                "> Nobody may do this job:\n>\n> Paint the roof\n>\n> Keep the bell",
                ("Nobody may do this job: paint the roof", "Keep the bell"),
                ("Paint the roof",),
            ),
            (
                "> Good work.\n>   - Paint the roof\n>\n>   Sand the bell\n>\n> Thanks\n>\n> - Yes",
                ("Good work.", "Paint the roof", "Sand the bell", "Thanks", "Yes"),
                (),
            ),
            (
                "> - Nobody may do this job.\n>\n>   Paint the roof",
                ("Nobody may do this job. Paint the roof",),
                ("Paint the roof",),
            ),
            ("> - Yes\n> - Paint the\n> roof", ("Yes", "Paint the roof"), ("Yes, paint the roof",)),
            (
                "> Listen. Nobody may do these jobs:\n>\n> - Paint the roof.\n> - Sell the caboose.\n>\n> Keep the bell.",
                ("Listen.", "Keep the bell.", "Nobody may do these jobs: paint the roof. Sell the caboose."),
                ("Paint the roof.", "Sell the caboose.", "Nobody may do these jobs:"),
            ),
        ):
            (self.folder / "words.md").write_text(f"## 2026-12-05 10:15 UTC\n\n{lines}\n")
            for quotation in correct:
                with self.subTest(lines=lines, correct=quotation):
                    self.assert_accepted(decision, f'"{quotation}" (Alex 2026-12-05 10:15)')
            for quotation in wrong:
                with self.subTest(lines=lines, wrong=quotation):
                    self.assert_refused(decision, f'"{quotation}" (Alex 2026-12-05 10:15)', "is not correct")

    def test_words_that_the_owner_quoted_are_not_the_owners(self):
        (self.folder / "words.md").write_text(
            WORDS + "\n> > Paint the bell.\n>> Paint the horn.\n> I don't want that bell.\n"
        )
        decision = 'Please paint the red boxcars first." (Alex 2026-12-05 10:15)'
        for wrong, problem in (
            ("Paint the bell.", "do not have it"),
            ("Paint the horn.", "do not have it"),
            ("want that bell", "does not have whole sentences"),
        ):
            with self.subTest(wrong):
                self.assert_refused(decision, f'{wrong}" (Alex 2026-12-06 09:00)', problem)

    def test_a_quotation_can_have_more_than_one_sentence(self):
        both = "please paint the red boxcars first. do not sell the caboose if it still rolls"
        self.assert_accepted("Please paint the red boxcars first.", both)
        self.assert_accepted("Please paint the red boxcars first.", "Do not sell the caboose if it still rolls.")
        self.assert_refused(
            "Please paint the red boxcars first.", "red boxcars first. Do not sell", "does not have whole"
        )
        self.assert_refused("Please paint the red boxcars first.", "...", "do not have it")

    def test_a_wrong_quotation_in_another_part(self):
        self.assert_refused("none yet", '- Blue paint: "Use blue." (Alex 2026-12-05 10:15)', "Tried and failed: the")

    def test_print_adds_the_owners_messages(self):
        done = self.handoff("print", NOTE.replace("## Goal", "## Goal\n<!-- a comment (Alex 2026-12-06 09:00) -->"))
        self.assertEqual(done.returncode, 0)
        self.assertTrue(done.stdout.startswith("# Paint the boxcars\n"))
        self.assertNotIn("a comment", done.stdout)
        self.assertIn("> Please paint the red boxcars first. Do not sell the caboose", done.stdout)
        self.assertNotIn("tank cars", done.stdout)
        self.assertIn("A line that starts with two > quotes somebody else.", done.stdout)
        self.assertIn("Before you change anything", done.stdout)

    def test_print_shows_a_note_with_a_problem_too(self):
        done = self.handoff("print", NOTE.replace("`guide.md`", "`gone.md`"))
        self.assertEqual(done.returncode, 1)
        self.assertLess(done.stdout.index("no file gone.md"), done.stdout.index("# Paint the boxcars"))

    def test_archive_keeps_a_copy(self):
        first, second = (self.handoff("archive").stdout.strip() for _ in range(2))
        self.assertNotEqual(first, second)
        self.assertEqual(Path(first).read_text(), NOTE)
        self.assertEqual(Path(first).parents[1], self.folder / "archive" / "handoffs")


class FindWords(Program):
    def find(self, *arguments):
        done = self.run_file("find_words.py", *arguments)
        return done.returncode, done.stdout, done.stderr

    def test_a_word_matches_only_a_whole_word(self):
        self.assertEqual(self.find("CABOOSE"), (0, "2026-12-05 10:15 UTC, the boxcars\n", ""))
        status, found, hint = self.find("boxcar")
        self.assertEqual((status, found), (1, ""))
        self.assertIn("longer word: 1.", hint)
        self.assertIn("'*boxcar*'", hint)

    def test_a_star_finds_parts_of_words(self):
        self.assertEqual(self.find("boxcar*")[0], 0)
        self.assertEqual(self.find("*abel*")[1], "2026-12-06 09:00 UTC, the labels\n")
        self.assertEqual(self.find("*abel")[0], 1)

    def test_one_of_several_words_is_enough(self):
        self.assertEqual(len(self.find("caboose", "tank", "window")[1].splitlines()), 2)

    def test_read_prints_the_whole_message(self):
        printed = self.find("--read", "tank")[1]
        self.assertIn("> Yes, but leave out the tank cars.", printed)
        self.assertIn("A line that starts with two > quotes somebody else.", printed)

    def test_list_prints_every_heading(self):
        self.assertEqual(len(self.find("--list")[1].splitlines()), 2)
        (self.folder / "words.md").write_text("# The owner's messages\n")
        self.assertEqual(self.find("--list"), (0, "", ""))

    def test_a_search_without_a_word_is_refused(self):
        self.assertEqual(self.find()[0], 2)
        self.assertEqual(self.find("*")[0], 2)
