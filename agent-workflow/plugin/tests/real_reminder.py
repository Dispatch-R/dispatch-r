"""Runs two turns in a real Claude Code (https://claude.com/product/claude-code) that has the plugin, and checks that
Claude gets the reminder once.

The program makes a copy of the plugin with settings of its own, and a list with one piece that can start. In the first
turn, Claude runs a command and then has to name the command from the reminder. Claude can do that only if it got the
text of the reminder. In the second turn, Claude runs the same command and gets no reminder, because it got one a
moment before.

    python3 agent-workflow/plugin/tests/real_reminder.py

The program needs the command `claude`. Each run costs four short answers of the smallest Claude model. The program
cannot test the main chat of a project on claude.ai, because that chat runs Claude Code in another way.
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
SETTINGS = 'files = "{folder}"\nmark = ""\n[reminder]\nfile = "can-start.json"\ncommand = "show-next-train"\n'
QUESTION = (
    "Run the command `echo hello` once. If a reminder about work that can start came with its result, answer with the"
    " command that the reminder names. If this result had no reminder, answer only with the word NONE."
)
SESSION = "cse_test"


def turn(folder, plugin, *more):
    """Runs one turn. Returns the last answer of Claude, and the ID of the conversation."""
    command = ["claude", "-p", "--model", "haiku", "--output-format", "json", "--tools", "Bash"]
    command += ["--allowedTools", "Bash(echo hello)", "--strict-mcp-config", "--plugin-dir", str(plugin), *more]
    environment = os.environ | {"CLAUDE_CODE_REMOTE_SESSION_ID": SESSION, "XDG_CACHE_HOME": str(folder / "records")}
    done = subprocess.run(
        command, input=QUESTION, cwd=folder, env=environment, text=True, capture_output=True, timeout=300, check=True
    )
    printed = json.loads(done.stdout)
    return printed["result"], printed["session_id"]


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

    if "show-next-train" not in first or "show-next-train" in second:
        sys.exit(
            "Claude should get the reminder in the first turn and no reminder in the second turn.\n"
            f"The first answer: {first}\nThe second answer: {second}"
        )
    print("Claude got the reminder after its first action, and no second reminder.")


if __name__ == "__main__":
    main()
