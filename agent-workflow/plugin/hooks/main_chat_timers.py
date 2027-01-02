"""Writes down when the main chat of a project wakes up by itself, so that a page can show it.

The main chat is the chat in which the coordinator works. Between two messages it sleeps, and only a message or a timer
wakes it up. If the owner can see the time of the next timer, the owner can decide to write a message sooner.

Claude Code (https://claude.com/product/claude-code) runs this program after Claude sets, changes, deletes, or lists
timers. The program keeps the time of each timer of the main chat in `main-chat.json`, in the folder of
working_threads.py. That program then copies the timers into its list, `all.json`, so a page still reads only one file:

    "main_chat": {
        "time": "2026-12-28T12:00:00Z",                    when the program last saved the timers
        "timers": {"trig_1": "2026-12-28T14:00:00Z"}}      when each timer goes off

A timer that went off stays in the list until the next change, so a page has to leave out every timer whose time has
passed. The list can lack a timer that was set in another way, such as a reminder for a thread. For this reason, the main
chat can wake up before the first time in the list. A timer that repeats keeps its old time until Claude lists the timers
again.
"""

import json
import os
import re
import sys
from pathlib import Path

# hooks.json starts Python (https://www.python.org/) with -I. Python then looks for our other programs only in the
# folders that this line adds.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import pile
import settings
import show_notes
import usage_limit
import working_threads


def is_main_chat(session):
    """Returns whether a session is the main chat. The file that remind.py describes names the main chat."""
    name = settings.SETTINGS.get("reminder", {}).get("file")
    listed = show_notes.saved_in(settings.FILES / name) if name else {}
    # If the file is damaged, remind.py reports the problem in the main chat.
    return session is not None and isinstance(listed, dict) and listed.get("main_chat") == session


def short(session):
    """Returns a session ID without its prefix, because the same session can have the IDs cse_1 and session_1."""
    return session.rpartition("_")[2]


def data_in(text):
    """Returns the data in the answer of a tool. If the answer has no data, returns an empty dictionary."""
    # Claude Code can replace a long answer with a sentence. The timers then stay as they are until the next answer.
    start = re.search(r"^\s*(?=\{)", text, flags=re.MULTILINE)
    try:
        return json.JSONDecoder().raw_decode(text, start.end())[0] if start else {}
    except ValueError:
        return {}


def changed(timers, event, session):
    """Returns the timers of the main chat after an action of Claude."""
    asked, answer = event["tool_input"], data_in(show_notes.all_texts(event.get("tool_response")))
    tool = event["tool_name"].rpartition("__")[2]
    if tool == "delete_trigger":
        return {name: at for name, at in timers.items() if name != asked["trigger_id"]}
    if tool == "send_later":
        return timers | ({answer["trigger_id"]: answer["fire_at"]} if "fire_at" in answer else {})

    if tool == "list_triggers":
        found = answer.get("data", [])
        # If Claude did not ask for every timer, a timer that is not in the answer can still exist.
        if "data" in answer and not answer.get("has_more") and not set(asked) & {"cursor", "enabled", "recurring"}:
            timers = {}
    else:
        found = [answer["trigger"]] if "trigger" in answer else []
    timers = {name: at for name, at in timers.items() if name not in [one["id"] for one in found]}
    for one in found:
        wakes_up = one.get("persistent_session_id")
        if wakes_up and short(wakes_up) == short(session) and one.get("enabled") and one.get("next_run_at"):
            timers[one["id"]] = one["next_run_at"]
    return timers


def note(event):
    """Saves the timers after an action in the main chat. In every other chat, does nothing."""
    session = os.environ.get("CLAUDE_CODE_REMOTE_SESSION_ID")
    if not is_main_chat(session):
        return
    file, now = working_threads.folder() / working_threads.MAIN_CHAT, pile.now()
    # Claude can set several timers at the same moment.
    with show_notes.locked("timers"):
        timers = changed(show_notes.saved_in(file).get("timers", {}), event, session)
        usage_limit.save({"time": usage_limit.as_text(now), "timers": timers}, file)
        working_threads.write_list(now)


def main():
    text = ""
    try:
        if not settings.in_project() or not working_threads.folder():
            return
        note(json.load(sys.stdin))
    # The program catches every error, because a mistake in this program must never stop the main chat.
    except Exception as error:  # noqa: BLE001
        text = show_notes.report("wrote down the timers of the main chat", show_notes.type_and_line(error, __file__))
    if text:
        print(json.dumps({"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": text}}))


if __name__ == "__main__":
    main()
