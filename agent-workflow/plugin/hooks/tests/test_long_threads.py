"""Tests for long_threads.py: python3 -m unittest discover agent-workflow/plugin/hooks/tests

The messages have the same form as real messages from January 1, 2027.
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
import check_call
import long_threads
import pile
import settings
from made_up_project import NOW, SETTINGS, MadeUpProject

WAKE = '<wake reason="{}"><thread ts="{}"><message trigger="true" {}>Hello</message></thread></wake>'
PERSON = 'from="human" trust="principal" author="Alex"'
AGENT = 'from="agent" trust="relay"'


def message(text):
    return {"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}


def request(tokens, **fields):
    usage = {"input_tokens": 2, "cache_read_input_tokens": tokens - 102, "cache_creation_input_tokens": 100}
    return {"type": "assistant", "message": {"content": [], "usage": usage}} | fields


START = message('Thread title: "Add a car"\n' + WAKE.format("spawn", "cmsg_1", AGENT))


class LongThreads(MadeUpProject):
    def start_project(self):
        super().start_project()
        self.now = NOW
        self.patch(pile, "now", lambda: self.now)
        self.patch(settings, "DECIDE", "python3 /x/costs.py")
        wanted = {"folder": "sizes", "most_tokens": 200000}
        self.patch(settings, "SETTINGS", {"files": str(self.folder), "long_threads": wanted})
        os.environ["CLAUDE_CODE_REMOTE_SESSION_ID"] = "cse_1"

    def output(self, program, event):
        printed = io.StringIO()
        event = {"session_id": "s-1", "cwd": "/"} | event
        with mock.patch("sys.stdin", io.StringIO(json.dumps(event))), contextlib.redirect_stdout(printed):
            program.main()
        return json.loads(printed.getvalue())["hookSpecificOutput"] if printed.getvalue() else {}

    def turn(self, *entries, name="Stop", **fields):
        event = {"hook_event_name": name, "transcript_path": self.transcript(*entries)} | fields
        return self.output(long_threads, event).get("additionalContext", "")

    def size(self, thread="cmsg_1"):
        file = self.folder / "sizes" / f"{thread}.json"
        return json.loads(file.read_text()) if file.exists() else None

    def send(self, thread="cmsg_1", text="Add a boat too.", session="s-1"):
        """Sends a message to a thread. Returns the refusal, or an empty text if the message goes through."""
        call = {"thread_id": thread, "text": text, "context_message_ids": ["cmsg_9"]}
        event = {"session_id": session, "tool_name": long_threads.MESSAGE_THREAD, "tool_input": call}
        output = self.output(check_call, event)
        self.assertNotIn("additionalContext", output)
        return output.get("permissionDecisionReason", "")

    def log(self, session="s-1"):
        lines = (self.folder / f"sizes/log/{session}.tsv").read_text().splitlines()
        return [line.split("\t")[1:] for line in lines]

    def test_the_end_of_a_turn_saves_the_length(self):
        helper = request(900000, isSidechain=True)
        self.assertEqual(self.turn(START, request(100000), request(250000), helper), "")
        size = {"session": "cse_1", "tokens": 250000, "most": 250000, "time": "2026-12-28T12:00:00Z"}
        self.assertEqual(self.size(), size | {"topic": "Add a car"})

    def test_claude_code_can_keep_a_message_in_a_queue(self):
        first = {"type": "queue-operation", "content": START["message"]["content"][0]["text"]}
        self.turn(first, request(7000))
        self.assertEqual((self.size()["tokens"], self.size()["topic"]), (7000, "Add a car"))

    def test_a_shortened_conversation_keeps_its_greatest_length(self):
        self.turn(START, request(250000))
        self.turn(START, request(30000))
        self.assertEqual((self.size()["tokens"], self.size()["most"]), (30000, 250000))
        self.assertIn("250,000 tokens", self.send())

    def test_the_main_chat_never_saves_its_length_for_a_thread(self):
        self.turn(START, request(1000))
        os.environ["CLAUDE_CODE_REMOTE_SESSION_ID"] = "cse_main"
        for thread in ("cmsg_1", "cmsg_2"):
            wake = message(WAKE.format("thread-message", thread, AGENT))
            self.assertEqual(self.turn(wake, request(400000)), "")
        self.assertEqual(self.size()["tokens"], 1000)
        self.assertIsNone(self.size("cmsg_2"))
        self.assertEqual(self.turn(message("Hello"), request(400000)), "")

    def test_a_thread_on_a_new_computer_still_knows_its_id(self):
        self.turn(START, request(1000))
        self.turn(message(WAKE.format("mention", "cmsg_1", PERSON)), request(210000))
        self.assertEqual((self.size()["tokens"], self.size()["topic"]), (210000, "Add a car"))

    def test_the_result_of_a_tool_can_name_another_thread(self):
        result = {"type": "tool_result", "content": [{"type": "text", "text": '<thread ts="cmsg_7">'}]}
        self.turn(START, {"type": "user", "message": {"content": [result]}}, request(1000))
        self.assertEqual(self.size()["tokens"], 1000)
        self.assertIsNone(self.size("cmsg_7"))

    def test_a_strange_line_in_the_transcript_does_no_harm(self):
        file = self.transcript(START, {"type": "user"}, request(5000))
        first, *others = Path(file).read_text().splitlines()
        Path(file).write_text("\n".join([first, '{"type": "assis', *others, '{"type": "assis']))
        event = {"hook_event_name": "Stop", "transcript_path": file}
        self.assertEqual(self.output(long_threads, event), {})
        self.assertEqual(self.size()["tokens"], 5000)

    def test_a_message_to_a_long_thread_goes_through_the_second_time(self):
        self.turn(START, request(200001))
        refusal = self.send()
        self.assertIn('The thread "Add a car" has had a conversation of 200,001 tokens', refusal)
        self.assertIn("send the same message again within 10 minutes", refusal)
        self.assertIn("python3 /x/costs.py decide --help", refusal)
        self.assertIn("python3 /x/costs.py change TITLE --thread new", refusal)
        self.assertIn("If the new thread needs no handoff note, use --nothing-before", refusal)
        self.now += timedelta(minutes=10)
        self.assertEqual(self.send(), "")
        self.assertEqual(self.log(), [["asked", "cmsg_1", "Add a boat too."], ["sent", "cmsg_1", "Add a boat too."]])

        self.now += timedelta(minutes=1)
        self.assertIn("Add a car", self.send(text="Now add a plane."))

    def test_a_refusal_counts_only_for_ten_minutes_and_for_one_thread(self):
        self.turn(START, request(300000))
        other = message(WAKE.format("spawn", "cmsg_2", AGENT) + '\nThread title: "Add a ship"')
        self.turn(other, request(300000))
        self.assertIn("Add a car", self.send())
        self.now += timedelta(minutes=1)
        self.assertIn("Add a ship", self.send("cmsg_2"))
        self.assertIn("Add a car", self.send(session="s-2"))
        self.now += timedelta(minutes=10)
        self.assertIn("Add a car", self.send())

    def test_each_message_gets_its_own_question(self):
        self.turn(START, request(300000))
        self.assertIn("Add a car", self.send(text="Add a boat."))
        self.assertIn("Add a car", self.send(text="Add a plane."))
        self.now += timedelta(minutes=5)
        self.assertIn("Add a car", self.send(text="Add a whole harbor."))
        self.assertEqual(self.send(text="Add a boat."), "")
        self.assertEqual(self.send(text="Add a plane."), "")
        self.assertEqual([what for what, *_ in self.log()], ["asked"] * 3 + ["sent"] * 2)

    def test_a_message_to_a_short_or_unknown_thread_goes_through(self):
        self.turn(START, request(200000))
        self.assertEqual(self.send(), "")
        self.assertEqual(self.send("cmsg_5"), "")
        self.assertEqual(self.send("../words"), "")

    def test_the_check_is_off_without_a_folder(self):
        self.turn(START, request(300000))
        self.patch(settings, "SETTINGS", {"files": str(self.folder)})
        self.assertEqual(self.send(), "")
        self.assertEqual(self.turn(START, request(1)), "")
        self.assertEqual(self.size()["tokens"], 300000)

    def test_a_refusal_without_a_command_for_decisions(self):
        self.turn(START, request(300000))
        self.patch(settings, "DECIDE", "")
        self.assertNotIn("First save the decision", self.send())

    def test_if_the_check_breaks_the_message_goes_through(self):
        (self.folder / "sizes").mkdir()
        (self.folder / "sizes/cmsg_1.json").write_text('{"most": "many"}')
        call = {"tool_name": long_threads.MESSAGE_THREAD, "tool_input": {"thread_id": "cmsg_1", "text": "Yes."}}
        output = self.output(check_call, call)
        self.assertNotIn("permissionDecision", output)
        self.assertIn("plugin broke", output["additionalContext"])

    def test_a_person_who_writes_in_a_long_thread(self):
        long = (START, request(300000))
        prompt = WAKE.format("mention", "cmsg_1", PERSON)
        reminder = self.turn(*long, name="UserPromptSubmit", prompt=prompt)
        self.assertIn("This thread has had a conversation of 300,000 tokens", reminder)
        self.assertIn("If the person wants the new work in this thread, do it here.", reminder)
        self.assertIsNone(self.size())

        from_agent = WAKE.format("relay", "cmsg_1", AGENT)
        self.assertEqual(self.turn(*long, name="UserPromptSubmit", prompt=from_agent), "")
        self.assertEqual(self.turn(START, request(900), name="UserPromptSubmit", prompt=prompt), "")
        main_chat = message(prompt)
        self.assertEqual(self.turn(main_chat, request(300000), name="UserPromptSubmit", prompt=prompt), "")

    def test_a_person_who_writes_first_on_a_new_computer(self):
        self.turn(START, request(300000))
        prompt = WAKE.format("mention", "cmsg_1", PERSON)
        self.assertIn("300,000 tokens", self.turn(name="UserPromptSubmit", prompt=prompt))

    def test_a_broken_program_reports_the_error_once(self):
        (self.folder / "sizes").write_text("This is a file, so nobody can save anything inside it.")
        self.assertIn("broke while it measured the conversation", self.turn(START, request(1)))
        self.assertEqual(self.turn(START, request(1)), "")

    def test_a_broken_program_never_keeps_claude_busy(self):
        (self.folder / "sizes").write_text("This is a file, so nobody can save anything inside it.")
        self.assertEqual(self.turn(START, request(1), stop_hook_active=True), "")

    def test_an_event_that_the_program_cannot_read(self):
        printed = io.StringIO()
        with mock.patch("sys.stdin", io.StringIO("no JSON")), contextlib.redirect_stdout(printed):
            long_threads.main()
        output = json.loads(printed.getvalue())["hookSpecificOutput"]
        self.assertEqual(output["hookEventName"], "Stop")
        self.assertIn("broke while it measured", output["additionalContext"])

    def test_another_project_gets_nothing(self):
        self.patch(settings, "MARK", "another-project")
        self.assertEqual(self.turn(START, request(300000)), "")
        self.assertIsNone(self.size())

    def test_claude_code_runs_the_program_at_the_end_of_a_turn_and_after_a_message(self):
        text = SETTINGS.replace("FOLDER", str(self.folder))
        copy = self.copy_of_the_plugin(text)
        transcript = self.transcript(START, request(300000))
        event = {"session_id": "s-1", "cwd": "/", "transcript_path": transcript}
        prompt = {"hook_event_name": "UserPromptSubmit", "prompt": WAKE.format("mention", "cmsg_1", PERSON)}
        for more, name, place, expected in (
            ({"hook_event_name": "Stop"}, "Stop", 1, ""),
            (prompt, prompt["hook_event_name"], 1, "300,000"),
        ):
            done = self.run_program(*self.hook_command(copy, name, place), given=json.dumps(event | more))
            self.assertEqual(done.stderr, "")
            self.assertIn(expected, done.stdout)
        self.assertEqual(self.size()["most"], 300000)


if __name__ == "__main__":
    unittest.main()
