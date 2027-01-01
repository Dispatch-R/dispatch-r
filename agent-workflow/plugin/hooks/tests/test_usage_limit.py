"""Tests for usage_limit.py: python3 -m unittest discover agent-workflow/plugin/hooks/tests

The function `report` makes an answer of list_events. It has the same fields as a real answer from January 1, 2027.
"""

import contextlib
import io
import json
import os
import sys
import threading
import unittest
from datetime import UTC, datetime, timedelta
from pathlib import Path
from unittest import mock

sys.path[:0] = [str(Path(__file__).resolve().parent), str(Path(__file__).resolve().parent.parent)]
import check_call
import pile
import settings
import show_notes
import usage_limit
from made_up_project import SETTINGS, MadeUpProject

LIST, LATER = "mcp__claude-code-remote__list_events", "mcp__claude-code-remote__send_later"
NOW = datetime(2026, 12, 28, 12, tzinfo=UTC)
RESET = NOW + timedelta(hours=2)
WEEK_RESET = NOW + timedelta(days=3)
HOUR = timedelta(hours=1)
MINUTE = timedelta(minutes=1)


def window(**facts):
    return facts


def report(time, five_hours, week, resets=RESET):
    windows = {"seven_day": window(resetsAt=WEEK_RESET.timestamp(), status="allowed", utilization=week)}
    if five_hours is not None:
        windows["five_hour"] = window(resetsAt=resets.timestamp(), status="allowed", utilization=five_hours)
    info = {"rate_limit_info": {"rateLimitType": "five_hour", "unifiedWindows": windows}}
    return {
        "created_at": f"{time:%Y-%m-%dT%H:%M:%S}.575808Z",
        "rate_limit_event": {"internal_anthropic_catchall": info},
    }


class Limits(MadeUpProject):
    def start_project(self):
        super().start_project()
        self.now = NOW
        self.patch(pile, "now", lambda: self.now)
        self.patch(usage_limit.random, "randint", lambda least, _most: least)
        self.patch(settings, "CHECK_REVIEWERS", False)
        self.usage = self.folder / "work" / "usage"
        self.settings(str(self.usage.relative_to(self.folder)))

    def settings(self, folder):
        usage = {"folder": folder, "five_hours": 80, "week": 95}
        self.patch(settings, "SETTINGS", {"files": str(self.folder), "usage": usage})

    def output(self, program, event):
        printed = io.StringIO()
        with (
            mock.patch("sys.stdin", io.StringIO(json.dumps({"cwd": "/"} | event))),
            mock.patch("sys.argv", ["x", "x", "hook"]),
            contextlib.redirect_stdout(printed),
        ):
            program.main()
        return json.loads(printed.getvalue())["hookSpecificOutput"] if printed.getvalue() else {}

    def start(self, session="s-1", tool="Agent", **fields):
        """Starts an agent. Returns the refusal, or an empty text if the agent may start."""
        event = {"session_id": session, "tool_name": tool, "tool_input": {"prompt": "Look."}} | fields
        self.started = self.output(check_call, event)
        self.assertNotIn("broke", self.started.get("additionalContext", ""))
        return self.started.get("permissionDecisionReason", "")

    def after(self, tool, given, answer, session="s-1", **fields):
        event = {"hook_event_name": "PostToolUse", "session_id": session, "tool_name": tool, "tool_input": given}
        response = [{"type": "text", "text": answer}]
        output = self.output(usage_limit, event | {"tool_response": response} | fields)
        self.assertEqual(output.get("hookEventName", "PostToolUse"), "PostToolUse")
        return output.get("additionalContext", "")

    def look(self, *reports, session="s-1", has_more=False):
        answer = json.dumps({"ccr": {"data": list(reports), "has_more": has_more}}) + "\nnote: this page ends early."
        return self.after(LIST, {"session_id": "s"}, answer, session)

    def use(self, five_hours, week=0.1, resets=RESET):
        self.assertEqual(self.look(report(self.now, five_hours, week, resets), session="other"), "")

    def set_timer(self, at, session="s-1", answer='{"trigger":{"id":"trig_01Abc"}}'):
        self.after(LATER, {"at": at, "message": "x"}, answer, session)

    def end_turn(self, session="s-1", **fields):
        output = self.output(usage_limit, {"hook_event_name": "Stop", "session_id": session} | fields)
        self.assertEqual(output.get("hookEventName", "Stop"), "Stop")
        return output.get("additionalContext", "")

    def times(self, session="s-1"):
        return [self.record(session)[one]["at"] for one in ("first", "backup")]

    def record(self, session="s-1"):
        return json.loads((self.usage / "waiting" / f"{session}.json").read_text())

    def wait_with_timers(self, session="s-1"):
        self.assertIn("Please wait", self.start(session))
        for number, at in enumerate(self.times(session)):
            self.set_timer(at, session, f'{{"id":"trig_{session}_{number}"}}'.replace("-", "_"))

    def log(self, session="s-1"):
        lines = (self.usage / "log" / f"{session}.tsv").read_text().splitlines()
        return [line.split("\t") for line in lines]


class BeforeAnAgent(Limits):
    def test_an_agent_starts_if_both_limits_have_room(self):
        self.use(0.80, 0.95)
        self.assertEqual(self.start(), "")
        self.assertEqual(self.started, {})

    def test_a_full_five_hour_limit_names_the_time_and_both_timers(self):
        self.use(0.81)
        for tool in ("Agent", "Task"):
            refusal = self.start(tool=tool)
            self.assertIn("The 5-hour usage limit is 81% used. Please wait until 14:01 UTC on December 28", refusal)
            self.assertIn('send_later with at "2026-12-28T14:01:00Z"', refusal)
            self.assertIn('send_later with at "2026-12-28T19:01:00Z"', refusal)
            program = Path(usage_limit.__file__).resolve()
            self.assertIn(f'`python3 -B {program} start-anyway "THE WORDS OF THE OWNER"`', refusal)

    def test_a_full_week_waits_until_the_week_ends(self):
        self.use(0.99, 0.96)
        self.assertIn("The weekly usage limit is 96% used. Please wait until 12:01 UTC on December 31", self.start())
        self.assertEqual(self.times(), ["2026-12-31T12:01:00Z", "2026-12-31T17:01:00Z"])

    def test_an_agent_that_runs_can_start_another_agent(self):
        self.use(0.99)
        self.assertEqual(self.start(agent_id="a-1"), "")

    def test_without_a_folder_in_the_settings_every_agent_starts(self):
        self.use(0.99)
        self.settings("")
        self.assertEqual(self.start(), "")
        self.assertEqual(self.end_turn(), "")

    def test_a_call_that_breaks_another_rule_gets_no_time(self):
        self.use(0.99)
        self.patch(settings, "CHECK_REVIEWERS", True)
        refusal = self.start(tool_input={"prompt": "Look.", "subagent_type": "reviewer"})
        self.assertIn("write-review-brief.py", refusal)
        self.assertFalse((self.usage / "waiting").exists())

    def test_the_start_of_a_thread_is_not_an_agent(self):
        self.use(0.99)
        self.assertEqual(self.start(tool=check_call.START_THREAD), "")

    def test_a_limit_that_has_ended_is_not_full(self):
        self.use(0.99)
        self.now = RESET
        self.look(session="s-1")
        self.assertEqual(self.start(), "")

    def test_the_owner_can_let_an_agent_start_for_an_hour(self):
        self.use(0.99)
        self.wait_with_timers()
        with mock.patch("sys.argv", ["usage_limit.py", "start-anyway", "Yes, start it."]):
            printed = io.StringIO()
            with contextlib.redirect_stdout(printed):
                usage_limit.main()
        self.assertIn("trig_s_1_0, trig_s_1_1", printed.getvalue())
        self.assertIn("until 13:00 UTC", printed.getvalue())
        self.assertEqual(self.log()[-1][1:], ["allowed by the owner", "Yes, start it."])
        self.now += HOUR - MINUTE
        self.assertEqual(self.start(), "")
        self.assertEqual(self.end_turn(), "")
        self.now += MINUTE
        self.assertIn("Please wait", self.start())

    def test_a_damaged_file_never_stops_an_agent(self):
        self.use(0.99)
        (self.usage / "reading.json").write_text('{"limits": {"five_hour": {}}}')
        output = self.output(check_call, {"session_id": "s-1", "tool_name": "Agent", "tool_input": {"prompt": "Look."}})
        self.assertNotIn("permissionDecision", output)
        self.assertIn("plugin broke", output["additionalContext"])


class LookingUpTheUsage(Limits):
    def test_an_old_reading_has_to_be_renewed_first(self):
        self.assertIn("Call the tool list_events", self.start())
        self.use(0.10)
        self.now += HOUR
        self.assertEqual(self.start(), "")
        self.now += MINUTE
        self.assertIn("Call the tool list_events", self.start())

    def test_a_thread_that_cannot_look_up_the_usage_can_start_its_agent_later(self):
        # A thread can start several agents at once. None of them starts before the thread could look.
        for _ in range(3):
            self.assertIn("If you cannot use this tool, wait a minute", self.start())
        self.now += MINUTE
        self.assertEqual(self.start(), "")
        self.assertIn("nobody has looked up the usage", self.started["additionalContext"])
        self.now += HOUR
        self.assertIn("Call the tool list_events", self.start())
        self.assertIn("Call the tool list_events", self.start())

    def test_an_old_reading_that_is_full_still_counts(self):
        self.use(0.90)
        self.now = RESET - MINUTE
        self.assertIn("90% used", self.start())

    def test_an_answer_without_a_new_reading_does_not_stop_the_thread_for_ever(self):
        self.assertEqual(self.look(), "")
        self.assertEqual(self.start(), "")
        self.assertIn("Call the tool list_events", self.start("s-2"))
        self.now += HOUR + MINUTE
        self.assertIn("Call the tool list_events", self.start())

    def test_a_page_without_a_report_asks_for_the_page_before(self):
        self.look(has_more=True)
        self.assertIn("first_id from the answer as before_id", self.start())
        # claude.ai leaves out `data` if no event on the page fits.
        self.after(LIST, {}, json.dumps({"ccr": {"has_more": True, "first_id": "a", "last_id": "b"}}))
        self.assertIn("Call the tool list_events", self.start())
        self.look(report(NOW - 2 * HOUR, 0.5, 0.1), has_more=True)
        self.assertEqual(self.start(), "")

    def test_the_newest_report_wins(self):
        self.look(report(NOW - MINUTE, 0.5, 0.1), report(NOW, 0.9, 0.1), report(NOW - HOUR, 0.4, 0.1))
        self.look(report(NOW - HOUR, 0.3, 0.1))
        self.assertIn("90% used", self.start())
        self.assertEqual([line[1] for line in self.log()], ["usage", "waits"])

    def test_a_report_without_the_five_hours_still_has_the_week(self):
        self.look(report(NOW, None, 0.97))
        self.assertIn("weekly usage limit is 97%", self.start())

    def test_a_new_form_of_the_report_is_reported(self):
        self.assertIn("in a new form", self.look({"created_at": "2026-12-28T12:00:00Z", "rate_limit_event": {}}))

    def test_an_answer_without_json_counts_as_a_look(self):
        self.assertEqual(self.after(LIST, {}, "Nothing here."), "")
        self.assertEqual(self.start(), "")


class Places(Limits):
    def places(self, count):
        """Returns how many minutes after the reset each of several threads wakes up, in the order of their calls."""
        self.use(0.9)
        found = []
        for number in range(count):
            self.start(f"t-{number}")
            at = datetime.fromisoformat(self.times(f"t-{number}")[0])
            # The tests always add one minute in place of a few random minutes.
            found.append((at - MINUTE - RESET) / MINUTE)
        return found

    def test_each_thread_gets_the_middle_of_the_widest_gap(self):
        self.assertEqual(self.places(6), [0, 150, 75, 225, 37, 187])

    def test_ten_threads_fit_into_the_five_hours(self):
        places = sorted(self.places(10))
        gaps = [after - before for before, after in zip(places, [*places[1:], 300], strict=True)]
        self.assertGreaterEqual(min(gaps), 18)
        self.assertLessEqual(max(gaps), 38)

    def test_the_second_times_are_spread_too(self):
        self.places(3)
        second = [self.times(f"t-{number}")[1] for number in range(3)]
        self.assertEqual(second, ["2026-12-28T19:01:00Z", "2026-12-28T21:31:00Z", "2026-12-28T20:16:00Z"])

    def test_a_new_thread_avoids_the_second_times_of_others(self):
        self.places(1)
        self.now = RESET + HOUR
        self.use(0.9, resets=RESET + 5 * HOUR)
        self.start("new")
        self.assertEqual(self.times("new")[0], "2026-12-28T21:31:00Z")

    def test_a_reset_that_moves_later_does_not_wake_two_threads_together(self):
        self.places(1)
        self.now += MINUTE
        self.use(0.9, resets=RESET + 3 * MINUTE)
        self.start("new")
        self.assertEqual(self.times("new")[0], "2026-12-28T16:31:00Z")

    def test_a_time_never_moves(self):
        self.use(0.9)
        self.start()
        before = self.times()
        self.start("s-2")
        self.now += MINUTE
        self.start()
        self.assertEqual(self.times(), before)


class Timers(Limits):
    def test_a_turn_ends_with_a_reminder_until_both_timers_are_set(self):
        self.use(0.9)
        self.assertEqual(self.end_turn(), "")
        self.start()
        first, second = self.times()
        self.assertIn(first, self.end_turn())
        self.set_timer(first)
        self.assertNotIn(first, self.end_turn())
        self.assertIn(second, self.end_turn())
        self.set_timer(second, answer="The server did not answer.")
        self.assertIn(second, self.end_turn())
        self.set_timer("2026-12-28T12:00:00Z")
        self.set_timer("tomorrow")
        self.assertIn(second, self.end_turn())
        self.set_timer(second.replace("Z", "+00:00"))
        self.assertEqual(self.end_turn(), "")

    def test_the_end_after_a_hook_is_always_silent(self):
        self.use(0.9)
        self.start()
        self.assertEqual(self.end_turn(stop_hook_active=True), "")

    def test_a_refusal_asks_only_for_missing_timers(self):
        self.use(0.9)
        self.wait_with_timers()
        refusal = self.start()
        self.assertIn("End your turn.", refusal)
        self.assertNotIn("send_later", refusal)

    def test_an_agent_that_starts_makes_the_timers_needless(self):
        self.use(0.9)
        self.wait_with_timers()
        self.now = RESET + MINUTE
        self.use(0.0, resets=RESET + 5 * HOUR)
        self.assertEqual(self.start(), "")
        self.assertIn("trig_s_1_0, trig_s_1_1", self.started["additionalContext"])
        self.assertEqual(self.log()[-1][1:], ["started", "waited since", "2026-12-28T12:00:00Z"])
        self.assertEqual(self.end_turn(), "")
        self.assertEqual(self.start(), "")
        self.assertEqual(self.started, {})

    def test_without_room_at_the_first_time_the_thread_waits_for_the_second(self):
        self.use(0.9)
        self.wait_with_timers()
        before = self.times()
        self.now = RESET + MINUTE
        self.use(0.9, resets=RESET + 5 * HOUR)
        refusal = self.start()
        self.assertIn("Please wait until 19:01 UTC", refusal)
        self.assertIn("End your turn.", refusal)
        self.assertEqual(self.times(), before)

    def test_without_room_at_the_second_time_the_thread_gets_new_times(self):
        self.use(0.9)
        self.wait_with_timers()
        self.now = RESET + 5 * HOUR + MINUTE
        self.use(0.9, resets=RESET + 10 * HOUR)
        self.assertIn("2026-12-29T00:01:00Z", self.start())

    def test_timers_that_the_limit_held_back_do_not_start_all_agents_at_once(self):
        self.use(0.9)
        self.wait_with_timers("s-0")
        self.wait_with_timers()
        self.assertEqual(self.times()[0], "2026-12-28T16:31:00Z")
        self.now = RESET + 5 * HOUR
        self.use(0.0, resets=RESET + 10 * HOUR)
        self.assertIn("Your first timer came too late", self.start())
        self.assertIn("Please wait until 21:31 UTC", self.start())
        self.now = datetime.fromisoformat(self.times()[1])
        self.use(0.1, resets=RESET + 10 * HOUR)
        self.assertEqual(self.start(), "")

    def test_two_runs_never_save_a_timer_at_the_same_moment(self):
        self.use(0.9)
        self.start()
        other = threading.Thread(target=self.set_timer, args=(self.times()[0], "s-1", '{"id":"trig_1"}'))
        with show_notes.locked(usage_limit.lock_of_timers("s-1")):
            other.start()
            other.join(0.5)
            self.assertEqual(self.record()["first"]["timer"], "")
        other.join()
        self.assertEqual(self.record()["first"]["timer"], "trig_1")

    def test_a_thread_that_woke_up_on_time_was_not_held_back(self):
        self.use(0.9)
        self.wait_with_timers("s-0")
        self.wait_with_timers()
        self.now = datetime.fromisoformat(self.times()[0]) - MINUTE
        self.end_turn()
        self.assertNotIn("woke", self.record())
        self.now += MINUTE
        self.end_turn()
        self.now += HOUR
        self.end_turn()
        self.assertEqual(self.record()["woke"], self.times()[0])
        self.now = RESET + 5 * HOUR
        self.use(0.0, resets=RESET + 10 * HOUR)
        self.assertEqual(self.start(), "")

    def test_a_thread_that_the_limit_held_back_did_not_wake_up_on_time(self):
        self.use(0.9)
        self.wait_with_timers("s-0")
        self.wait_with_timers()
        self.now = RESET + 5 * HOUR
        self.use(0.0, resets=RESET + 10 * HOUR)
        self.end_turn()
        self.assertIn("Your first timer came too late", self.start())

    def test_a_window_that_begins_just_after_the_first_time_holds_nothing_back(self):
        self.use(0.9)
        self.wait_with_timers()
        self.now = RESET + 31 * MINUTE
        self.use(0.0, resets=self.now + 5 * HOUR)
        self.assertEqual(self.start(), "")

    def test_a_thread_can_forget_the_agent(self):
        self.use(0.9)
        self.start()
        self.assertIn("forget", self.end_turn())
        with mock.patch("sys.argv", ["usage_limit.py", "forget"]), contextlib.redirect_stdout(io.StringIO()) as printed:
            usage_limit.main()
        self.assertEqual(printed.getvalue(), "No timer is left to delete.\n")
        self.assertEqual(self.end_turn(), "")
        self.assertEqual(self.log()[-1][1], "forget")

    def test_a_command_outside_of_a_session_stops(self):
        del os.environ["CLAUDE_CODE_SESSION_ID"]
        with mock.patch("sys.argv", ["usage_limit.py", "forget"]), self.assertRaises(SystemExit) as stop:
            usage_limit.main()
        self.assertIn("Run this command inside a Claude Code session.", stop.exception.code)

    def test_a_command_needs_a_name(self):
        wrong = contextlib.redirect_stderr(io.StringIO())
        with mock.patch("sys.argv", ["usage_limit.py"]), wrong as printed, self.assertRaises(SystemExit):
            usage_limit.main()
        self.assertIn("arguments are required: command", printed.getvalue())


class Hook(Limits):
    def test_the_command_in_hooks_json_runs_the_program(self):
        written = SETTINGS.replace("FOLDER", str(self.folder)).replace('folder = "usage"', 'folder = "work"')
        copy = self.copy_of_the_plugin(written)
        answer = json.dumps({"ccr": {"data": [report(NOW, 0.5, 0.1)]}})
        event = {"hook_event_name": "PostToolUse", "session_id": "s-1", "tool_name": LIST, "tool_input": {}}
        given = json.dumps(event | {"tool_response": [{"type": "text", "text": answer}]})
        done = self.run_program(*self.hook_command(copy, "PostToolUse", place=1), given=given)
        self.assertEqual((done.stdout, done.stderr), ("", ""))
        reading = json.loads((self.folder / "work" / "reading.json").read_text())
        self.assertEqual(reading["limits"]["five_hour"], {"used": 50, "resets": "2026-12-28T14:00:00Z"})

    def test_the_hook_does_nothing_in_another_project(self):
        (self.folder / "mounts").write_text("another folder")
        self.look(report(NOW, 0.9, 0.1))
        self.assertFalse(self.usage.exists())

    def test_an_error_is_reported_once_an_hour_and_never_twice_in_a_turn(self):
        self.use(0.9)
        self.start()
        (self.usage / "waiting" / "s-1.json").write_text('{"first": {}, "backup": {}}')
        self.assertEqual(self.end_turn(stop_hook_active=True), "")
        self.assertIn("broke while it checked the usage limits", self.end_turn())
        self.assertEqual(self.end_turn(), "")


if __name__ == "__main__":
    unittest.main()
