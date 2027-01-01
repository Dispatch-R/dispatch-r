"""Reminds the main chat of a project to start the next pieces of work.

Claude Code (https://claude.com/product/claude-code) runs this program after each action of Claude (the PostToolUse
event). If a piece of work can start and Claude has had no recent reminder of it, the program prints a reminder. Claude
reads the reminder together with the result of the action. In every other case the program prints nothing.

The program does not run at the end of a turn (the Stop event). In a main chat on claude.ai, a hook runs at that moment,
but Claude does not get its text. The text of a hook after an action does arrive there.

Another program of the project decides which pieces can start, and writes their names into a data file. This program
only counts them. No text from that file reaches Claude, because every thread can write there. The file is JSON:

    {"time": "2026-12-28T12:00:00Z",          when the file was written
     "main_chat": "cse_1",                    the value of CLAUDE_CODE_REMOTE_SESSION_ID in the main chat
     "usage_time": "2026-12-28T11:56:00Z",    when somebody last looked up how much of this week's
                                              Claude usage is left. If nobody has, the value is ""
     "can_start": ["add-a-car"]}              the pieces that can start

If you want to spend only a part of your Claude usage each day, the other program has to leave out the pieces that have
to wait. This program checks only whether a usage limit is nearly reached. See usage_limit.py for the limits.

We could have told Claude Code to ask a model whether a piece can start. The model would have to read a file in which
every thread can write. Every check would also cost one more answer of a model. For these two reasons, we wrote this
program.
"""

import contextlib
import json
import os
import sys
import time
import traceback
from datetime import UTC, datetime
from pathlib import Path

# hooks.json starts Python (https://www.python.org/) with -I. Python then looks for our other programs only in the
# folders that this line adds.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import pile
import settings
import show_notes
import usage_limit

HOUR = 3600
SECONDS_BEFORE_THE_SAME_PIECE = 3 * HOUR
SECONDS_BETWEEN_REMINDERS = 600
# Claude calls this tool to end its turn without a message.
ENDS_THE_TURN = "mcp__hearthbot__no_reply_needed"
# If nobody has updated the list for this long, it may be wrong.
SECONDS_UNTIL_THE_LIST_IS_OLD = 12 * HOUR
SECONDS_UNTIL_THE_USAGE_IS_OLD = 6 * HOUR
# The clocks of two computers can differ a little.
SECONDS_IN_THE_FUTURE = 60
OLD_USAGE = " The number for this week's usage is old. Before you start a piece, save the newest number."


def memory():
    """Returns the file that records the earlier reminders. Only the computer of the main chat has it."""
    return pile.SESSIONS / "reminders.json"


def seconds(text):
    """Returns a time like 2026-12-28T12:00:00Z in seconds."""
    return datetime.fromisoformat(text).timestamp()


def is_old(usage_time, now):
    """Returns whether somebody has to look up the usage again. If the program cannot read the time, somebody has to
    look up the usage again.
    """
    try:
        return now - seconds(usage_time) > SECONDS_UNTIL_THE_USAGE_IS_OLD
    except (TypeError, ValueError):
        return True


def names_in(listed):
    names = listed["can_start"]
    if not isinstance(names, list) or not all(isinstance(name, str) for name in names):
        raise TypeError
    return names


def turn_ends(event):
    """Returns whether Claude ends its turn with this action. A reminder could then get lost, so it waits for the next
    action.
    """
    return event["tool_name"] == ENDS_THE_TURN or bool(event["tool_input"].get("last_message"))


def limit_is_near(now):
    """Returns whether a usage limit is nearly reached. If the settings name no folder for the usage, the function
    returns `False`.
    """
    if not usage_limit.wanted().get("folder"):
        return False
    reading = show_notes.saved_in(usage_limit.reading_file())
    return usage_limit.full_limit(reading, datetime.fromtimestamp(now, UTC)) is not None


def answer(event):
    """Returns the text for Claude after an action. The text is usually empty."""
    wanted = settings.SETTINGS.get("reminder", {})
    file = settings.FILES / wanted.get("file", "")
    # An agent that the main chat started cannot start the next piece.
    if event.get("agent_id") or not wanted.get("command") or not file.is_file():
        return ""

    listed = json.loads(file.read_text(encoding="utf-8"))
    session = os.environ.get("CLAUDE_CODE_REMOTE_SESSION_ID")
    if not session or listed["main_chat"] != session or turn_ends(event):
        return ""

    # If Claude does several things at once, this program runs several times at the same moment.
    with show_notes.locked("reminders"):
        return reminder(listed, wanted["command"], event["tool_input"].get("command", ""))


def reminder(listed, command, just_ran):
    """Returns the reminder, or an empty text if no reminder is due. Saves which pieces the reminder is about."""
    now, saved = time.time(), {"last": 0, "told": {}} | show_notes.saved_in(memory())
    recent = {name: when for name, when in saved["told"].items() if now - when < SECONDS_BEFORE_THE_SAME_PIECE}
    names, age = names_in(listed), now - seconds(listed["time"])
    current = -SECONDS_IN_THE_FUTURE <= age <= SECONDS_UNTIL_THE_LIST_IS_OLD
    due = current and now - saved["last"] >= SECONDS_BETWEEN_REMINDERS and any(name not in recent for name in names)
    speaks = due and command not in just_ran and not limit_is_near(now)
    if speaks:
        saved = {"last": now, "told": recent | dict.fromkeys(names, now)}
    elif command in just_ran:
        # Claude has just seen the list, so the reminder waits ten minutes. In that time, Claude can start the work.
        saved["last"] = now

    # The program records the reminder before it prints the reminder. If the program printed first and then could not
    # save, Claude would get a reminder after every action.
    show_notes.save(saved, memory())
    if not speaks:
        return ""

    one = len(names) == 1
    text = f"{len(names)} {'piece' if one else 'pieces'} of work can start. Run `{command}`. "
    text += "Start it, or write down why it waits." if one else "Start them, or write down why they wait."
    return text + (OLD_USAGE if is_old(listed.get("usage_time"), now) else "")


def report(error):
    """Returns a message for the main chat about an error in this program. In every other chat, the function returns an
    empty text. Otherwise, each thread would report the same damaged file. Claude gets only the type of the error and
    the line, because the text of an error can quote the file.
    """
    if not memory().is_file():
        return ""
    lines = [one.lineno for one in traceback.extract_tb(error.__traceback__) if one.filename == __file__]
    return show_notes.report("looked for the next work", f"{type(error).__name__} in line {lines[-1]} of remind.py")


def main():
    text = ""
    try:
        if not settings.in_project():
            return
        text = answer(json.load(sys.stdin))
    # The program catches every error, because a mistake in this program must never stop the main chat.
    except Exception as error:  # noqa: BLE001
        with contextlib.suppress(Exception):
            text = report(error)
    if text:
        print(json.dumps({"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": text}}))


if __name__ == "__main__":
    main()
