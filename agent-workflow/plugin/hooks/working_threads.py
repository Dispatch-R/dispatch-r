"""Writes down which threads are working, so that a page or a program can show them.

A page that shows the work of a project cannot ask claude.ai which threads are working. An agent can look that up, but
then the page is out of date most of the time. With this program, each thread reports its own work.

Claude Code (https://claude.com/product/claude-code) runs this program at five moments:

- **When a thread gets a message:** the program saves a small file for the thread in the shared folder.
- **After each action:** the program saves the file again if the file is more than five minutes old. If the computer of a
  thread stops in the middle of the work, the time in the file gets old.
- **When a thread ends a turn:** the program deletes the file. If a command or a helper still runs in the background, the
  program keeps the file and notes that the thread waits.
- **When Claude ends a turn with an error,** such as a usage limit: the program deletes the file.
- **When somebody interrupts a turn:** the program deletes the file.

While a thread waits for a command in the background, its time stays the same until the command ends.

After each change, the program reads the files of all threads and writes one list, `all.json`. A page then has to read
only one file:

    {"time": "2026-12-28T12:00:00Z",             when a thread last wrote the list
     "threads": {"cmsg_1": {
         "title": "Add a car",
         "time": "2026-12-28T11:58:00Z",         the last sign of work
         "waits": false}},                       whether the thread waits for work in the background
     "main_chat": {}}                            the timers of the main chat (see main_chat_timers.py)

If two threads write the list at the same moment, one of the changes can be missing for a few minutes. The next thread
that writes the list adds the missing change. Whoever reads the list has to leave out a thread whose time is old.

We looked for a program that does this already. Claude Code can send its events to a server with OpenTelemetry
(https://code.claude.com/docs/en/monitoring-usage), but our project has no server, only a shared folder.
"""

import json
import sys
import traceback
from datetime import timedelta
from pathlib import Path

# hooks.json starts Python (https://www.python.org/) with -I. Python then looks for our other programs only in the
# folders that this line adds.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import long_threads
import pile
import settings
import show_notes
import usage_limit

TIME_BETWEEN_SIGNS = timedelta(minutes=5)
# A thread whose computer stopped can never delete its file.
TIME_TO_KEEP = timedelta(days=1)
LIST = "all.json"
# main_chat_timers.py saves the timers of the main chat in this file.
MAIN_CHAT = "main-chat.json"


def folder():
    """Returns the folder with the files of the working threads, or `None` if the settings name no folder. The program
    gets the title of a thread from long_threads.py, so the settings need a folder for that program too.
    """
    name = settings.SETTINGS.get("working_threads", {}).get("folder")
    return settings.FILES / name if name and long_threads.wanted().get("folder") else None


def who_works(event):
    """Returns the ID and the title of the thread in which the program runs. In the main chat, both are empty."""
    found = long_threads.size_of_this_thread(event)
    if not found:
        return {"thread": "", "title": ""}
    size, file = found
    return {"thread": file.stem, "title": size["topic"]}


def note(event):
    """Saves or deletes the file of the thread, and then writes the list. After most actions, the
    file is new enough, so the program does nothing."""
    memory = pile.SESSIONS / f"{event['session_id']}-works.json"  # nomut - any other name works too
    name, now = event["hook_event_name"], pile.now()
    known = show_notes.saved_in(memory)
    if name == "PostToolUse" and known:
        # The main chat never gets a file. If a thread saved its file a moment ago, the file is still new enough.
        is_new = known["saved"] and now - usage_limit.as_time(known["saved"]) < TIME_BETWEEN_SIGNS
        if not known["thread"] or is_new:
            return

    # Reading the whole conversation takes a while, so the program does that only when a message arrives.
    me = known
    if name == "UserPromptSubmit" or not known:
        found = who_works(event)
        # If the transcript is gone, the name of the thread comes from the last run of this program.
        me = found if found["thread"] or not known else known
    waits = name == "Stop" and bool(event.get("background_tasks"))
    works = waits or name in ("UserPromptSubmit", "PostToolUse")
    # After the end of a turn, a helper can still work. Its next action then counts as a new sign at once.
    saved = now.isoformat() if works and name != "Stop" else ""
    usage_limit.save({"thread": me["thread"], "title": me["title"], "saved": saved}, memory)
    if not me["thread"]:
        return

    file = folder() / f"{me['thread']}.json"
    if works:
        usage_limit.save({"title": me["title"], "time": usage_limit.as_text(now), "waits": waits}, file)
    else:
        file.unlink(missing_ok=True)
    write_list(now)


def write_list(now):
    """Writes one list with every thread that has a file. Deletes a file that is more than a day old."""
    threads = {}
    for file in sorted(folder().glob("cmsg_*.json")):
        saved = show_notes.saved_in(file)
        if not saved:
            continue
        if now - usage_limit.as_time(saved["time"]) < TIME_TO_KEEP:
            threads[file.stem] = saved
        else:
            file.unlink(missing_ok=True)  # nomut - another thread can delete the file at the same moment
    main_chat = show_notes.saved_in(folder() / MAIN_CHAT)
    usage_limit.save({"time": usage_limit.as_text(now), "threads": threads, "main_chat": main_chat}, folder() / LIST)


def main():
    event, text = {}, ""
    try:
        if not settings.in_project() or not folder():
            return
        event = json.load(sys.stdin)
        with show_notes.locked("works"):
            note(event)
    # The program catches every error, because a mistake in this program must never stop the work of a thread.
    except Exception:  # noqa: BLE001
        # A report makes Claude keep working. When Claude then ends the turn again, the program prints nothing. After an
        # error or an interrupt, Claude Code ignores everything that a hook prints.
        if not event.get("stop_hook_active") and event.get("hook_event_name") not in ("StopFailure", "Interrupt"):
            text = show_notes.report("wrote down which threads are working", traceback.format_exc())
    if text:
        output = {"hookEventName": event.get("hook_event_name", "Stop"), "additionalContext": text}
        print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
