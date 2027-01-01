"""If a usage limit is nearly reached, this program refuses to start a new agent. The thread then waits.

Claude has a limit for five hours and a limit for a week. Before we had this program, many threads started agents
together, and the limit stopped every agent in the middle of its work. After the limit ended, every agent went on at
once, and the next limit came quickly. For this reason, waiting threads wake up one after another.

Claude Code (https://claude.com/product/claude-code) runs this program at three moments:

- **Before a thread starts an agent:** check_call.py runs the check in this file. If a limit is nearly reached, the
  refusal names two times. The thread sets a timer for each time and ends its turn. Agents that already run can finish.
- **After a thread looks up the usage or sets a timer:** the program saves the usage or the timer. Every thread
  can read the saved usage. A hook cannot look up the usage by itself, so an agent does it with the tool list_events.
  Claude Code also gives the usage to the script of a status line (https://code.claude.com/docs/en/statusline). Our
  threads run on claude.ai, and they have no status line. The program ccusage (https://github.com/ryoppippi/ccusage)
  only estimates the usage from the conversations on one computer.
- **When a thread ends a turn:** if the thread waits and one of its timers is missing, Claude gets a reminder.

The first time is in the five hours after the limit ends. The second time is five to ten hours after the limit ends. The
thread needs the second timer if the limit is reached again before its first time. We do not know what claude.ai does
with a timer at a moment when the limit is reached. If claude.ai holds the timers back, they go off together. In that
case, each thread gets a refusal and waits until its second time.

A hook could also stop a turn before Claude reads the message of a timer. We do not do that, because Claude then never
gets the message. If a person wrote at the same moment, the words of that person could be lost too.

The thread itself can run two commands:

    python3 usage_limit.py start-anyway "WORDS"    the owner said that the agent may start now
    python3 usage_limit.py forget                  the thread no longer needs the agent
"""

import argparse
import contextlib
import json
import os
import random
import re
import sys
import traceback
import uuid
from datetime import UTC, datetime, timedelta
from itertools import pairwise
from pathlib import Path

# hooks.json starts Python (https://www.python.org/) with -I. Python then looks for our other programs only in the
# folders that this line adds.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import pile
import settings
import show_notes

NAMES = {"five_hour": "5-hour", "seven_day": "weekly"}
FIVE_HOURS = timedelta(hours=5)
GOOD_FOR = timedelta(hours=1)
# A few random minutes keep two threads apart if both choose a time at the same moment.
MOST_RANDOM_MINUTES = 5
# The reset that claude.ai reports can move by a few minutes. If a thread already wakes up within ten minutes after the
# reset, the next thread gets a later time.
SAME_PLACE = timedelta(minutes=10)
# A timer can go off a little late, for example because the thread is busy. Only a longer delay means that the limit held
# the timer back.
HELD_BACK = timedelta(minutes=30)
HOW_TO_LOOK = (
    "Nobody has looked up the usage in the last hour. Call the tool list_events with the ID of your own session. Set"
    " limit to 100, and ask only for events of the type rate_limit_event. If the answer has no such event, call the tool"
    " again, with first_id from the answer as before_id. Then start the agent again. If you cannot use this tool, wait a"
    " minute, and start the agent again."
)
NOBODY_LOOKED = "The agent can start, but nobody has looked up the usage. The plugin could not check the usage limits."
# If a thread starts several agents at once, every start gets the same request within this time.
TIME_TO_LOOK = timedelta(minutes=1)
START_ANYWAY = 'start-anyway "THE WORDS OF THE OWNER"'
MESSAGES = {
    "first": "The usage limit made an agent wait. Start the agent now. The plugin checks the limit again.",
    "backup": "This is the second timer for an agent that waited. If the agent has started, end your turn. If the"
    " agent has not started yet, start it now.",
}


class MustWait(Exception):
    """The agent may not start now. The text of this error is for Claude. It lists the next steps."""


def wanted():
    return settings.SETTINGS.get("usage", {})


def folder():
    return settings.FILES / wanted()["folder"]


def reading_file():
    """Returns the file with the newest usage that any thread has looked up."""
    return folder() / "reading.json"


def waiting_file(session):
    return folder() / "waiting" / f"{session}.json"


def looked_file(session):
    return pile.SESSIONS / f"{session}-looked.json"  # nomut - any other name works too


def lock_of_timers(session):
    return f"{session}-timers"  # nomut - any other name works too


def as_time(text):
    return datetime.fromisoformat(text)


def as_text(time):
    return f"{time.astimezone(UTC):%Y-%m-%dT%H:%M:%SZ}"


def save(value, file):
    """Writes a new file and then puts it in place. Threads on other computers can save the same file at the same moment, so
    each new file has a name of its own.
    """
    file.parent.mkdir(parents=True, exist_ok=True)
    new = file.with_name(f"{uuid.uuid4().hex}.new")
    new.write_text(json.dumps(value), encoding="utf-8")
    new.replace(file)


def write_down(session, *facts):
    """Adds a line to the log of a thread. The log shows later how long threads waited, and how much of each
    limit went unused.
    """
    add_line(folder() / "log" / f"{session}.tsv", *facts)


def add_line(log, *facts):
    log.parent.mkdir(exist_ok=True)
    with log.open("a", encoding="utf-8") as file:
        file.write("\t".join([as_text(pile.now()), *(" ".join(str(fact).split()) for fact in facts)]) + "\n")


def limit_from(utilization, resetsAt, **_others):
    """Returns the facts that we save about a limit. The names of the arguments come from the answer of list_events."""
    return {"used": round(utilization * 100), "resets": as_text(datetime.fromtimestamp(resetsAt, UTC))}


def page_in(text):
    """Returns the data in an answer of list_events. After an error, the answer has no data."""
    start = text.find("{")
    return json.JSONDecoder().raw_decode(text, start)[0].get("ccr", {}) if start >= 0 else {}


def readings_in(page):
    """Returns each report about the usage in an answer of list_events."""
    reports = [event for event in page.get("data", []) if "rate_limit_event" in event]
    found = []
    for event in reports:
        # If nobody has used Claude for a while, a report may leave out the limit for five hours. Some reports have no
        # limits at all.
        with contextlib.suppress(KeyError, TypeError):
            windows = event["rate_limit_event"]["internal_anthropic_catchall"]["rate_limit_info"]["unifiedWindows"]
            limits = {name: limit_from(**windows[name]) for name in NAMES if name in windows}
            found.append({"time": as_text(as_time(event["created_at"])), "limits": limits})
    if reports and not found:
        raise ValueError("list_events reports the usage in a new form, and the plugin cannot read it.")
    return found


def full_limit(reading, now):
    """Returns the nearly reached limit that ends last, with its name. If every limit has room, returns `None`."""
    most = {"five_hour": wanted()["five_hours"], "seven_day": wanted()["week"]}
    full = [
        one | {"name": NAMES[name]}
        for name, one in reading.get("limits", {}).items()
        if one["used"] > most[name] and as_time(one["resets"]) > now
    ]
    return max(full, key=lambda one: one["resets"], default=None)


def is_recent(saved, now):
    return "time" in saved and now - as_time(saved["time"]) <= GOOD_FOR


def ask_to_look(session, now):
    """Makes the thread look up the usage before its agent starts.

    If the thread could not do that, the agent may start at the next try. The tool list_events exists only in
    a project on claude.ai, and agents also have to start in other places.
    """
    asked = show_notes.saved_in(looked_file(session)).get("asked")
    if asked and TIME_TO_LOOK <= now - as_time(asked) <= GOOD_FOR:
        return NOBODY_LOOKED
    if not asked or now - as_time(asked) > GOOD_FOR:
        save({"asked": as_text(now)}, looked_file(session))
    raise MustWait(HOW_TO_LOOK)


def was_held_back(record, reading, now):
    """Returns whether the limit held back the first timer of a thread until the next window of five hours began."""
    window = reading.get("limits", {}).get("five_hour")
    if "first" not in record or not window or now >= as_time(record["backup"]["at"]):
        return False
    resets = as_time(window["resets"])
    window_began = resets if resets <= now else resets - FIVE_HOURS
    # If the thread ended a turn after its first timer and before the new window of five hours began, the thread woke up
    # on time.
    woke_up = "woke" in record and as_time(record["woke"]) < window_began
    return not woke_up and window_began - as_time(record["first"]["at"]) > HELD_BACK


def free_place(start, taken):
    """Returns the time to wake up in the five hours after `start`. `taken` has the times of the other threads.

    The first thread wakes up at the start. Each later thread wakes up in the middle of the widest gap between
    the times in `taken`. If several gaps are equally wide, the thread gets a gap in the half of the five hours in
    which fewer threads wake up.
    """
    end = start + FIVE_HOURS
    taken = sorted(time for time in taken if start - SAME_PLACE <= time < end)
    if not taken or taken[0] - start > SAME_PLACE:
        return start

    half = start + FIVE_HOURS / 2

    def how_good(gap):
        is_early = gap[0] < half
        return gap[1] - gap[0], -sum((time < half) == is_early for time in taken)

    before, after = max(pairwise([*taken, end]), key=how_good)
    return before + (after - before) / 2


def new_record(limit, now):
    """Chooses two times for a thread. A time never changes afterward, because its timer is already set."""
    files = (folder() / "waiting").glob("*.json")
    others = [record for file in files if "first" in (record := show_notes.saved_in(file))]
    taken = [as_time(record[one]["place"]) for record in others for one in MESSAGES]
    record = {"since": as_text(now), "limit": limit["name"], "used": limit["used"]}
    start = as_time(limit["resets"])
    for one in MESSAGES:
        place = free_place(start, taken)
        # The time is a whole minute, because a timer has no seconds.
        at = place.replace(second=0) + timedelta(minutes=random.randint(1, MOST_RANDOM_MINUTES))  # noqa: S311 - spreads the times, and protects nothing
        record[one] = {"place": as_text(place), "at": as_text(at), "timer": ""}
        start += FIVE_HOURS
    return record


def missing_timers(record, now):
    """Returns a line for each timer that the thread still has to set."""
    return [
        f'send_later with at "{record[one]["at"]}", initiation "own_followup", and the message "{message}"'
        for one, message in MESSAGES.items()
        if one in record and not record[one]["timer"] and as_time(record[one]["at"]) > now
    ]


def command(rest):
    return f"`python3 -B {Path(__file__).resolve()} {rest}`"


def how_to_wait(record, now):
    """Returns what a thread has to do until its next time."""
    wakes = next(at for one in MESSAGES if (at := as_time(record[one]["at"])) > now)
    missing = missing_timers(record, now)
    steps = ["Set each of these timers:", *missing, "Then end your turn."] if missing else ["End your turn."]
    wait = f"Please wait until {wakes:%H:%M} UTC on {wakes:%B} {wakes.day} to start a new agent."
    others = "Agents that already run can finish. First do the work that needs no new agent."
    owner = f"Only if the owner has said that this agent may start now, run {command(START_ANYWAY)}."
    return "\n".join([f"{wait} {others}", *steps, owner])


def timers_to_delete(record):
    """Returns a message about the timers that a thread no longer needs."""
    timers = [record[one]["timer"] for one in MESSAGES if one in record and record[one]["timer"]]
    if not timers:
        return ""
    return (
        "You no longer need the timers for the agent that waited. If they have not gone off yet, delete them with"
        f" delete_trigger and own_check_in: {', '.join(timers)}"
    )


def check(event):
    """Checks the limits before an agent starts. If the agent may start, returns a message for Claude or an empty text."""
    # If an agent that already runs needs another agent for its work, the other agent may start.
    if not wanted().get("folder") or event.get("agent_id"):
        return ""

    session, now = event["session_id"], pile.now()
    record, reading = show_notes.saved_in(waiting_file(session)), show_notes.saved_in(reading_file())
    if "allowed_until" in record and now < as_time(record["allowed_until"]):
        return ""

    if was_held_back(record, reading, now):
        raise MustWait(
            "Your first timer came too late, because the limit was reached. Other threads woke up together with yours."
            f" {how_to_wait(record, now)}"
        )

    limit = full_limit(reading, now)
    if not limit:
        if not is_recent(reading, now) and not is_recent(show_notes.saved_in(looked_file(session)), now):
            return ask_to_look(session, now)
        return stop_waiting(session, record, "started")

    if "first" not in record or as_time(record["backup"]["at"]) <= now:
        record = new_record(limit, now)
        save(record, waiting_file(session))
        write_down(session, "waits", limit["name"], limit["used"], record["first"]["at"], record["backup"]["at"])
    raise MustWait(f"The {limit['name']} usage limit is {limit['used']}% used. {how_to_wait(record, now)}")


def stop_waiting(session, record, why):
    """Forgets that a thread waits. Returns a message about its timers."""
    if "first" not in record:
        return ""
    # If a thread starts several agents at once, another copy of this program may have deleted the record
    # of the waiting thread already.
    waiting_file(session).unlink(missing_ok=True)  # nomut - needs two programs at the same moment
    write_down(session, why, "waited since", record["since"])
    return timers_to_delete(record)


def after_tool(event):
    """Saves the usage from an answer of list_events, or the ID of the timer from an answer of send_later."""
    session, text, now = event["session_id"], show_notes.all_texts(event.get("tool_response")), pile.now()
    if event["tool_name"].endswith("list_events"):
        page = page_in(text)
        readings = readings_in(page)
        # One answer covers only the last 100 events of any type. A report can be on an earlier page.
        if readings or not page.get("has_more"):
            save({"time": as_text(now)}, looked_file(session))
        newest = max(readings, key=lambda one: one["time"], default=None)
        if newest and newest["time"] > show_notes.saved_in(reading_file()).get("time", ""):
            save(newest, reading_file())
            write_down(session, "usage", json.dumps(newest["limits"]))
        return

    timer = re.search(r"trig_\w+", text)
    # If a thread sets both timers at the same moment, this program runs twice at that moment. Without the lock, one run
    # could overwrite the ID that the other run saved.
    with contextlib.suppress(ValueError), show_notes.locked(lock_of_timers(session)):
        record = show_notes.saved_in(waiting_file(session))
        at = as_time(event["tool_input"].get("at") or "")
        for one in MESSAGES:
            if timer and one in record and as_time(record[one]["at"]) == at:
                record[one]["timer"] = timer[0]
                save(record, waiting_file(session))


def at_the_end(event):
    """Returns a reminder if a waiting thread ends its turn without its timers. After the first timer of the
    thread, the function also saves when the thread ended its next turn.
    """
    file, now = waiting_file(event["session_id"]), pile.now()
    record = show_notes.saved_in(file)
    if "first" in record and "woke" not in record and now >= as_time(record["first"]["at"]):
        record["woke"] = as_text(now)
        save(record, file)
    missing = missing_timers(record, now)
    if event.get("stop_hook_active") or not missing:
        return ""
    return "\n".join(
        [
            "An agent of yours waits for a usage limit, and nothing would wake you up. Set each of these timers:",
            *missing,
            f"If you no longer need the agent, run {command('forget')} instead.",
        ]
    )


def answer(event):
    """Returns the text for Claude after one event. The text is usually empty."""
    if not wanted().get("folder"):
        return ""
    if event["hook_event_name"] == "Stop":
        return at_the_end(event)
    after_tool(event)
    return ""


def run_hook():
    event, text = {}, ""
    try:
        if not settings.in_project():
            return
        event = json.load(sys.stdin)
        text = answer(event)
    # The program catches every error, because a mistake in this program must never stop the work of a thread.
    except Exception:  # noqa: BLE001
        # A report makes Claude keep working. When Claude then ends the turn again, the program prints nothing.
        if not event.get("stop_hook_active"):
            text = show_notes.report("checked the usage limits", traceback.format_exc())
    if text:
        # If the program could not read the event, we do not know its name.
        output = {"hookEventName": event.get("hook_event_name", "PostToolUse"), "additionalContext": text}
        print(json.dumps({"hookSpecificOutput": output}))


def main():
    # hooks.json gives the program two arguments: its own path and the word `hook`.
    if sys.argv[-1] == "hook":
        run_hook()
        return

    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("start-anyway", help="the owner said that the agent may start now").add_argument("words")
    commands.add_parser("forget", help="the thread no longer needs the agent")
    arguments = parser.parse_args()
    session = os.environ.get("CLAUDE_CODE_SESSION_ID")
    if not session or not wanted().get("folder"):
        sys.exit(
            "Run this command inside a Claude Code session. In settings.toml, the table [usage] also has to name a folder."
        )

    record = show_notes.saved_in(waiting_file(session))
    print(stop_waiting(session, record, arguments.command) or "No timer is left to delete.")
    if arguments.command == "start-anyway":
        until = pile.now() + GOOD_FOR
        save({"allowed_until": as_text(until)}, waiting_file(session))
        write_down(session, "allowed by the owner", arguments.words)
        print(f"This thread can start agents until {until:%H:%M} UTC.")


if __name__ == "__main__":
    main()
