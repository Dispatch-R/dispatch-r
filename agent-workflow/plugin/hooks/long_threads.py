"""Asks an agent not to send new work to a thread that already has a long conversation.

Every step of an agent reads the whole conversation again. For this reason, new work costs more in a long conversation
than in a new thread. See agent-workflow/costs.md in our repository.

Claude Code (https://claude.com/product/claude-code) runs this program at three moments:

- **When a thread ends a turn:** the program saves the length of the conversation in the shared folder. Other threads
  can then read the length. The number comes from the transcript, the file in which Claude Code keeps the conversation.
- **Before an agent sends a message to a thread:** check_call.py runs the check in this file. If the thread has a long
  conversation, the program refuses the message once and asks whether the message has new work.
- **When a person writes in a long thread:** the program reminds Claude to ask for a new thread if the person wants
  something new. The program never stops a message from a person.

A program can measure a conversation, but it cannot find out whether a message has new work. "Please repair the test too" can
be a correction or a new task. For this reason, the agent that sends the message decides. If the message belongs to the
work of the thread, the agent sends it again, and the program lets it through. In this way, an answer or a correction
still reaches the thread.

We thought about three rules that need no answer from the agent, and each of them is wrong too often. New work can come
in a short message, so the program cannot look at the length. A message can mention other work just to say which thread has it. A message can
also quote the owner, and the owner can ask for new work too. A model could judge each message, but the agent that
wrote the message already knows the answer.

We looked for a program that does this already. A setting of Claude Code, `crossSessionInbound`, can turn off every
message from other sessions, but it cannot ask about one message. The program ccusage
(https://github.com/ryoppippi/ccusage) counts tokens on one computer, and our threads run on several computers.
"""

import json
import os
import re
import sys
import traceback
from datetime import timedelta
from pathlib import Path

# hooks.json starts Python (https://www.python.org/) with -I. Python then looks for our other programs only in the
# folders that this line adds.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import pile
import settings
import show_notes
import usage_limit

# In a project on claude.ai, an agent sends a message to a thread with this tool. hooks.json has the same name.
MESSAGE_THREAD = "mcp__hearthbot__message_thread"
# After a refusal, the agent can send the message again within this time.
TIME_TO_ANSWER = timedelta(minutes=10)
ITS_THREAD = re.compile(r'<thread ts="(\w+)"')
FROM_A_PERSON = re.compile(r'<message\b(?=[^>]*\bfrom="human")(?=[^>]*\btrust="principal")')
PARTS_OF_A_REQUEST = ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")
START_OF_THE_MESSAGE = 100


def wanted():
    return settings.SETTINGS.get("long_threads", {})


def folder():
    return settings.FILES / wanted()["folder"]


def size_file(thread):
    return folder() / f"{re.sub(r'[^a-zA-Z0-9_]', '', thread)}.json"


def entries(event):
    """Yields each entry of the transcript. Claude Code may still be writing the last line, so the function skips a
    line that it cannot read.
    """
    file = Path(event.get("transcript_path", ""))
    if not file.is_file():
        return
    with file.open(encoding="utf-8") as transcript:
        for line in transcript:
            try:
                yield json.loads(line)
            except ValueError:
                continue


def texts_of(entry):
    """Returns the text of a message to the thread. The function skips the results of tools, because a result can quote a
    message to another thread.
    """
    content = entry.get("content") or (entry.get("message") or {}).get("content")
    parts = content if isinstance(content, list) else [{"type": "text", "text": content}]
    return "\n".join(part.get("text") or "" for part in parts if part.get("type") == "text")


def measured(event):
    """Returns the ID of the thread that the messages name, and the number of tokens in the last request to Claude."""
    found = ITS_THREAD.search(event.get("prompt", ""))
    thread, tokens = found[1] if found else "", 0
    for entry in entries(event):
        if entry.get("type") == "assistant" and not entry.get("isSidechain"):
            usage = entry["message"].get("usage") or {}
            tokens = sum(usage.get(part) or 0 for part in PARTS_OF_A_REQUEST) or tokens
        elif entry.get("type") in ("user", "queue-operation") and (found := ITS_THREAD.search(texts_of(entry))):
            thread = found[1]
    return thread, tokens


def size_of_this_thread(event):
    """Returns the facts about the thread in which the program runs. In the main chat of the project, returns `None`.

    The messages in the main chat name threads too. Only the first messages of a thread have a title. If a thread pauses
    for a long time, claude.ai can give it a new computer without the first messages. The program then
    looks at the file that it saved for the thread before the pause. That file names the session of the thread.
    """
    thread, tokens = measured(event)
    if not thread:
        return None

    session = os.environ.get("CLAUDE_CODE_REMOTE_SESSION_ID") or event["session_id"]
    saved = show_notes.saved_in(size_file(thread))
    title = show_notes.start_facts(show_notes.first_messages(event))["title"]
    if not title and saved.get("session") != session:
        return None

    # Claude Code shortens a conversation that gets too long. The thread has still done a lot of work, so the program
    # also keeps the greatest length.
    return {
        "session": session,
        "tokens": tokens,
        "most": max(tokens, saved.get("most", 0)),
        "time": usage_limit.as_text(pile.now()),
        "topic": title or saved["topic"],
    }, size_file(thread)


def is_long(size):
    return size.get("most", 0) > wanted()["most_tokens"]


def question(size):
    """Returns the text of a refusal. The text asks whether the message has new work, and names the step for each answer."""
    minutes = TIME_TO_ANSWER // timedelta(minutes=1)
    decide = (
        f" First save the decision about that thread:\n{settings.DECIDE} decide --help\n"
        " If an earlier decision names the old thread, change that decision:\n"
        f'{settings.DECIDE} change TITLE --thread new --note NOTE --newer-than TIME --reason "..."\n'
        " If the new thread needs no handoff note, use --nothing-before in place of --note and --newer-than."
        if settings.DECIDE
        else ""
    )
    return (
        f'The thread "{size["topic"]}" has had a conversation of {size["most"]:,} tokens, and each new step reads the'
        " conversation again. Does your message belong to the work of that thread? Examples are an answer, a correction,"
        " or a request to finish the work or to write a note about it.\n"
        f"- If it does, send the same message again within {minutes} minutes. It then goes through.\n"
        "- If it has new work, give the work to a new thread. If you cannot start a thread, ask the coordinator to"
        " start it. If the new thread needs facts from the old thread, first ask the old thread to bring its handoff note"
        " up to date. Name that note in the instructions. The new thread then gets the note and the owner's"
        f" words when it starts.{decide}"
    )


def check(event):
    """Returns why an agent should not send a message yet. If the message can go through, returns an empty text."""
    if not wanted().get("folder"):
        return ""

    thread = event["tool_input"].get("thread_id", "")
    size = show_notes.saved_in(size_file(thread))
    if not is_long(size):
        return ""

    session, text = event["session_id"], event["tool_input"].get("text", "")
    sent_again = was_refused(session, f"{thread} {text}")
    log = folder() / "log" / f"{session}.tsv"
    usage_limit.add_line(log, "sent" if sent_again else "asked", thread, text[:START_OF_THE_MESSAGE])
    return "" if sent_again else question(size)


def was_refused(session, message):
    """Returns whether the program refused the same message in the last 10 minutes. If not, saves that it refuses the
    message now.
    """
    now = pile.now()
    name = f"{session}-asked"  # nomut - any other name works too
    with show_notes.locked(name):
        file = pile.SESSIONS / f"{name}.json"  # nomut - any other name works too
        saved = show_notes.saved_in(file)
        refused = {one: at for one, at in saved.items() if now - usage_limit.as_time(at) <= TIME_TO_ANSWER}
        found = refused.pop(message, None)
        if not found:
            refused[message] = now.isoformat()
        show_notes.save(refused, file)
    return bool(found)


def answer(event):
    """Returns the text for Claude after one event. The text is usually empty."""
    from_a_person = FROM_A_PERSON.search(event.get("prompt", ""))
    if not wanted().get("folder") or (event["hook_event_name"] != "Stop" and not from_a_person):
        return ""

    found = size_of_this_thread(event)
    if not found:
        return ""

    size, file = found
    if event["hook_event_name"] == "Stop":
        usage_limit.save(size, file)
        return ""
    if not is_long(size):
        return ""
    return (
        f"This thread has had a conversation of {size['most']:,} tokens, and each new step reads the conversation again."
        " If the person answers you, corrects you, or writes about the work of this thread, go on as usual. If the"
        " person asks for new work, do not start it here. Bring your handoff note up to date if the new work needs it."
        " Then ask the coordinator for a new thread, attach the person's message, and name the note. Tell the person in"
        " one line that you asked for a new thread. If the person wants the new work in this thread, do it here."
    )


def main():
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
            text = show_notes.report("measured the conversation", traceback.format_exc())
    if text:
        output = {"hookEventName": event.get("hook_event_name", "Stop"), "additionalContext": text}
        print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
