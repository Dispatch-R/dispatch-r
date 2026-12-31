#!/usr/bin/env python3
"""Checks the wording of the text that scripts/describe-risk.py writes.

The text becomes part of a pull request's description. If an LLM agent wrote the
rest of the description, a check on GitHub (https://github.com/) also reads this
text. That check would then fail because of a sentence that the author did not
write. Vale (https://vale.sh/) has to be on the path. Run the script from the
repository root:

    pip install -r tools/requirements-dev.txt
    python3 scripts/tests/test-risk-wording.py
"""

import importlib.util
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("describe_risk", SCRIPTS / "describe-risk.py")
describe_risk = importlib.util.module_from_spec(spec)
spec.loader.exec_module(describe_risk)

# One file for each reason that the script can give.
FILES = [
    "docs/architecture/0010-train-safety.md",
    "crates/dispatchrr-server-shell/src/backups.rs",
    "crates/a/src/lib.rs",
    "docs/architecture/0002-translation.md",
    "docs/VISION.md",
    "scripts/check-links.py",
    "a-new-type-of.file",
    "README.md",
]


class RiskWording(unittest.TestCase):
    def test_every_reason_passes_the_wording_rules(self):
        reasons = [describe_risk.level([], 0, [file])[1] for file in FILES]
        reasons += [describe_risk.level(["a"], 0, [])[1], describe_risk.level([], 1, [])[1]]
        self.assertEqual(len(set(reasons)), len(reasons))

        self.check_wording("\n\n".join(f"**Risk: high.** {reason}" for reason in reasons))

    def test_a_file_name_that_contains_a_project_name_passes_the_wording_rules(self):
        names = describe_risk.short_names(["ruff.toml", "clippy.toml", "lychee.toml"])
        self.check_wording(describe_risk.list_changed(names, "tool", "tools"))

    def test_the_whole_text_passes_the_wording_rules(self):
        self.check_wording(describe_risk.describe("HEAD"))

    def check_wording(self, text):
        with tempfile.TemporaryDirectory() as folder:
            description = Path(folder, "description.md")
            description.write_text(text, encoding="utf-8")
            # The second command has more rules, and it checks only the text of agents.
            for command in (
                ["vale", "--config", str(SCRIPTS.parent / ".vale.ini")],
                [sys.executable, str(SCRIPTS / "check-agent-wording.py")],
            ):
                with self.subTest(command=command[-1]):
                    done = subprocess.run([*command, str(description)], check=False, capture_output=True, text=True)
                    self.assertEqual(done.returncode, 0, done.stdout + done.stderr)


if __name__ == "__main__":
    unittest.main()
