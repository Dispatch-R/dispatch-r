"""Tests for working_threads.py: python3 -m unittest discover agent-workflow/plugin/hooks/tests

The events have the same form as real events from January 2, 2027.
"""

import contextlib
import io
import json
import os
import sys
import unittest
from datetime import timedelta
from pathlib import Path
from unittest import mock

sys.path[:0] = [str(Path(__file__).resolve().parent), str(Path(__file__).resolve().parent.parent)]
import long_threads
import pile
import settings
import working_threads
from made_up_project import NOW, SETTINGS, MadeUpProject

COMMAND = {"id": "b1", "type": "shell", "status": "running", "description": "Run the checks", "command": "sh run.sh"}


def start(thread, title):
    text = f'Thread title: "{title}"\n<wake reason="spawn"><thread ts="{thread}"></thread></wake>'
    return {"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}


class WorkingThreads(MadeUpProject):
    def start_project(self):
        super().start_project()
        self.now = NOW
        self.patch(pile, "now", lambda: self.now)
        self.wanted = {"long_threads": {"folder": "sizes", "most_tokens": 1}, "working_threads": {"folder": "threads"}}
        self.patch(settings, "SETTINGS", self.wanted)
        os.environ["CLAUDE_CODE_REMOTE_SESSION_ID"] = "cse_1"

    def event(self, name, *entries, session="s-1", **fields):
        entries = entries or [start("cmsg_1", "Add a car")]
        event = {"hook_event_name": name, "session_id": session, "transcript_path": self.transcript(*entries)} | fields
        printed = io.StringIO()
        with mock.patch("sys.stdin", io.StringIO(json.dumps(event))), contextlib.redirect_stdout(printed):
            working_threads.main()
        return json.loads(printed.getvalue())["hookSpecificOutput"] if printed.getvalue() else {}

    def working(self):
        """Returns the title of each thread in the list, the minutes since its last sign, and whether it waits."""
        threads = json.loads((self.folder / "threads/all.json").read_text())["threads"]
        minutes = {name: (NOW - pile.datetime.datetime.fromisoformat(one["time"])) for name, one in threads.items()}
        return {
            name: (one["title"], -minutes[name] // timedelta(minutes=1), one["waits"]) for name, one in threads.items()
        }

    def after(self, minutes):
        self.now = NOW + timedelta(minutes=minutes)

    def test_a_thread_is_in_the_list_from_a_message_until_the_end_of_the_turn(self):
        self.assertEqual(self.event("UserPromptSubmit"), {})
        self.assertEqual(self.working(), {"cmsg_1": ("Add a car", 0, False)})
        self.assertEqual(self.event("Stop", background_tasks=[]), {})
        self.assertEqual(self.working(), {})
        self.event("UserPromptSubmit")
        self.assertEqual(list(self.working()), ["cmsg_1"])

    def test_a_thread_that_got_the_plugin_just_before_the_end_of_a_turn(self):
        self.assertEqual(self.event("Stop"), {})
        self.assertEqual(self.working(), {})

    def test_an_error_of_claude_ends_the_turn_too(self):
        self.event("UserPromptSubmit")
        self.event("StopFailure", error="rate_limit")
        self.assertEqual(self.working(), {})

    def test_an_interrupt_ends_the_turn_too(self):
        self.event("UserPromptSubmit")
        self.event("Interrupt", source="user")
        self.assertEqual(self.working(), {})

    def test_an_action_gives_a_new_sign_only_after_five_minutes(self):
        self.event("UserPromptSubmit")
        for minutes, sign in ((4, 0), (5, 5), (9, 5), (10, 10)):
            self.after(minutes)
            self.event("PostToolUse")
            self.assertEqual(self.working()["cmsg_1"][1], sign)

    def test_an_action_does_not_read_the_conversation_again(self):
        self.event("UserPromptSubmit")
        self.after(30)
        with mock.patch.object(long_threads, "size_of_this_thread", side_effect=AssertionError):
            self.assertEqual(self.event("PostToolUse"), {})
        self.assertEqual(self.working()["cmsg_1"], ("Add a car", 30, False))

    def test_a_thread_keeps_its_name_if_the_transcript_is_gone(self):
        self.event("UserPromptSubmit")
        self.after(1)
        self.event("UserPromptSubmit", {"type": "user", "message": {"content": "A command in the background ended."}})
        self.assertEqual(self.working(), {"cmsg_1": ("Add a car", 1, False)})
        self.event("Stop")
        self.assertEqual(self.working(), {})

    def test_a_thread_that_got_the_plugin_in_the_middle_of_a_turn(self):
        self.event("PostToolUse")
        self.assertEqual(self.working(), {"cmsg_1": ("Add a car", 0, False)})

    def test_a_thread_can_wait_for_work_in_the_background(self):
        self.event("UserPromptSubmit")
        self.after(1)
        self.event("Stop", background_tasks=[COMMAND])
        self.assertEqual(self.working(), {"cmsg_1": ("Add a car", 1, True)})
        # A helper of the thread does something right after the end of the turn.
        self.after(2)
        self.event("PostToolUse", agent_id="a1")
        self.assertEqual(self.working(), {"cmsg_1": ("Add a car", 2, False)})
        self.event("Stop")
        self.assertEqual(self.working(), {})

    def test_the_list_has_every_thread_but_no_thread_that_stopped_a_day_ago(self):
        self.event("UserPromptSubmit")
        self.after(24 * 60 - 1)
        self.event("UserPromptSubmit", start("cmsg_2", "Add a boat"), session="s-2")
        self.assertEqual(list(self.working()), ["cmsg_1", "cmsg_2"])
        self.after(24 * 60)
        self.event("UserPromptSubmit", start("cmsg_2", "Add a boat"), session="s-2")
        self.assertEqual(list(self.working()), ["cmsg_2"])
        self.assertFalse((self.folder / "threads/cmsg_1.json").exists())

    def test_a_damaged_file_hides_only_its_own_thread(self):
        self.event("UserPromptSubmit")
        (self.folder / "threads/cmsg_0.json").write_text('{"title": "Ad')
        self.event("UserPromptSubmit")
        self.assertEqual(list(self.working()), ["cmsg_1"])

    def test_the_main_chat_is_never_in_the_list(self):
        wake = {"type": "user", "message": {"content": '<wake><thread ts="cmsg_1"></thread></wake>'}}
        for name in ("UserPromptSubmit", "PostToolUse", "Stop"):
            self.assertEqual(self.event(name, wake), {})
        with mock.patch.object(long_threads, "size_of_this_thread", side_effect=AssertionError):
            self.assertEqual(self.event("PostToolUse", wake), {})
        self.assertFalse((self.folder / "threads").exists())

    def test_without_a_folder_and_in_another_project_nothing_happens(self):
        self.wanted["working_threads"]["folder"] = ""
        self.assertEqual(self.event("UserPromptSubmit"), {})
        self.wanted["working_threads"]["folder"] = "threads"
        long = self.wanted.pop("long_threads")
        self.assertEqual(self.event("UserPromptSubmit"), {})
        self.wanted["long_threads"] = long
        self.patch(settings, "MARK", "another-project")
        self.assertEqual(self.event("UserPromptSubmit"), {})
        self.assertFalse((self.folder / "threads").exists())

    def test_a_broken_program_reports_the_error_and_never_keeps_claude_busy(self):
        (self.folder / "threads").write_text("This is a file, so nobody can save anything inside it.")
        self.assertEqual(self.event("StopFailure"), {})
        self.assertEqual(self.event("Interrupt"), {})
        pile.SESSIONS.joinpath("s-1-works.json").unlink(missing_ok=True)
        self.assertEqual(self.event("Stop", background_tasks=[COMMAND], stop_hook_active=True), {})
        output = self.event("UserPromptSubmit")
        self.assertEqual(output["hookEventName"], "UserPromptSubmit")
        self.assertIn("broke while it wrote down which threads are working", output["additionalContext"])

    def test_claude_code_runs_the_program_at_all_five_moments(self):
        copy = self.copy_of_the_plugin(SETTINGS.replace("FOLDER", str(self.folder)))
        transcript = self.transcript(start("cmsg_1", "Add a car"))
        ends = ("Stop", "StopFailure", "Interrupt")
        for name, expected in [pair for end in ends for pair in (("UserPromptSubmit", 1), (end, 0))] + [
            ("PostToolUse", 1)
        ]:
            event = {"hook_event_name": name, "session_id": "s-1", "cwd": "/", "transcript_path": transcript}
            done = self.run_program(*self.hook_command(copy, name, -1), given=json.dumps(event))
            self.assertEqual((done.stderr, done.stdout), ("", ""))
            self.assertEqual(len(self.working()), expected)


if __name__ == "__main__":
    unittest.main()
