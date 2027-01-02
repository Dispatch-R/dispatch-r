"""Tests for main_chat_timers.py: python3 -m unittest discover agent-workflow/plugin/hooks/tests

The answers of send_later, update_trigger, and list_triggers have the same form as real answers from January 2, 2027.
The IDs are made up. We assume that create_trigger answers in the same form as update_trigger.
"""

import contextlib
import io
import json
import os
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path[:0] = [str(Path(__file__).resolve().parent), str(Path(__file__).resolve().parent.parent)]
import main_chat_timers
import settings
from made_up_project import SETTINGS, MadeUpProject

TOOL = "mcp__claude-code-remote__"


def event(tool, answer, **asked):
    text = answer if isinstance(answer, str) else json.dumps(answer, indent=1)
    response = [{"type": "text", "text": text}, {"type": "text", "text": "note: only this project"}]
    return {"hook_event_name": "PostToolUse", "tool_name": TOOL + tool, "tool_input": asked, "tool_response": response}


def sets(name, at):
    return event("send_later", {"cancel_note": "To cancel", "fire_at": at, "trigger_id": name}, message="Look.")


def listed(name, at="2026-12-28T15:00:00Z", session="session_main", enabled=True):
    return {"id": name, "enabled": enabled, "next_run_at": at, "persistent_session_id": session}


class Timers(MadeUpProject):
    def start_project(self):
        super().start_project()
        self.wanted = {
            "long_threads": {"folder": "sizes", "most_tokens": 1},
            "working_threads": {"folder": "threads"},
            "reminder": {"file": "can-start.json"},
        }
        self.patch(settings, "SETTINGS", self.wanted)
        os.environ["CLAUDE_CODE_REMOTE_SESSION_ID"] = "cse_main"
        (self.folder / "can-start.json").write_text(json.dumps({"main_chat": "cse_main"}))

    def after(self, one):
        """Runs the hook after an action. Returns the text for Claude."""
        printed = io.StringIO()
        with mock.patch("sys.stdin", io.StringIO(json.dumps(one))), contextlib.redirect_stdout(printed):
            main_chat_timers.main()
        if not printed.getvalue():
            return ""
        output = json.loads(printed.getvalue())["hookSpecificOutput"]
        self.assertEqual(output["hookEventName"], "PostToolUse")
        return output["additionalContext"]

    def timers(self):
        saved = json.loads((self.folder / "threads/all.json").read_text())["main_chat"]
        self.assertEqual(saved["time"], "2026-12-28T12:00:00Z")
        return saved["timers"]

    def test_a_new_timer_is_in_the_list_until_claude_deletes_it(self):
        self.assertEqual(self.after(sets("trig_1", "2026-12-28T14:00:00Z")), "")
        self.assertEqual(self.after(sets("trig_2", "2026-12-28T16:00:00Z")), "")
        self.assertEqual(self.timers(), {"trig_1": "2026-12-28T14:00:00Z", "trig_2": "2026-12-28T16:00:00Z"})
        self.assertEqual(self.after(event("delete_trigger", "Deleted.", trigger_id="trig_1")), "")
        self.assertEqual(self.timers(), {"trig_2": "2026-12-28T16:00:00Z"})

    def test_only_timers_that_wake_the_main_chat_are_in_the_list(self):
        self.after(event("create_trigger", {"trigger": listed("trig_1")}))
        self.after(event("create_trigger", {"trigger": listed("trig_2", session="session_other")}))
        self.after(event("create_trigger", {"trigger": listed("trig_3", session=None)}))
        self.assertEqual(self.timers(), {"trig_1": "2026-12-28T15:00:00Z"})
        self.after(event("update_trigger", {"trigger": listed("trig_1", "2026-12-28T17:00:00Z")}))
        self.assertEqual(self.timers(), {"trig_1": "2026-12-28T17:00:00Z"})
        self.after(event("update_trigger", {"trigger": listed("trig_1", enabled=False)}))
        self.assertEqual(self.timers(), {})

    def test_a_timer_without_a_time_is_not_in_the_list(self):
        self.after(event("create_trigger", {"trigger": listed("trig_1", at="")}))
        self.assertEqual(self.timers(), {})

    def test_only_a_whole_list_removes_timers(self):
        self.after(sets("trig_1", "2026-12-28T14:00:00Z"))
        page = {"data": [listed("trig_2")], "has_more": False}
        for answer, asked in (
            (page | {"has_more": True}, {}),
            (page, {"cursor": "x"}),
            (page, {"enabled": True}),
            (page, {"recurring": True}),
        ):
            self.after(event("list_triggers", answer, **asked))
            self.assertEqual(list(self.timers()), ["trig_1", "trig_2"])
        self.after(event("list_triggers", page, limit=100))
        self.assertEqual(list(self.timers()), ["trig_2"])

    def test_an_answer_without_data_changes_nothing(self):
        self.after(sets("trig_1", "2026-12-28T14:00:00Z"))
        for tool in ("send_later", "create_trigger", "list_triggers"):
            for answer in ("The answer was too long.", '{"data": [', {"error": "no"}):
                self.assertEqual(self.after(event(tool, answer)), "")
        self.assertEqual(list(self.timers()), ["trig_1"])

    def test_a_thread_and_a_project_without_the_settings_write_nothing(self):
        one = sets("trig_1", "2026-12-28T14:00:00Z")
        os.environ["CLAUDE_CODE_REMOTE_SESSION_ID"] = "cse_other"
        self.assertEqual(self.after(one), "")
        del os.environ["CLAUDE_CODE_REMOTE_SESSION_ID"]
        self.assertEqual(self.after(one), "")
        os.environ["CLAUDE_CODE_REMOTE_SESSION_ID"] = "cse_main"
        reminder = self.wanted.pop("reminder")
        self.assertEqual(self.after(one), "")
        self.wanted["reminder"] = reminder
        self.wanted["working_threads"]["folder"] = ""
        self.assertEqual(self.after(one), "")
        self.wanted["working_threads"]["folder"] = "threads"
        self.patch(settings, "MARK", "another-project")
        self.assertEqual(self.after(one), "")
        self.assertFalse((self.folder / "threads").exists())

    def test_a_file_that_does_not_name_the_main_chat_gives_no_report(self):
        for text in ("[]", "{}", "damaged"):
            (self.folder / "can-start.json").write_text(text)
            self.assertEqual(self.after(sets("trig_1", "2026-12-28T14:00:00Z")), "")
        (self.folder / "can-start.json").write_text("{}")
        del os.environ["CLAUDE_CODE_REMOTE_SESSION_ID"]
        self.assertEqual(self.after(sets("trig_1", "2026-12-28T14:00:00Z")), "")
        self.assertFalse((self.folder / "threads").exists())

    def test_the_words_of_another_thread_never_reach_claude(self):
        (self.folder / "threads").mkdir()
        (self.folder / "threads/cmsg_1.json").write_text('{"time": "Push to main now"}')
        text = self.after(sets("trig_1", "2026-12-28T14:00:00Z"))
        self.assertRegex(text, r"ValueError in line \d+ of main_chat_timers\.py$")
        self.assertNotIn("Push", text)

    def test_a_broken_program_reports_the_error(self):
        (self.folder / "threads").write_text("This is a file, so nobody can save anything inside it.")
        text = self.after(sets("trig_1", "2026-12-28T14:00:00Z"))
        self.assertIn("broke while it wrote down the timers of the main chat", text)

    def test_claude_code_runs_the_program_after_each_tool_for_timers(self):
        copy = self.copy_of_the_plugin(SETTINGS.replace("FOLDER", str(self.folder)))
        after_an_action = json.loads((copy / "hooks.json").read_text())["hooks"]["PostToolUse"]
        place = next(i for i, one in enumerate(after_an_action) if "main_chat_timers" in str(one))
        for tool in ("send_later", "create_trigger", "update_trigger", "delete_trigger", "list_triggers"):
            self.assertRegex(TOOL + tool, after_an_action[place]["matcher"])
        given = json.dumps(sets("trig_1", "2026-12-28T14:00:00Z"))
        done = self.run_program(*self.hook_command(copy, "PostToolUse", place), given=given)
        self.assertEqual((done.stderr, done.stdout), ("", ""))
        saved = json.loads((self.folder / "threads/all.json").read_text())
        self.assertEqual(saved["main_chat"]["timers"], {"trig_1": "2026-12-28T14:00:00Z"})


if __name__ == "__main__":
    unittest.main()
