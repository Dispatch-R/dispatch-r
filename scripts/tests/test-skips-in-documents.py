"""Asks scripts/review-gate.py about each `SKIP` command in checks.md and llm-agents.md.

The review guard should refuse `SKIP=check-change-size`, because only the owner
may use it. If the guard refuses any of the remaining commands, an agent cannot
follow our documents, and the test fails. Run it from anywhere:

    python3 scripts/tests/test-skips-in-documents.py
"""

import json
import os
import re
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# Claude Code (https://claude.com/product/claude-code) sets this variable when an
# agent runs a command. Without the variable, the guard refuses every push.
ENVIRONMENT = {**os.environ, "CLAUDE_CODE_CHILD_SESSION": "1"}
PAGES = ("docs/process/checks.md", "docs/process/llm-agents.md")


def is_refused(command):
    event = json.dumps({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": "/work"})
    guard = [sys.executable, str(ROOT / "scripts/review-gate.py"), "guard"]
    done = subprocess.run(guard, input=event, env=ENVIRONMENT, capture_output=True, text=True, check=True)
    return '"deny"' in done.stdout


class SkipsInDocuments(unittest.TestCase):
    def test_the_guard_refuses_only_the_command_that_belongs_to_the_owner(self):
        text = " ".join((ROOT / page).read_text(encoding="utf-8") for page in PAGES)
        skips = set(re.findall(r"\bSKIP=[\w,-]+", text))
        self.assertIn("SKIP=check-protected-files", skips)
        self.assertEqual({skip for skip in skips if is_refused(f"{skip} git push")}, {"SKIP=check-change-size"})


if __name__ == "__main__":
    unittest.main()
