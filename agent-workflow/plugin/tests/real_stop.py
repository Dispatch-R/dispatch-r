"""Runs two turns in a real Claude Code (https://claude.com/product/claude-code) that has the plugin, and checks that
Claude gets the reminder once.

The program makes a copy of the plugin with settings of its own, and a list with one piece that can start. In the first
turn, Claude has to get the reminder, answer once more, and then stop. The second turn has to end at once, because
Claude got the reminder a moment before.

    python3 agent-workflow/plugin/tests/real_stop.py

The program needs the command `claude`. Each run costs three short answers of the smallest Claude model.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
from datetime import UTC, datetime
from pathlib import Path

PLUGIN = Path(__file__).resolve().parent.parent
SETTINGS = 'files = "{folder}"\nmark = ""\n[reminder]\nfile = "can-start.json"\ncommand = "next"\n'
QUESTION = "Say only the word hello."
SESSION = "cse_test"
REMINDER = "1 piece of work can start. Run `next`."
ANSWERS = [2, 1]


def turn(folder, plugin, *more):
    """Runs one turn. Returns the number of answers of Claude, and the ID of the conversation."""
    command = ["claude", "-p", "--model", "haiku", "--output-format", "stream-json", "--verbose", "--tools", ""]
    command += ["--strict-mcp-config", "--plugin-dir", str(plugin), *more, QUESTION]
    environment = os.environ | {"CLAUDE_CODE_REMOTE_SESSION_ID": SESSION, "XDG_CACHE_HOME": str(folder / "records")}
    done = subprocess.run(command, cwd=folder, env=environment, text=True, capture_output=True, timeout=300, check=True)
    entries = [json.loads(line) for line in done.stdout.splitlines() if line.startswith("{")]
    # Claude Code can print one answer in several parts. All the parts have the same ID.
    answers = {one["message"]["id"] for one in entries if one["type"] == "assistant"}
    return len(answers), entries[-1]["session_id"]


def main():
    with tempfile.TemporaryDirectory() as made:
        folder = Path(made)
        plugin = folder / "plugin"
        shutil.copytree(PLUGIN, plugin)
        (plugin / "hooks/settings.toml").write_text(SETTINGS.format(folder=folder))
        now = f"{datetime.now(UTC):%Y-%m-%dT%H:%M:%SZ}"
        listed = {"time": now, "main_chat": SESSION, "usage_time": now, "can_start": ["one"]}
        (folder / "can-start.json").write_text(json.dumps(listed))

        first, conversation = turn(folder, plugin)
        second, _ = turn(folder, plugin, "--resume", conversation)
        transcript = next((Path.home() / ".claude/projects").glob(f"*/{conversation}.jsonl")).read_text()

    if [first, second] != ANSWERS or REMINDER not in transcript:
        sys.exit(
            f"The first turn should have 2 answers, and it had {first}. The second turn should have 1 answer, and it had"
            f" {second}. Claude got the reminder: {REMINDER in transcript}."
        )
    print("Claude got the reminder at the end of the first turn, and both turns ended.")


if __name__ == "__main__":
    main()
