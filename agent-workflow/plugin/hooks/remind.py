"""Reminds the main chat of a project to start the next pieces of work.

Claude Code (https://claude.com/product/claude-code) runs this program each time Claude ends a turn (the Stop event). If
a piece of work can start and Claude has had no recent reminder of it, the program prints a reminder. Claude then keeps
working. In every other case the program prints nothing, and the turn ends as usual.

Another program of the project decides which pieces can start, and writes their names into a data file. This program
only counts them. No text from that file reaches Claude, because every thread can write there. The file is JSON:

    {"time": "2026-12-28T12:00:00Z",          when the file was written
     "main_chat": "cse_1",                    the value of CLAUDE_CODE_REMOTE_SESSION_ID in the main chat
     "usage_time": "2026-12-28T11:56:00Z",    when somebody last looked up how much of this week's
                                              Claude usage is left. If nobody has, the value is ""
     "can_start": ["add-a-car"]}              the pieces that can start

We could have told Claude Code to ask a model at the end of each turn whether to keep working. The model would have to
read a file in which every thread can write. Every turn would also cost one more answer of a model. For these two
reasons, we wrote this program.

If a hook has already made Claude keep working, the program prints nothing when Claude stops the next time. For this
reason, a wrong data file can never keep the main chat busy.
"""

import contextlib
import json
import os
import sys
import time
import traceback
from datetime import datetime
from pathlib import Path

# hooks.json starts Python (https://www.python.org/) with -I. Python then looks for our other programs only in the
# folders that this line adds.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import pile
import settings
import show_notes

HOUR = 3600
SECONDS_BEFORE_THE_SAME_PIECE = 3 * HOUR
SECONDS_BETWEEN_REMINDERS = 600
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


def answer(event):
    """Returns the text for Claude. If the turn can end, the text is empty."""
    wanted = settings.SETTINGS.get("reminder", {})
    file = settings.FILES / wanted.get("file", "")
    if event.get("stop_hook_active") or not wanted.get("command") or not file.is_file():
        return ""

    listed = json.loads(file.read_text(encoding="utf-8"))
    session = os.environ.get("CLAUDE_CODE_REMOTE_SESSION_ID")
    if not session or listed["main_chat"] != session:
        return ""

    now, saved = time.time(), {"last": 0, "told": {}} | show_notes.saved_in(memory())
    recent = {name: when for name, when in saved["told"].items() if now - when < SECONDS_BEFORE_THE_SAME_PIECE}
    names, age = names_in(listed), now - seconds(listed["time"])
    current = -SECONDS_IN_THE_FUTURE <= age <= SECONDS_UNTIL_THE_LIST_IS_OLD
    speaks = current and now - saved["last"] >= SECONDS_BETWEEN_REMINDERS and any(name not in recent for name in names)
    if speaks:
        saved = {"last": now, "told": recent | dict.fromkeys(names, now)}

    # The program records the reminder before it prints the reminder. If the program printed first and then could not
    # save, Claude would get a reminder after every turn.
    pile.SESSIONS.mkdir(mode=0o700, parents=True, exist_ok=True)
    show_notes.save(saved, memory())
    if not speaks:
        return ""

    one = len(names) == 1
    text = f"{len(names)} {'piece' if one else 'pieces'} of work can start. Run `{wanted['command']}`. "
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
    event, text = {}, ""
    try:
        if not settings.in_project():
            return
        event = json.load(sys.stdin)
        text = answer(event)
    # The program catches every error, because a mistake in this program must never stop the main chat.
    except Exception as error:  # noqa: BLE001
        # A report makes Claude keep working. If a hook has already made Claude keep working, the program prints no
        # report, and the turn ends.
        with contextlib.suppress(Exception):
            text = "" if event.get("stop_hook_active") else report(error)
    if text:
        print(json.dumps({"hookSpecificOutput": {"hookEventName": "Stop", "additionalContext": text}}))


if __name__ == "__main__":
    main()
