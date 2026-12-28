"""Starts Claude Code (https://claude.com/product/claude-code) the way the project starts a thread, and checks that the
plugin shows the notes for the start of a thread.

A new thread gets several messages, and Claude Code runs the plugin only for the last message. If the project changes
how it sends these messages, the other tests do not notice. This program copies the messages from the transcript of a
real thread, and sends them to a new Claude Code. In the real thread, Claude Code recorded some messages without sending
them to Claude. The new Claude Code records the same messages without sending them. Then the program looks at what the
plugin did. The new Claude can't start the work that the messages describe, because it has no tools.

Before you upload a new version of the plugin, run this in a new thread, because the project can change how it starts
threads:

    python3 agent-workflow/plugin/tests/real_start.py                      copies the thread in which it runs
    python3 agent-workflow/plugin/tests/real_start.py --transcript FILE    copies another thread

The program needs the command `claude`. Each run costs one short answer of the smallest Claude model.
"""

import argparse
import datetime
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path

PLUGIN = Path(__file__).resolve().parent.parent
TRANSCRIPTS = Path.home() / ".claude/projects"
MARK = "This note tests the start of a thread."
NOTE = """text = "{mark}"
check = ""
from = "Another thread"
time = {today}T00:00:00Z
[when]
{when}
[until]
date = {today}
"""


def first_messages(transcript):
    """Returns the messages before Claude first answered. Each message comes with a value that is True or False. If
    Claude Code recorded the message without sending it to Claude, the value is True.
    """
    messages = []
    with transcript.open(encoding="utf-8") as lines:
        for entry in map(json.loads, lines):
            if entry.get("type") == "assistant":
                return messages
            if entry.get("type") == "user":
                messages.append((entry["message"]["content"], bool(entry.get("queueTranscriptOnly"))))
    sys.exit(f"In {transcript}, Claude has not answered yet.")


def test_copy(folder, title):
    """Returns a copy of the plugin that has only two test notes. The first note fits the title. The second note fits
    the start of every thread.
    """
    plugin = folder / "plugin"
    shutil.copytree(PLUGIN, plugin, ignore=shutil.ignore_patterns("tests", "__pycache__"))
    (plugin / "hooks/settings.toml").write_text(f'files = "{folder}"\n', encoding="utf-8")
    (folder / "pile").mkdir()
    today = datetime.datetime.now(tz=datetime.UTC).date()
    words = " ".join(re.findall(r"\w+", title)[:2])
    for name, when in (("fits-the-title", f'title = ["{words}"]'), ("fits-every-start", 'step = ["start"]')):
        (folder / "pile" / f"{name}.toml").write_text(NOTE.format(mark=MARK, when=when, today=today))
    return plugin


def start(plugin, messages, folder):
    """Starts Claude Code with the messages, and returns everything that it printed."""
    lines = []
    for content, only_written in messages:
        line = {"type": "user", "message": {"role": "user", "content": content}, "uuid": str(uuid.uuid4())}
        line |= {"parent_tool_use_id": None, "session_id": ""}
        lines.append(json.dumps(line | ({"shouldQuery": False} if only_written else {})))
    command = ["claude", "-p", "--model", "haiku", "--input-format", "stream-json", "--output-format", "stream-json"]
    command += ["--verbose", "--tools", "", "--strict-mcp-config", "--max-turns", "1", "--plugin-dir", str(plugin)]
    work = folder / "work"
    work.mkdir()
    # The plugin keeps its record of the thread in this folder.
    environment = os.environ | {"XDG_CACHE_HOME": str(folder / "cache")}
    done = subprocess.run(
        command,
        input="\n".join(lines) + "\n",
        env=environment,
        cwd=work,
        text=True,
        capture_output=True,
        timeout=300,
        check=False,
    )
    return done.stdout + done.stderr


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--transcript", type=Path, help="the transcript of a thread that the project started")
    file = parser.parse_args().transcript
    if not file:
        name = f"{os.environ.get('CLAUDE_CODE_SESSION_ID', 'none')}.jsonl"
        file = next(TRANSCRIPTS.glob(f"*/{name}"), None) or sys.exit(f"There is no transcript {name}.")

    messages = first_messages(file)
    print(f"The thread has {len(messages)} first messages. Claude got {sum(not only for _, only in messages)} of them.")
    title = re.search(r'Thread title: \\?"(.*?)\\?"', json.dumps(messages, ensure_ascii=False))
    if not title:
        sys.exit("The first messages have no title. The plugin and this program look for it in the wrong place.")

    with tempfile.TemporaryDirectory() as made:
        folder = Path(made)
        printed = start(test_copy(folder, title[1]), messages, folder)
        records = list((folder / "cache").glob("*/*-*.json"))
        saved = [json.loads(one.read_text()) for one in records]
        seen = [file.read_text() for one in records for file in TRANSCRIPTS.glob(f"*/{one.stem}.jsonl")]
        delivered = "".join(one.read_text() for one in (folder / "pile" / "delivered").glob("*.tsv"))

    problems = []
    if [one["title"] for one in saved] != [title[1]]:
        problems.append(f"The plugin should save the title {title[1]!r}. It saved {saved}.")
    problems += [
        f"The new Claude did not get the note {name}."
        for name in ("fits-the-title", "fits-every-start")
        if name not in delivered
    ]
    if not any(MARK in one for one in seen):
        problems.append("The transcript of the new Claude does not have the text of the notes.")
    if problems:
        sys.exit("\n".join([*problems, "What Claude Code printed last:", printed[-600:]]))
    print(f"The plugin saved the title {title[1]!r}, and the new Claude got both test notes at the start.")


if __name__ == "__main__":
    main()
