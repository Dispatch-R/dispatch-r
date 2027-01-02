"""Shows notes from other threads to a thread. The program shows a note if the last action of the thread fits the note.

Claude Code (https://claude.com/product/claude-code) runs this program at the start of a session, after each message,
and after each action of a thread. If a note fits, the program prints the note. Claude Code gives the printed text to
Claude next to the result of the action. See pile.py for the parts of a note.

A thread gets each note once. A thread gets at most 3 notes when it starts, and at most 2 notes after one action. The
other notes wait for the next action. A thread gets at most 8 notes for a step or a title, and at most 12 notes for a
command, a file, or a record. Notes for a printed text have no limit. The thread gets these notes at once, because one
error text can have several causes. If Claude Code shortens a long conversation, the thread may forget its notes. The
program then counts the notes from zero.

If the first messages of a thread name a handoff note, the program also shows that note and the owner's messages that
the note names. The thread then starts with the facts that the old thread had written down. See handoff.py.

The folder `pile/delivered` in the shared folder lists each note that the program shows. It also lists each note that
the limit of 8 or 12 notes leaves out.
"""

import contextlib
import json
import re
import sys
import time
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

# hooks.json starts Python (https://www.python.org/) with -I. Python then looks for our other programs only in the
# folders that this line adds.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import handoff
import owner_words
import pile
import settings

AT_THE_START = 3
FOR_ONE_ACTION = 2
# Almost every thread gets notes for a step or a title. Because they have their own limit, there is room left for the
# notes for one command, one file, or one record.
GENERAL = {"step", "title"}
GENERAL_FOR_ONE_THREAD = 8
EXACT_FOR_ONE_THREAD = 12
SECONDS_BEFORE_A_NEW_COPY = 60
# After the program asks GitHub (https://github.com/) whether a waiting note has ended, it waits this long before it
# asks again.
SECONDS_BEFORE_ASKING_AGAIN = 600
SECONDS_BETWEEN_REPORTS = 3600
EDITS = {"Edit", "Write", "NotebookEdit"}
# These tools return the text of files and pages. A note about an error text would fit any page that quotes the error.
ONLY_READ = {"Read", "Grep", "Glob", "WebFetch", "WebSearch"} | EDITS
# Most messages that the project gives to a thread name the thread this way. A message in the main chat does not.
IN_A_THREAD = '<thread ts="'
# Claude Code shows Claude only the start of a text with more than 10,000 characters. The other notes for the start of a thread need a part of these 10,000 characters.
LONGEST_HANDOFFS = 7000
ITS_BUILDER = "(its builder)"
NO_TITLE = (
    "Tell the coordinator: the dispatch-r-rules plugin did not find the title of this thread in its first messages. The"
    " project may start threads in a new way. This thread cannot get notes that depend on its title."
)


def copy_of_the_pile():
    """Returns every good note. The program keeps a copy of the notes on this computer, because the shared folder is
    slow.

    If the last look at the shared folder was more than a minute ago, the program looks for new files and reads only
    those. The program skips a bad note file and still returns the other notes.
    """
    file = pile.SESSIONS / "notes.json"
    with locked("notes"):
        copy = saved_in(file) or {"looked": 0, "notes": {}}
        if time.time() - copy["looked"] > SECONDS_BEFORE_A_NEW_COPY:
            copy = {"looked": time.time(), "notes": newer(copy["notes"])}
            save(copy, file)

    return [pile.parsed(name, saved["text"]) for name, saved in copy["notes"].items() if saved["good"]]


def saved_in(file):
    """Returns what the program saved in a file. If the file is gone or damaged, returns an empty dictionary."""
    try:
        return json.loads(file.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def save(value, file):
    """Writes a new file and then puts it in place. Because of this, nobody ever reads half of a file."""
    new = file.with_suffix(".new")
    new.write_text(json.dumps(value), encoding="utf-8")
    new.replace(file)


def newer(saved):
    """Updates the saved notes and returns them. Reads each new or changed file, and drops the files that are gone."""
    files = {file.stem: file for file in sorted(pile.pile().glob("*.toml"))}
    with ThreadPoolExecutor(16) as several_at_once:
        read = several_at_once.map(lambda name: read_again(files[name], saved.get(name)), files)
    return {name: one for name, one in zip(files, read, strict=True) if one}  # nomut - both have the same length


def read_again(file, saved):
    try:
        facts = file.stat()
        stamp = [facts.st_mtime_ns, facts.st_size]
        if saved and saved["stamp"] == stamp:
            return saved
        written = pile.text_of(file)
    except OSError:
        return saved

    read = {"stamp": stamp, "text": written, "good": False}
    try:
        pile.read_note(file.stem, written)
    except pile.NoOwnerWords as error:
        # The note may be good. Without a stamp, the program checks the note again after a minute.
        return read | {"stamp": None, "problem": str(error)}
    except pile.BadNote:
        return read
    return read | {"good": True}


def problem_of_notes():
    """If the program could not check a note, returns a message for Claude."""
    notes = saved_in(pile.SESSIONS / "notes.json").get("notes", {})
    problems = [one["problem"] for one in notes.values() if "problem" in one]
    return report("checked the notes that name the owner", problems[0]) if problems else ""


@contextlib.contextmanager
def locked(name):
    """If two actions of a thread finish together, the program handles one of them first. The other action waits here.
    Otherwise, both could change the same record.
    """
    # Windows has no fcntl. If this import were at the top of the file, the program would stop at once on Windows. Here,
    # the program can still report the problem to Claude.
    import fcntl  # noqa: PLC0415

    pile.SESSIONS.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (pile.SESSIONS / f"{name}.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def all_texts(value):
    """Returns every text in the result of an action. The function takes each text as it is. In JSON, the texts would
    get extra quotation marks and escapes.
    """
    if isinstance(value, dict):
        value = list(value.values())
    if isinstance(value, list):
        return "\n".join(map(all_texts, value))
    return value if isinstance(value, str) else ""


def first_messages(event):
    """Returns every message that a thread got before Claude first answered.

    A project gives a new thread several messages, and Claude Code runs this program only for the last message. The
    title and the instructions are in the other messages. The transcript has every message. The transcript is the file
    in which Claude Code keeps the conversation.
    """
    texts = [event.get("prompt", "")]
    with (
        contextlib.suppress(OSError, ValueError),
        Path(event.get("transcript_path", "")).open(encoding="utf-8") as transcript,
    ):
        for line in transcript:
            entry = json.loads(line)
            if entry.get("type") == "assistant":
                break
            if entry.get("type") == "queue-operation":
                texts.append(all_texts(entry.get("content")))
            if entry.get("type") == "user":
                texts.append(all_texts(entry.get("message", {}).get("content")))
    return "\n".join(texts)


def start_facts(first):
    """Returns the title of a thread and the text of its first messages. The instructions of the project name many
    records, and those names should not show any notes. For this reason, the function returns the text of messages from
    people and from other threads. The project marks a message of its own with from="system".
    """
    title = re.search(r'^Thread title: "(.*)"$', first, flags=re.MULTILINE)
    messages = re.findall(r'<(message|cited|note)\b(?![^>]*from="system")[^>]*>(.*?)</\1>', first, flags=re.DOTALL)
    text = " ".join(message for _, message in messages)
    return {**pile.NOTHING, "steps": {"start"}, "title": title[1] if title else "", "text": text}


def handoffs_named_in(text):
    """Returns the handoff notes that the first messages of a thread name, with the owner's messages for each note. If a
    note is too long, the function returns only its path.
    """
    wanted = settings.SETTINGS.get("handoffs", {}).get("folder")
    if not wanted:
        return ""

    names = dict.fromkeys(re.findall(r"[\w.-]+\.md\b", text))
    notes = [file for name in names if (file := settings.FILES / wanted / name).is_file()]
    words = settings.FILES / settings.OWNER_WORDS
    messages = owner_words.entries(words) if words.is_file() else []
    shown, room = [], LONGEST_HANDOFFS
    for note in notes:
        whole = handoff.note_and_messages(note.read_text(encoding="utf-8"), messages)
        if len(whole) <= room:
            room -= len(whole)
            shown.append(f"The handoff note {note}:\n\n{whole}")
        else:
            shown.append(f"The handoff note {note} is too long to show here. Read the whole file before you start.")
    return "\n\n".join(["Your first messages name work that another thread began.", *shown]) if shown else ""


def clones_of(event):
    """Returns the clones that a thread may work in. The function lists each clone in the folder that settings.toml
    names. The function also lists the clone that has the edited file, because that clone can be in another folder.
    """
    places = [event["cwd"]]
    if event.get("tool_name") in EDITS:
        places += [
            Path(file).parent for key in ("file_path", "notebook_path") if (file := event["tool_input"].get(key))
        ]
    others = [pile.clone_near(place) for place in places]
    usual = [str(git.parent) for git in settings.CLONES.glob("*/.git")]
    return sorted({clone for clone in [*usual, *others] if clone})


def changed_files(clone):
    """Returns the files that git lists as changed. The list has the changes from every tool and from every command. If
    one command changes a file and commits it, git no longer lists the file.
    """
    # Without --no-optional-locks, git locks the index for a moment. If the thread runs a git command at that moment,
    # the command could fail.
    listed = pile.answer_of(["git", "--no-optional-locks", "status", "--porcelain", "--no-renames", "-uall"], clone)
    # Each line that git prints has one or two letters for the type of the change, a space, and the name of the file.
    # `answer_of` can drop a space at the start of the first line. For this reason, the program looks for the first
    # space after the letters.
    names = [line.strip().partition(" ")[2].strip(' "') for line in (listed or "").splitlines()]
    return {f"{clone}/{name}" for name in names}


def action_facts(event, edited):
    tool, given = event["tool_name"], event["tool_input"]
    command = given.get("command", "") if tool == "Bash" else ""
    opened = [given.get("file_path", "")] if tool == "Read" else []
    opened += [word.strip(",:") for part in pile.simple_commands(command) for word in part]
    steps = {step for step, one in pile.STEP_COMMANDS.items() if pile.runs(command, one)}
    if edited:
        steps.add("change")
    if given.get("subagent_type") == "reviewer":
        steps.add("review")

    failed = event["hook_event_name"] == "PostToolUseFailure"
    result = all_texts(event.get("error") if failed else event.get("tool_response"))
    said = "" if tool in ONLY_READ and not failed else result
    cut = "persistedOutputPath" in (event.get("tool_response") or {})
    found = {"edited": edited, "opened": opened, "command": command, "steps": steps, "result": said, "cut": cut}
    return {**pile.NOTHING, **found}


def rank(cause):
    """Returns 0 for a printed text. Returns 1 for a command, a file, or a record. Returns 2 for a step or a title."""
    if cause == "prints":
        return 0
    return 2 if cause in GENERAL else 1


def reason_for(record, note, facts):
    """Returns the most exact trigger that fits a note, or `None`. If the note waits, its earlier trigger counts too."""
    fitting = [pile.trigger(note, facts), record["waiting"].get(note["name"])]
    return min(filter(None, fitting), key=lambda why: rank(why[0]), default=None)


def was_left_out(record, note, why):
    """Returns whether a limit already left out the note. If the note now fits because of a more exact trigger, returns
    false. For example, a note that did not come for a step can still come for an error text.
    """
    before = record["left_out"].get(note["name"])
    return before is not None and rank(before[0]) <= rank(why[0])


def choose(found, shown, most):
    """Splits the fitting notes into three lists: notes to show now, waiting notes, and notes that a limit leaves out.
    `shown` has the triggers of the notes that the thread already got.
    """
    errors, exact, general = ([pair for pair in found if rank(pair[1][0]) == one] for one in range(3))
    ranks = [rank(cause) for cause, _ in shown]
    exact_room = max(0, EXACT_FOR_ONE_THREAD - ranks.count(1))
    general_room = max(0, GENERAL_FOR_ONE_THREAD - ranks.count(2))

    fitting = exact[:exact_room] + general[:general_room]
    now = max(0, most - len(errors))
    return errors + fitting[:now], fitting[now:], exact[exact_room:] + general[general_room:]


def still_true(note, clones, asked):
    """Returns whether a note is still true. The function asks GitHub and git about each note only once in a while,
    because each question takes time. `asked` has the last answer for each note.
    """
    last = asked.get(note["name"])
    if not last or (not last["ended"] and time.time() - last["at"] > SECONDS_BEFORE_ASKING_AGAIN):
        last = asked[note["name"]] = {"at": time.time(), "ended": pile.has_ended(note, clones)}
    return not last["ended"]


def was_printed(note, facts):
    """Returns whether a command just printed the note or its file. If a command did, the thread has already read the
    note.
    """
    # If a result is too long, Claude Code saves it in a file and gives the thread only the start. The function then
    # cannot find out whether the thread read the note. In that case, the function returns false.
    result = "" if facts.get("cut") else facts["result"]
    return note["text"] in result or pile.in_toml(note["text"]) in result


def notes_to_show(record, facts, most, clones):
    """Returns the notes to show now, and updates the record of the thread. A thread never gets its own notes."""
    others = [note for note in copy_of_the_pile() if note["from"] != record["title"]]
    notes = [note for note in others if note["name"] not in record["shown"]]
    notes = [note for note in notes if not was_printed(note, facts) and not pile.is_over(note, pile.now())]
    found = [(note, reason_for(record, note, facts)) for note in notes]
    found = [(note, why) for note, why in found if why and not was_left_out(record, note, why)]
    # The program does not wait for one answer before it asks about the next note, because GitHub can take a few seconds
    # to answer.
    with ThreadPoolExecutor(16) as several_at_once:
        true = list(several_at_once.map(lambda pair: still_true(pair[0], clones, record["asked"]), found))
    found = [pair for pair, is_true in zip(found, true, strict=True) if is_true]  # nomut - both have the same length
    shown, waiting, left_out = choose(pile.sort_by_trigger(found), record["shown"].values(), most)
    record["shown"] |= {note["name"]: why for note, why in shown}
    record["waiting"] = {note["name"]: why for note, why in waiting}
    record["left_out"] |= {note["name"]: why for note, why in left_out}
    return shown, left_out


def record_from_shared_folder(session):
    """Returns the title and the notes of a thread from its file in `pile/delivered`. If a thread pauses for a long
    time, claude.ai can give it a new computer. The record on the old computer is then gone.
    """
    try:
        lines = (pile.pile() / "delivered" / f"{session}.tsv").read_text(encoding="utf-8").splitlines()
    except FileNotFoundError:
        return {}
    rows = [line.split("\t") for line in lines if not line.endswith(ITS_BUILDER)]
    record = {"title": rows[-1][4] if rows else "", "shown": {}, "left_out": {}}
    for _, what, name, why, _ in rows:
        cause, _, one = why.partition(" ")
        record["shown" if what == "shown" else "left_out"][name] = [cause, one]
    return record | {"knows_start": bool(record["title"])}


def record_of(session, builder):
    """Returns the file with the record of a thread, and the record itself. The record has the title of the thread, the
    files that the thread changed, and the notes that the thread got. The record has the trigger of each note too. A
    builder has its own record, because a builder has not seen the notes that its thread got.
    """
    record = {"new": False, "title": "", "knows_start": False, "changed": [], "asked": {}}
    record |= {"shown": {}, "waiting": {}, "left_out": {}}
    file = pile.SESSIONS / f"{session}.json"
    record |= saved_in(file) or record_from_shared_folder(session)
    if builder:
        file = pile.SESSIONS / f"{session}-{builder}.json"  # nomut - any name with both IDs works
        record |= {"shown": {}, "waiting": {}, "left_out": {}} | saved_in(file)
    # If another version of the plugin saved the record, a trigger can have a name that this version does not use. The
    # program then takes the note off the waiting list. The note still comes when one of its triggers fits.
    record["waiting"] = {name: why for name, why in record["waiting"].items() if why[0] in pile.TRIGGERS}
    return file, record


def start_again(record):
    """Puts every note back on the waiting list, because the thread may have lost its notes. The program then shows a
    few of them after each action.
    """
    record["waiting"] |= record["left_out"] | record["shown"]
    record |= {"shown": {}, "left_out": {}}


def write_down(session, title, shown, left_out):
    """Records what happened to each note. The agents that look for problems in our way of working read these records in
    the folder `pile/delivered`.
    """
    lines = [("shown", *pair) for pair in shown] + [("left out", *pair) for pair in left_out]
    if not lines:
        return

    folder = pile.pile() / "delivered"
    folder.mkdir(exist_ok=True)
    with (folder / f"{session}.tsv").open("a", encoding="utf-8") as file:
        for what, note, (cause, one) in lines:
            row = [f"{pile.now():%Y-%m-%dT%H:%M:%SZ}", what, note["name"], f"{cause} {one}", title]
            file.write("\t".join(" ".join(part.split()) for part in row) + "\n")


def learn_start(event, record):
    """If the record does not have the title yet, this function reads the first messages. Returns the title and the text
    of those messages. If the title is missing, also returns a message for the coordinator.
    """
    if record["knows_start"]:
        return {}, ""
    first = first_messages(event)
    facts = start_facts(first)
    # Claude Code can write the transcript a moment late. If the title is missing, the program looks again after the
    # first action of the thread.
    last_try = event["hook_event_name"] != "UserPromptSubmit"
    record |= {"title": facts["title"], "knows_start": bool(facts["title"]) or last_try}
    # The main chat of the project has no title. A thread always has a title. If the program finds no messages at all,
    # we assume that it could not read the transcript. After a pause, Claude Code can start again on a new computer. The
    # transcript on that computer may not have the first messages. For this reason, the program reports a missing title
    # only in a new session.
    missing = last_try and not facts["title"] and (IN_A_THREAD in first or not first.strip())
    return facts, NO_TITLE if missing and record["new"] else ""


def answer(event):
    """Returns the text for Claude after one event. If no note fits, the text is empty."""
    name, session = event["hook_event_name"], re.sub(r"[^a-zA-Z0-9-]", "", event["session_id"])
    # A reviewer gets only its brief. A builder may see the notes, because it works for the thread.
    helper = re.sub(r"[^a-zA-Z0-9-]", "", event.get("agent_id") or "")
    if helper and event.get("agent_type") != "builder":
        return ""

    shown, left_out, problem, handoffs = [], [], "", ""
    with locked(session):
        file, record = record_of(session, helper)
        if name == "SessionStart":
            copy_of_the_pile()
            record["new"] = event.get("source") == "startup"
            if event.get("source") in ("compact", "clear"):
                start_again(record)
        elif name == "UserPromptSubmit":
            facts, _ = learn_start(event, record)
            if facts:
                handoffs = handoffs_named_in(facts["text"]) if facts["title"] else ""
                shown, left_out = notes_to_show(record, facts, AT_THE_START, clones_of(event))
        else:
            clones = clones_of(event)
            with ThreadPoolExecutor(8) as several_at_once:
                changed = set().union(*several_at_once.map(changed_files, clones))
            facts = action_facts(event, changed - set(record["changed"]))
            record["changed"] = sorted(changed)
            start, problem = ({}, "") if helper else learn_start(event, record)
            if start:
                handoffs = handoffs_named_in(start["text"]) if start["title"] else ""
                facts |= {"title": start["title"], "text": start["text"], "steps": facts["steps"] | start["steps"]}
            shown, left_out = notes_to_show(record, facts, FOR_ONE_ACTION, clones)

        # If the shared folder fails, the thread gets the notes after its next action.
        write_down(session, f"{record['title']} {ITS_BUILDER if helper else ''}", shown, left_out)
        save(record, file)

    return "\n\n".join(filter(None, [problem, problem_of_notes(), handoffs, pile.printed(shown) if shown else ""]))


def type_and_line(error, program):
    """Returns the type of an error, and the line in a program where the error happened. Leaves out the text of the
    error, because the text can quote a file into which every thread can write.
    """
    lines = [one.lineno for one in traceback.extract_tb(error.__traceback__) if one.filename == program]
    return f"{type(error).__name__} in line {lines[-1]} of {Path(program).name}"


def report(work, error):
    """If a part of the plugin fails, returns a message about the error for Claude. Claude gets the same error at most
    once an hour.
    """
    pile.SESSIONS.mkdir(mode=0o700, parents=True, exist_ok=True)
    file = pile.SESSIONS / "broken.json"
    told = saved_in(file)
    if time.time() - told.get(error, 0) < SECONDS_BETWEEN_REPORTS:
        return ""
    save(told | {error: time.time()}, file)
    return f"The dispatch-r-rules plugin broke while it {work}. Tell the coordinator:\n{error}"


def main():
    event = {}
    try:
        if not settings.in_project():
            return
        event = json.load(sys.stdin)
        text = answer(event)
    # The program catches every error, because a mistake in this program must never stop the work of a thread.
    except Exception:  # noqa: BLE001
        text = report("looked for notes from other threads", traceback.format_exc())
    if text:
        output = {"hookEventName": event.get("hook_event_name", "PostToolUse"), "additionalContext": text}
        print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
