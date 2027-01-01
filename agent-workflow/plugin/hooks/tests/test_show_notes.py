"""Tests for show_notes.py: python3 -m unittest discover agent-workflow/plugin/hooks/tests"""

import datetime
import fcntl
import json
import os
import re
import shutil
import sys
import time
import unittest
from pathlib import Path

sys.path[:0] = [str(Path(__file__).resolve().parent), str(Path(__file__).resolve().parent.parent)]
import handoff
import pile
import settings
import show_notes
from made_up_project import FIRST_MESSAGE, REFUSED, SETTINGS, MadeUpProject

QUEUED = {"type": "queue-operation", "operation": "enqueue", "content": '<wake reason="spawn">\n' + FIRST_MESSAGE}
WRITTEN = {"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": FIRST_MESSAGE}]}}

STATUS = {"type": "user", "message": {"content": '<wake reason="status"><thread ts="1"></thread></wake>'}}
MAIN_CHAT = {"type": "queue-operation", "content": '<wake reason="mention"><message>Hello</message></wake>'}
UNKNOWN = {"type": "new-cause-of-entry", "content": FIRST_MESSAGE}


class Fitting(MadeUpProject):
    def test_the_text_of_an_error_fits_with_its_quotation_marks(self):
        self.write("quoted", """prints = ['no such command: "deny"']""")
        self.assertEqual(self.bash(result='error: no such command: "deny"'), ["quoted"])

    def test_a_thread_that_prints_a_note_does_not_get_it_too(self):
        text = 'The "gate" reads C:\\x.'
        note = [
            "--text",
            text,
            "--check",
            "Look.",
            "--prints",
            "has not passed review",
            "--example",
            REFUSED,
            "--until-date",
            "2027-01-10",
        ]
        self.command("add", "gate", "--from-thread", "T", *note)
        written = (pile.pile() / "gate.toml").read_text()
        self.assertEqual(self.bash("cat pile/*.toml", written), [])
        self.assertEqual(self.bash("python3 pile.py list", f"{text} {REFUSED}"), [])
        long = {"stdout": f"{text} {REFUSED}", "persistedOutputPath": "/tmp/result.txt"}
        self.assertEqual(self.bash("python3 pile.py list", tool_response=long), ["gate"])

    def test_a_failed_action_fits_too(self):
        self.write("refused", 'prints = ["has not passed review"]')
        call = {"tool_name": "Bash", "tool_input": {"command": "git push"}, "error": REFUSED}
        self.assertEqual(self.hook("PostToolUseFailure", **call), ["refused"])

    def test_a_page_that_quotes_an_error_does_not_fit(self):
        self.write("refused", 'prints = ["has not passed review"]')
        call = {"tool_name": "Read", "tool_input": {"file_path": "/x/notes.md"}, "tool_response": {"content": REFUSED}}
        self.assertEqual(self.hook(**call), [])

    def test_a_changed_file_fits_once(self):
        self.write("records", 'file = ["docs/*.md"]')
        self.write("first-change", 'step = ["change"]')
        self.assertEqual(self.bash(), [])
        docs = self.folder / "clone" / "docs"
        docs.mkdir()
        (docs / "a file.md").write_text("x")
        # A thread in the cloud can start in the folder above its clone.
        (self.folder / "clones").mkdir(parents=True)
        (self.folder / "clone").rename(self.folder / "clones" / "agent")
        self.assertEqual(self.bash(cwd=str(self.folder)), ["records", "first-change"])

    def test_a_change_in_a_clone_in_another_place_fits(self):
        self.write("readme", 'file = ["README.md"]')
        Path("README.md").write_text("Bye\n")
        call = {
            "tool_name": "Edit",
            "tool_input": {"file_path": str(self.folder / "clone/README.md")},
            "tool_response": {},
        }
        self.assertEqual(self.hook(**call, cwd=str(self.folder)), ["readme"])

    def test_a_change_near_the_thread_fits_after_an_edit_elsewhere(self):
        self.write("readme", 'file = ["README.md"]')
        Path("README.md").write_text("Bye\n")
        call = {"tool_name": "Edit", "tool_input": {"file_path": str(self.folder / "x.md")}, "tool_response": {}}
        self.assertEqual(self.hook(**call), ["readme"])

    def test_a_note_comes_later_if_the_shared_folder_fails(self):
        self.write("push", 'step = ["push"]')
        (pile.pile() / "delivered").touch()
        with self.assertRaisesRegex(AssertionError, "broke"):
            self.bash("git push")
        (pile.pile() / "delivered").unlink()
        self.assertEqual(self.bash("git push"), ["push"])

    def test_the_first_message(self):
        self.write("record", 'record = ["0009"]')
        self.write("requirement", 'record = ["PROJ-54"]')
        self.write("from-the-rules", 'record = ["PROJ-10"]')
        self.write("part-of-a-number", 'record = ["PROJ-5"]')
        self.write("title", 'title = ["car add"]')
        self.write("other-title", 'title = ["car label"]')
        self.write("start", 'step = ["start"]')
        shown = self.hook("UserPromptSubmit", prompt=FIRST_MESSAGE)
        self.assertEqual(sorted(shown[:2]), ["record", "requirement"])
        self.assertEqual(shown[2:], ["title"])
        self.assertEqual(self.hook("UserPromptSubmit", prompt=FIRST_MESSAGE), [])
        self.assertEqual(self.bash(), ["start"])

    def test_a_new_thread_gets_the_handoff_note_that_its_messages_name(self):
        folder = self.folder / "handoffs"
        folder.mkdir()
        (folder / "cars.md").write_text(
            '# Cars\n- "Please paint the red boxcars before the green boxcars." (Alex 2026-12-05 10:15)\n'
        )
        (folder / "long.md").write_text("word " * 1500)
        (folder / "other.md").write_text("Nobody names this note.")
        self.patch(settings, "SETTINGS", {"handoffs": {"folder": "handoffs"}})
        # handoff.py reads the name of the owner from the settings only once, at the import.
        self.patch(handoff, "CITATION", re.compile(r"\(Alex (\S+) (\S+)\)"))
        first = FIRST_MESSAGE.replace("Read PROJ-54.", "Read `handoffs/cars.md`, handoffs/long.md, and gone.md.")
        event = {"session_id": "s-1", "cwd": str(self.folder / "clone"), "prompt": first}
        event |= {"hook_event_name": "UserPromptSubmit", "transcript_path": "/no/such/file"}
        text = self.context(event)
        self.assertIn(f"The handoff note {folder}/cars.md:\n\n# Cars", text)
        self.assertIn("> Please paint the red boxcars\n> before the green boxcars.", text)
        self.assertIn(f"The handoff note {folder}/long.md is too long to show here.", text)
        self.assertNotIn("Nobody names", text)
        self.assertNotIn("gone.md", text)
        self.assertEqual(self.context(event), "")

    def test_two_handoff_notes_share_the_room(self):
        (self.folder / "handoffs").mkdir()
        for name in ("cars", "ship"):
            (self.folder / f"handoffs/{name}.md").write_text(f"# {name}\n" + "word " * 790 + "end")
        self.patch(settings, "SETTINGS", {"handoffs": {"folder": "handoffs"}})
        (self.folder / "handoffs/short.md").write_text("# short\n")
        text = show_notes.handoffs_named_in("Read cars.md, ship.md, and short.md.")
        self.assertIn("# cars\n", text)
        self.assertNotIn("# ship\n", text)
        self.assertIn("ship.md is too long to show here", text)
        self.assertIn("# short", text)

    def test_a_handoff_note_comes_late_if_the_title_comes_late(self):
        (self.folder / "handoffs").mkdir()
        (self.folder / "handoffs/cars.md").write_text("# Cars\n")
        self.patch(settings, "SETTINGS", {"handoffs": {"folder": "handoffs"}})
        event = {"session_id": "s-1", "cwd": str(self.folder / "clone"), "transcript_path": "/no/such/file"}
        early = event | {"hook_event_name": "UserPromptSubmit", "prompt": "<message>Read cars.md.</message>"}
        self.assertEqual(self.context(early), "")
        first = FIRST_MESSAGE.replace("PROJ-54", "cars.md")
        later = event | {"hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": {"command": "ls"}}
        later |= {
            "tool_response": {},
            "transcript_path": self.transcript({"type": "queue-operation", "content": first}),
        }
        self.assertIn("# Cars", self.context(later))
        self.assertEqual(self.context(later), "")

    def test_a_project_puts_the_first_messages_only_into_the_transcript(self):
        for entry in (QUEUED, WRITTEN):
            with self.subTest(entry):
                self.start_project()
                self.write("record", 'record = ["0009"]')
                self.write("title", 'title = ["car add"]')
                self.write("own", 'step = ["start"]', **{"from": '"Add a car"'})
                self.write("later", 'record = ["0010"]')
                answered = {"type": "assistant", "message": {"content": [{"type": "text", "text": "Yes"}]}}
                after = {"type": "user", "message": {"content": "<message>0010</message>"}}
                start = {
                    "prompt": '<wake reason="status"></wake>',
                    "transcript_path": self.transcript(entry, answered, after),
                }
                self.assertEqual(self.hook("UserPromptSubmit", **start), ["record", "title"])
                self.assertEqual(json.loads((pile.SESSIONS / "s-1.json").read_text())["title"], "Add a car")
                self.assertEqual(self.bash(**start), [])

    def test_the_first_action_looks_again_if_the_transcript_was_late(self):
        for half in ("", '{"type": "queue-op'):
            with self.subTest(half):
                self.start_project()
                self.write("record", 'record = ["0009"]')
                self.write("title", 'title = ["car add"]')
                self.write("start", 'step = ["start"]')
                file = self.transcript()
                Path(file).write_text(half)
                self.assertEqual(self.hook("UserPromptSubmit", prompt="<wake></wake>", transcript_path=file), ["start"])
                self.transcript(QUEUED)
                builder = {"agent_id": "a1", "agent_type": "builder"}
                self.assertEqual(self.bash(transcript_path=file, **builder), [])
                self.assertEqual(self.bash(transcript_path=file), ["record", "title"])
                self.assertEqual(self.bash(transcript_path=file), [])

    def test_a_thread_with_a_record_without_a_title_gets_its_title(self):
        self.write("title", 'title = ["car add"]')
        self.write("start", 'step = ["start"]')
        pile.SESSIONS.mkdir()
        old = {"title": "", "started": True, "changed": [], "asked": {}, "shown": {}, "waiting": {}, "left_out": {}}
        (pile.SESSIONS / "s-1.json").write_text(json.dumps(old))
        self.assertEqual(self.bash(transcript_path=self.transcript(QUEUED)), ["title", "start"])

    def test_claude_hears_about_a_thread_without_a_title(self):
        for entry, told in ((STATUS, True), (UNKNOWN, True), (None, True), (MAIN_CHAT, False)):
            with self.subTest(entry=entry, told=told):
                self.start_project()
                self.write("push", 'step = ["push"]')
                event = {
                    "hook_event_name": "PostToolUse",
                    "session_id": "s-1",
                    "cwd": str(settings.FILES),
                    "tool_name": "Bash",
                }
                event |= {"tool_input": {"command": "git push"}, "tool_response": {}}
                event["transcript_path"] = self.transcript(entry) if entry else "/no/such/file"
                self.context(event | {"hook_event_name": "SessionStart", "source": "startup"})
                text = self.context(event)
                self.assertIn("- push: A fact.", text)
                self.assertEqual(show_notes.NO_TITLE in text, told)
                self.assertNotIn("broke", text)

    def test_only_a_new_session_reports_a_missing_title(self):
        for source, told in (("startup", True), ("resume", False), ("compact", False), (None, False)):
            with self.subTest(source):
                self.start_project()
                event = {"session_id": "s-1", "cwd": str(settings.FILES), "transcript_path": self.transcript(STATUS)}
                if source:
                    self.context(event | {"hook_event_name": "SessionStart", "source": source})
                call = {"tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_response": {}}
                text = self.context(event | {"hook_event_name": "PostToolUse"} | call)
                self.assertEqual(text, show_notes.NO_TITLE if told else "")

    def test_a_message_of_the_project_itself_does_not_count(self):
        self.write("record", 'record = ["0009"]')
        system = '<message trigger="true" from="system">Read 0009.</message>'
        self.assertEqual(self.hook("UserPromptSubmit", prompt=system), [])
        self.assertEqual(self.hook("UserPromptSubmit", prompt=system.replace("system", "human")), ["record"])

    def test_a_thread_opens_a_record(self):
        self.write("record", 'record = ["0010"]')
        call = {"tool_name": "Read", "tool_input": {"file_path": "/x/docs/architecture/0010-train-safety.md"}}
        self.assertEqual(self.hook(**call, tool_response={}), ["record"])

    def test_a_command_opens_a_record(self):
        self.write("record", 'record = ["0010"]')
        self.assertEqual(self.bash("cat docs/architecture/0010-train-safety.md"), ["record"])

    def test_the_start_of_a_reviewer(self):
        self.write("review", 'step = ["review"]')
        call = {"tool_name": "Agent", "tool_input": {"subagent_type": "reviewer", "prompt": "x"}, "tool_response": {}}
        self.assertEqual(self.hook(**call), ["review"])


class Limits(MadeUpProject):
    def test_most_exact_first_and_the_rest_waits(self):
        self.write("step", 'step = ["push"]')
        self.write("command", 'command = ["git push"]')
        self.write("newer", 'command = ["git push"]', time="2026-12-28T10:00:00Z")
        self.assertEqual(self.bash("git push"), ["newer", "command"])
        self.assertEqual(self.bash(), ["step"])
        self.assertEqual(self.bash("git push"), [])

    def test_all_notes_for_one_error_come_together(self):
        for number in range(4):
            self.write(f"cause-{number}", 'prints = ["has not passed review"]')
        self.write("step", 'step = ["push"]')
        self.assertEqual(len(self.bash("git push", REFUSED)), 4)
        self.assertEqual(self.bash(), ["step"])

    def test_the_two_limits(self):
        for number in range(14):
            self.write(f"command-{number:02}", 'command = ["git push"]')
        for number in range(9):
            self.write(f"step-{number}", 'step = ["push"]')
        self.write("error", 'prints = ["zzz"]')
        self.write("late-command", 'command = ["git stash"]')
        self.write("late-step", 'step = ["commit"]')

        self.assertEqual(self.bash("git push", "zzz"), ["error", "command-00"])
        shown = [name for _ in range(12) for name in self.bash()]
        self.assertEqual(
            shown, [f"command-{number:02}" for number in range(1, 12)] + [f"step-{number}" for number in range(8)]
        )
        self.assertEqual(
            [name for what, name in self.delivered() if what == "left out"], ["command-12", "command-13", "step-8"]
        )
        self.assertEqual(self.bash("git stash; git commit"), [])
        self.bash("git push")
        self.assertEqual(len(self.delivered()), 26)

    def test_a_left_out_note_can_come_for_a_more_exact_trigger(self):
        for number in range(8):
            self.write(f"step-{number}", 'step = ["push"]')
        self.write(
            "three-triggers", 'step = ["push"]\ncommand = ["git rebase"]\nprints = ["zzz"]', time="2026-12-27T09:00:00Z"
        )
        self.write("two-triggers", 'step = ["push"]\ntitle = ["car"]\nfile = ["*.md"]', time="2026-12-27T09:00:00Z")
        self.bash("git push")
        self.assertEqual(len([name for _ in range(4) for name in self.bash()]), 6)
        left_out = [name for what, name in self.delivered() if what == "left out"]
        self.assertEqual(sorted(left_out), ["three-triggers", "two-triggers"])
        self.assertEqual(self.bash("git push"), [])
        self.assertEqual(self.bash("git rebase main"), ["three-triggers"])
        self.assertEqual(self.bash("git rebase main", "zzz"), [])
        Path("README.md").write_text("Changed\n")
        self.assertEqual(self.bash(), ["two-triggers"])

    def test_a_waiting_note_keeps_its_more_exact_trigger(self):
        self.patch(show_notes, "GENERAL_FOR_ONE_THREAD", 0)
        self.write("both", 'step = ["push"]\ncommand = ["git rebase"]', time="2026-12-27T09:00:00Z")
        self.bash("git push")
        for number in range(2):
            self.write(f"rebase-{number}", 'command = ["git rebase"]')
        self.assertEqual(self.bash("git rebase main"), ["rebase-0", "rebase-1"])
        self.assertEqual(self.bash("git push"), ["both"])

    def test_a_waiting_note_comes_at_once_for_an_error_text(self):
        for number in range(2):
            self.write(f"push-{number}", 'step = ["push"]')
        self.write("both", 'step = ["push"]\nprints = ["zzz"]', time="2026-12-27T09:00:00Z")
        self.assertEqual(self.bash("git push"), ["push-0", "push-1"])
        self.bash("ls", "zzz")
        self.assertIn("prints zzz", (pile.pile() / "delivered/s-1.tsv").read_text())

    def test_an_error_text_shows_a_note_that_a_limit_left_out(self):
        self.patch(show_notes, "EXACT_FOR_ONE_THREAD", 0)
        self.write("both", 'command = ["git stash"]\nprints = ["zzz"]')
        self.assertEqual(self.bash("git stash"), [])
        self.assertEqual(self.bash("git stash"), [])
        self.assertEqual(self.bash("ls", "zzz"), ["both"])

    def test_a_thread_on_a_new_computer_does_not_get_its_notes_again(self):
        for number in range(9):
            self.write(f"step-{number}", 'step = ["push"]')
        self.write("title", 'title = ["add car"]')
        self.write("own", 'step = ["commit"]', **{"from": '"Add a car"'})
        self.write("helper", 'step = ["review"]')
        self.write("error", 'prints = ["zzz"]')
        self.assertEqual(self.hook("UserPromptSubmit", prompt=FIRST_MESSAGE), ["title"])
        self.bash("scripts/write-review-brief.py", agent_id="a1", agent_type="builder")
        self.bash("git push", "zzz")
        for _ in range(4):
            self.bash()
        delivered = self.delivered()
        self.assertEqual([what for what, _ in delivered].count("left out"), 2)

        shutil.rmtree(pile.SESSIONS)
        self.assertEqual(self.bash("git push", "zzz"), [])
        record = json.loads((pile.SESSIONS / "s-1.json").read_text())
        self.assertEqual(record["title"], "Add a car")
        self.assertTrue(record["knows_start"])
        self.assertEqual(record["shown"]["error"], ["prints", "zzz"])
        self.assertEqual(record["shown"]["title"], ["title", "add car"])
        self.assertEqual(self.bash("git commit"), [])
        self.assertEqual(self.delivered(), delivered)
        self.assertEqual(self.bash("scripts/write-review-brief.py"), [])

    def test_the_newest_title_in_the_list_is_the_right_one(self):
        """If a thread gets a note before the program finds the title, the line about the note has no title."""
        (pile.pile() / "delivered").mkdir()
        rows = [("one", ""), ("two", ""), ("three", "Add a car")]
        lines = [f"2026-12-28T09:00:00Z\tshown\t{name}\tstep push\t{title}\n" for name, title in rows]
        (pile.pile() / "delivered/s-1.tsv").write_text("".join(lines))
        self.write("own", 'step = ["push"]', **{"from": '"Add a car"'})
        self.assertEqual(self.bash("git push"), [])

    def test_a_missing_file_with_the_messages_of_the_owner(self):
        self.write(
            "cited",
            'step = ["push"]',
            text=r"Alex: \"Please paint the red boxcars before the green boxcars.\" (Alex 2026-12-05 10:15)",
        )
        self.write("plain", 'step = ["push"]')
        self.write("bad", 'step = "push"')
        words = self.folder / "words.md"
        words.rename(self.folder / "moved.md")
        event = {"hook_event_name": "PostToolUse", "session_id": "s-1", "cwd": str(self.folder), "tool_name": "Bash"}
        event |= {"tool_input": {"command": "git push"}}
        text = self.context(event)
        self.assertIn("- plain: A fact.", text)
        self.assertIn("The dispatch-r-rules plugin broke while it checked the notes that name the owner.", text)
        self.assertIn(str(words), text)
        self.assertNotIn("- cited:", text)
        self.assertEqual(self.context(event), "")
        saved = json.loads((pile.SESSIONS / "notes.json").read_text())["notes"]
        self.assertIsNone(saved["cited"]["stamp"])
        self.assertFalse(saved["bad"]["good"])

        (self.folder / "moved.md").rename(words)
        self.assertEqual(self.bash("git push"), ["cited"])

    def test_a_list_with_only_notes_for_a_builder(self):
        self.write("push", 'step = ["push"]')
        self.bash("git push", agent_id="a1", agent_type="builder")
        shutil.rmtree(pile.SESSIONS)
        self.assertEqual(self.bash("git push"), ["push"])

    def test_the_count_starts_again_after_a_compaction(self):
        self.write("push", 'step = ["push"]')
        self.hook("UserPromptSubmit", prompt=FIRST_MESSAGE)
        self.assertEqual(self.bash("git push"), ["push"])
        self.hook("SessionStart", source="resume")
        self.assertEqual(self.bash("git push"), [])
        self.hook("SessionStart", source="compact")
        self.assertEqual(self.bash("git push"), ["push"])
        self.assertEqual(self.delivered(), [["shown", "push"], ["shown", "push"]])
        self.assertEqual(json.loads((pile.SESSIONS / "s-1.json").read_text())["title"], "Add a car")

    def test_waiting_notes_and_notes_for_the_first_message_come_again(self):
        self.write("title", 'title = ["car"]')
        self.write("record", 'record = ["0009"]')
        for number in range(3):
            self.write(f"push-{number}", 'step = ["push"]')
        self.assertEqual(self.hook("UserPromptSubmit", prompt=FIRST_MESSAGE), ["record", "title"])
        self.assertEqual(len(self.bash("git push")), 2)
        self.hook("SessionStart", source="compact")
        again = [self.bash() for _ in range(4)]
        self.assertEqual(again[0], ["record", "title"])
        self.assertEqual([len(names) for names in again], [2, 2, 1, 0])

    def test_the_hook_never_writes_into_the_index(self):
        os.utime("README.md", (1, 1))
        before = Path(".git/index").stat()
        self.bash()
        after = Path(".git/index").stat()
        self.assertEqual((after.st_ino, after.st_mtime_ns), (before.st_ino, before.st_mtime_ns))

    def test_github_hears_a_question_only_every_ten_minutes(self):
        asked = []
        self.patch(pile, "has_ended", lambda note, _: asked.append(note["name"]))
        for number in range(3):
            self.write(f"push-{number}", 'step = ["push"]', "merged = 12")
        self.assertEqual(self.bash("git push"), ["push-0", "push-1"])
        self.assertEqual(self.bash(), ["push-2"])
        self.assertEqual(sorted(asked), ["push-0", "push-1", "push-2"])
        self.hook("SessionStart", source="compact")
        later = time.time() + 601
        self.patch(show_notes.time, "time", lambda: later)
        self.bash()
        self.assertEqual(len(asked), 6)

    def test_a_note_after_its_last_day_does_not_come(self):
        self.write("over", 'step = ["push"]', "date = 2026-12-27")
        self.assertEqual(self.bash("git push"), [])

    def test_ended_notes_take_no_place(self):
        for number in range(3):
            self.write_changed(f"gone-{number}", 'command = ["git push"]')
        self.write("live", 'step = ["push"]')
        self.assertEqual(self.bash("git push"), ["live"])

    def test_only_builders_get_notes_among_the_helpers(self):
        self.write("push", 'step = ["push"]')
        helper = {"agent_id": "a1", "agent_type": "reviewer"}
        self.assertEqual(self.bash("git push", **helper), [])
        self.assertFalse(self.delivered())

    def test_each_builder_gets_the_note(self):
        self.write("push", 'step = ["push"]')
        for builder in ("a1", "a2"):
            self.assertEqual(self.bash("git push", agent_id=builder, agent_type="builder"), ["push"])

    def test_a_builder_and_its_thread_both_get_a_note(self):
        for builder_first in (True, False):
            with self.subTest(builder_first):
                self.start_project()
                self.write("push", 'step = ["push"]')
                self.write("own", 'step = ["push"]', **{"from": '"Add a car"'})
                self.hook("UserPromptSubmit", prompt=FIRST_MESSAGE)
                builder = {"agent_id": "a1", "agent_type": "builder"}
                for helper in (builder, {}) if builder_first else ({}, builder):
                    self.assertEqual(self.bash("git push", **helper), ["push"])
                    self.assertEqual(self.bash("git push", **helper), [])
                titles = [line.split("\t")[-1] for line in (pile.pile() / "delivered/s-1.tsv").read_text().splitlines()]
                self.assertEqual(sorted(titles), ["Add a car", "Add a car (its builder)"])


class Trouble(MadeUpProject):
    def test_a_new_or_changed_note_arrives_and_a_removed_one_goes(self):
        self.write("one", 'step = ["push"]')
        self.write("two", 'step = ["commit"]')
        self.assertEqual(self.bash("git push"), ["one"])
        (pile.pile() / "two.toml").unlink()
        self.write("three", 'step = ["push"]')
        self.assertEqual(self.bash("git push"), ["three"])
        self.assertEqual(self.bash("git commit"), [])

    def test_the_shared_folder_is_read_once_a_minute(self):
        self.patch(show_notes, "SECONDS_BEFORE_A_NEW_COPY", 60)
        self.assertEqual(self.bash("git push"), [])
        self.write("one", 'step = ["push"]')
        self.assertEqual(self.bash("git push"), [])
        later = time.time() + 61
        self.patch(show_notes.time, "time", lambda: later)
        self.assertEqual(self.bash("git push"), ["one"])

    def test_nothing_happens_in_another_project(self):
        self.write("push", 'step = ["push"]')
        settings.MOUNTS.write_text("other\n")
        self.assertEqual(self.bash("git push"), [])
        self.assertFalse(pile.SESSIONS.exists())

    def test_a_damaged_copy_is_built_again(self):
        self.write("push", 'step = ["push"]')
        self.bash()
        for name in ("notes.json", "s-1.json"):
            (pile.SESSIONS / name).write_text('{"looked": 1')
        self.assertEqual(self.bash("git push"), ["push"])

    def test_a_record_from_an_older_version_never_stops_the_notes(self):
        for name in ("waits", "was-shown", "new"):
            self.write(name, 'step = ["push"]')
        self.bash()
        old = {"waiting": {"waits": ["old-name", "zzz"]}, "shown": {"was-shown": ["old-name", "zzz"]}}
        (pile.SESSIONS / "s-1.json").write_text(json.dumps(old))
        self.assertEqual(self.bash("ls"), [])
        self.assertCountEqual(self.bash("git push"), ["waits", "new"])
        self.hook("SessionStart", source="compact")
        self.assertIn("was-shown", self.bash("git push") + self.bash("git push"))

    def test_claude_hears_about_each_error_once(self):
        texts, divide = [], lambda _: 1 / 0
        for broken in (divide, divide, lambda _: {}["x"]):
            self.patch(show_notes, "answer", broken)
            texts.append(self.printed_by_hook({"hook_event_name": "PostToolUse"}))
        self.assertIn("ZeroDivisionError", texts[0])
        self.assertIn("coordinator", texts[0])
        self.assertEqual(texts[1], "")
        self.assertIn("KeyError", texts[2])

    def test_the_start_of_a_session_copies_the_notes(self):
        self.write("push", 'step = ["push"]')
        self.assertEqual(self.hook("SessionStart", source="startup"), [])
        self.assertIn("push", json.loads((pile.SESSIONS / "notes.json").read_text())["notes"])

    def test_a_note_that_cannot_be_read_again_stays(self):
        self.assertEqual(show_notes.read_again(Path("/no/such/file"), {"text": "x"}), {"text": "x"})

    def test_one_action_waits_for_the_other(self):
        with (
            show_notes.locked("s-1"),
            (pile.SESSIONS / "s-1.lock").open("w") as again,
            self.assertRaises(BlockingIOError),
        ):
            fcntl.flock(again, fcntl.LOCK_EX | fcntl.LOCK_NB)

    def test_the_command_of_the_hook(self):
        self.write("push", 'step = ["push"]', f"date = {datetime.datetime.now(tz=datetime.UTC).date()}")
        copy = self.copy_of_the_plugin(SETTINGS.replace("FOLDER", str(self.folder)))
        command = self.hook_command(copy, "PostToolUse")
        event = {"hook_event_name": "PostToolUse", "session_id": "s-1", "cwd": str(self.folder), "tool_name": "Bash"}
        event |= {"tool_input": {"command": "git push"}, "tool_response": {}}
        self.assertIn("- push: A fact.", self.run_program(*command, given=json.dumps(event)).stdout)

        # The home folder is empty again, and the next event is damaged. The program has to make a folder for its report.
        shutil.rmtree(self.folder / "new-home")
        self.assertIn("JSONDecodeError", self.run_program(*command, given="x").stdout)


if __name__ == "__main__":
    unittest.main()
