#!/usr/bin/env python3
"""Tests scripts/name-models.py on a throwaway repository and made-up session logs.

Run the tests from the repository root:

    python3 scripts/tests/test-name-models.py
"""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "name-models.py"
# A commit hook sets variables that start with GIT_. If the tests kept those
# variables, the tests would change your own repository. Variables that start with
# CLAUDE lead to the log of your own session.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith(("GIT_", "CLAUDE"))}
IDENTITY = ("-c", "user.name=test", "-c", "user.email=test@example.invalid")
MESSAGE = "Paint the car\n\nIt was rusty.\n"
OPUS = "claude-opus-5-6"
SONNET = "claude-sonnet-5-6"
# These commands name src/car.rs, but write nothing to it.
READING = (
    'grep -n "fn paint() -> Car" src/car.rs',
    'rg "=>" src/car.rs',
    'grep -c "a > b" src/car.rs',
    "grep -n write_text src/car.rs",
    "git diff --patch src/car.rs",
    "sed -n 5p src/car.rs; sed -i s/a/b/ other.rs",
    "sed -i s/a/b/ other/car.rs",
    "echo red > other/car.rs",
    "python3 scripts/count.py src/car.rs",
    "cat <<'END'\necho red > src/car.rs\nEND",
    "cat src/car.rs > /tmp/copy",
)
# The repository's only commit is from this time. The time of each step in
# the logs is counted in seconds from this time.
START = 1_800_000_000


class NameModels(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = Path(folder.name).resolve()
        self.clone = self.top / "clone"
        (self.clone / "src").mkdir(parents=True)
        self.project = self.top / "settings" / "projects" / "clone"
        self.environment = ENVIRONMENT | {
            "CLAUDE_CONFIG_DIR": str(self.top / "settings"),
            "CLAUDE_CODE_SESSION_ID": "session",
        }
        self.git("init", "-q", "-b", "main")
        self.commit("Start\n")
        self.stage()
        # The commands that run a commit come last.
        self.log("session.jsonl", OPUS, "low", (90, "Bash", {"command": "git commit -F message.txt"}))

    def git(self, *arguments):
        dates = {"GIT_AUTHOR_DATE": f"{START} +0000", "GIT_COMMITTER_DATE": f"{START} +0000"}
        command = ["git", *IDENTITY, *arguments]
        return subprocess.check_output(command, cwd=self.clone, env=ENVIRONMENT | dates, text=True).strip()

    def commit(self, message):
        (self.clone / "src" / "car.rs").write_text(message, encoding="utf-8")
        self.git("add", "--all")
        self.git("commit", "-q", "-m", message)

    def stage(self):
        (self.clone / "src" / "car.rs").write_text("red", encoding="utf-8")
        self.git("add", "--all")

    def log(self, name, model, effort, *steps, **more):
        """Adds steps to a log, in the form that version 2.1 of Claude Code (https://claude.com/product/claude-code) writes. Each step is its time, its tool, and the tool's input."""
        path = self.project / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("a", encoding="utf-8") as lines:
            for time, tool, details in steps:
                stamp = datetime.fromtimestamp(START + time, timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")
                use = {"type": "tool_use", "name": tool, "input": details}
                content = [{"type": "text", "text": "I will paint it."}, use]
                entry = {"type": "assistant", "timestamp": stamp, "message": {"model": model, "content": content}}
                lines.write(json.dumps(entry | ({"effort": effort} if effort else {}) | more) + "\n")

    def helper(self, *steps, model=SONNET, effort="high", **more):
        self.log("session/subagents/agent-1.jsonl", model, effort, *steps, **more)

    def run_script(self, text, *arguments):
        path = self.top / "message.txt"
        path.write_text(text, encoding="utf-8")
        command = [sys.executable, str(SCRIPT), *arguments, str(path)]
        done = subprocess.run(
            command, cwd=self.clone, env=self.environment, capture_output=True, text=True, check=False
        )
        self.assertEqual((done.returncode, done.stdout, done.stderr), (0, "", ""))
        return path.read_text(encoding="utf-8")

    def assert_names(self, *names, text=MESSAGE):
        self.assertEqual(self.run_script(text), MESSAGE + "\n" + "".join(f"Assisted-by: {name}\n" for name in names))

    def test_names_the_model_that_commits(self):
        self.assert_names("Claude Opus 5.6 Low")

    def test_names_only_the_helper_that_wrote_the_change(self):
        self.helper((5, "Edit", {"file_path": str(self.clone / "src" / "car.rs")}))
        self.assert_names("Claude Sonnet 5.6 High")

    def test_names_each_model_once_in_the_order_of_its_work(self):
        edit = {"file_path": str(self.clone / "src" / "car.rs")}
        self.helper((5, "Edit", edit), (6, "Edit", edit))
        self.log("session.jsonl", OPUS, "low", (7, "Write", edit))
        self.assert_names("Claude Sonnet 5.6 High", "Claude Opus 5.6 Low")

    def test_names_the_models_of_every_staged_file(self):
        (self.clone / "src" / "engine.ipynb").write_text("{}", encoding="utf-8")
        self.git("add", "--all")
        self.helper((5, "Edit", {"file_path": str(self.clone / "src" / "car.rs")}))
        notebook = {"notebook_path": str(self.clone / "src" / "engine.ipynb")}
        self.log("session.jsonl", OPUS, "low", (7, "NotebookEdit", notebook))
        self.assert_names("Claude Sonnet 5.6 High", "Claude Opus 5.6 Low")

    def test_tells_a_file_in_the_top_folder_from_others_with_its_name(self):
        self.git("reset", "-q", "--hard")
        (self.clone / "Cargo.toml").write_text("red", encoding="utf-8")
        self.git("add", "--all")
        others = (
            ("Edit", {"file_path": str(self.clone / "src" / "Cargo.toml")}),
            ("Bash", {"command": "sed -i s/a/b/ src/Cargo.toml"}),
            ("Bash", {"command": "echo red > src/Cargo.toml"}),
        )
        self.helper(*((5, tool, details) for tool, details in others))
        self.assert_names("Claude Opus 5.6 Low")
        top = self.clone / "Cargo.toml"
        for tool, details in (
            ("Edit", {"file_path": str(top)}),
            ("Bash", {"command": f"sed -i s/a/b/ {top}"}),
            ("Bash", {"command": "sed -i s/a/b/ Cargo.toml"}),
            ("Bash", {"command": "git apply <<'END'\n+++ b/Cargo.toml\nEND"}),
        ):
            with self.subTest(tool=tool, details=details):
                (self.project / "session/subagents/agent-1.jsonl").unlink()
                self.helper((5, tool, details))
                self.assert_names("Claude Sonnet 5.6 High")

    def test_finds_shell_commands_that_write_to_a_staged_file(self):
        commands = (
            "cat > src/car.rs <<'END'\nred\nEND",
            "echo red | tee -a src/car.rs",
            "cd src && sed -i 's/blue/red/' car.rs",
            'python3 -c \'from pathlib import Path; Path("src/car.rs").write_text("red")\'',
            "python3 - <<'END'\nopen('src/car.rs', 'w').write(\"it's red\")\nEND",
            "git apply <<'END'\n+++ b/src/car.rs\nEND",
            "patch -p1 <<END\n+++ b/src/car.rs\nEND",
            "perl -pi -e 's/a > b/c/' ./src/car.rs",
            'echo red >| "$PWD/src/car.rs"',
            "cd /tmp; echo red >../clone/src/car.rs",
            "for part in door roof; do sed --in-place s/a/b/ src/car.rs; done",
        )
        for command in commands:
            with self.subTest(command=command):
                self.helper((5, "Bash", {"command": command}))
                self.assert_names("Claude Sonnet 5.6 High")
                (self.project / "session/subagents/agent-1.jsonl").unlink()

    def test_skips_steps_that_did_not_write_the_change(self):
        car = str(self.clone / "src" / "car.rs")
        self.helper(
            (5, "Read", {"file_path": car}),
            (5, "Edit", {"file_path": str(self.clone / "src" / "sidecar.rs")}),
            (5, "Bash", {"command": "cat src/car.rs 2>&1 | head"}),
            (5, "Bash", {"command": "echo red > src/sidecar.rs"}),
            *((5, "Bash", {"command": command}) for command in READING),
            # This edit is in the last commit already.
            (-5, "Edit", {"file_path": car}),
        )
        self.assert_names("Claude Opus 5.6 Low")

    def test_reads_past_a_line_that_is_not_from_a_model(self):
        edit = {"file_path": str(self.clone / "src" / "car.rs")}
        self.helper((4, "Edit", edit), model="nobody", type="user")
        self.helper((5, "Edit", edit))
        self.assert_names("Claude Sonnet 5.6 High")

    def test_looks_for_the_logs_in_the_home_folder(self):
        del self.environment["CLAUDE_CONFIG_DIR"]
        self.environment["HOME"] = self.environment["USERPROFILE"] = str(self.top)
        (self.top / "settings").rename(self.top / ".claude")
        self.assert_names("Claude Opus 5.6 Low")

    def test_skips_a_reviewer(self):
        command = {"command": "cd /tmp/copy; sed -i s/a/b/ src/car.rs"}
        self.helper((5, "Bash", command), attributionAgent="reviewer")
        self.assert_names("Claude Opus 5.6 Low")

    def test_keeps_the_models_that_the_message_names(self):
        self.assert_names("GPT-6 High", "Claude Opus 5.6 Low", text=MESSAGE + "\nAssisted-by: GPT-6 High\n")

    def test_replaces_a_line_that_names_no_model(self):
        for line in ("Assisted-by: LLM", "assisted-by: ai", "Assisted-by:"):
            with self.subTest(line=line):
                self.assert_names("Claude Opus 5.6 Low", text=f"{MESSAGE}\n{line}\n")

    def test_leaves_a_blank_line_above_the_credits(self):
        for text in (MESSAGE.rstrip(), MESSAGE, MESSAGE + "\n\n"):
            with self.subTest(text=text):
                self.assert_names("Claude Opus 5.6 Low", text=text)

    def test_changes_nothing_the_second_time(self):
        once = self.run_script(MESSAGE)
        self.assertEqual(self.run_script(once), once)

    def test_writes_the_line_beside_other_credits_and_above_the_comments_of_git(self):
        credit = "\nCo-Authored-By: Sam <sam@example.invalid>\n"
        said = self.run_script(f"{MESSAGE}{credit}\n# Please enter the commit message.\n")
        self.assertTrue(said.startswith(f"{MESSAGE}{credit}Assisted-by: Claude Opus 5.6 Low\n"), said)

    def test_writes_each_type_of_model_id_as_a_name(self):
        names = {
            "claude-fable-5": "Claude Fable 5",
            "claude-haiku-4-5-20251001": "Claude Haiku 4.5",
            "claude-opus-5-6[1m]": "Claude Opus 5.6",
            "other-model-7": "other-model-7",
        }
        for model, name in names.items():
            with self.subTest(model=model):
                self.log("session.jsonl", model, None, (100, "Bash", {"command": "git commit"}))
                self.assert_names(name)
                self.log("session.jsonl", model, "xhigh", (100, "Bash", {"command": "git commit"}))
                self.assert_names(f"{name} Xhigh")

    def test_skips_a_line_that_is_still_being_written(self):
        with (self.project / "session.jsonl").open("a", encoding="utf-8") as lines:
            lines.write('{"type": "assistant", "message": {"content": [{"type": "tool_use"')

        self.assert_names("Claude Opus 5.6 Low")

    def test_says_that_it_cannot_read_a_log(self):
        entry = {"type": "assistant", "message": {"model": OPUS, "content": [{"type": "tool_use"}]}}
        (self.project / "session.jsonl").write_text(json.dumps(entry) + "\n", encoding="utf-8")
        path = self.top / "message.txt"
        path.write_text(MESSAGE, encoding="utf-8")
        command = [sys.executable, str(SCRIPT), str(path)]
        done = subprocess.run(
            command, cwd=self.clone, env=self.environment, capture_output=True, text=True, check=False
        )
        self.assertEqual((done.returncode, path.read_text(encoding="utf-8")), (0, MESSAGE))
        self.assertIn("cannot read the log of this session: KeyError('timestamp')", done.stderr)
        self.assertIn("Write one `Assisted-by:` line for each model", done.stderr)

    def test_changes_nothing_if_no_command_ran(self):
        (self.project / "session.jsonl").unlink()
        self.log("session.jsonl", OPUS, "low", (5, "Read", {"file_path": "src/car.rs"}))
        self.assertEqual(self.run_script(MESSAGE), MESSAGE)

    def test_changes_nothing_without_a_log(self):
        for session in ("another", ""):
            with self.subTest(session=session):
                self.environment["CLAUDE_CODE_SESSION_ID"] = session
                self.assertEqual(self.run_script(MESSAGE), MESSAGE)

    def test_a_dry_run_only_prints_the_text(self):
        path = self.top / "message.txt"
        path.write_text(MESSAGE, encoding="utf-8")
        command = [sys.executable, str(SCRIPT), "--dry-run", str(path)]
        said = subprocess.check_output(command, cwd=self.clone, env=self.environment, text=True)
        self.assertEqual(said, f"{MESSAGE}\nAssisted-by: Claude Opus 5.6 Low\n")
        self.assertEqual(path.read_text(encoding="utf-8"), MESSAGE)

    def test_changes_nothing_in_a_merge(self):
        self.git("reset", "-q", "--hard")
        self.git("checkout", "-q", "-b", "other")
        self.commit("Paint the car")
        self.git("checkout", "-q", "main")
        self.git("merge", "-q", "--no-ff", "--no-commit", "other")
        self.assertEqual(self.run_script(MESSAGE), MESSAGE)

    def test_a_description_lists_the_models_of_the_commits(self):
        self.environment |= {"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "a.b", "GIT_CONFIG_VALUE_0": "c"}
        for model in ("LLM", "GPT-6 High", "Claude Sonnet 5.6 Low"):
            self.commit(f"Paint\n\nRust.\n\nAssisted-by: {model}\n")

        said = self.run_script("# Why\n\nRust.\n\n# How\n\nAssisted-by: GPT-7 Low\n", "--commits", "HEAD~3..HEAD")
        self.assertEqual(
            said, "# Why\n\nRust.\n\n# How\n\nAssisted-by: GPT-6 High\nAssisted-by: Claude Sonnet 5.6 Low\n"
        )

    def test_a_description_of_old_commits_keeps_the_old_line(self):
        self.commit("Paint\n\nRust.\n\nAssisted-by: LLM\n")
        self.assertEqual(self.run_script(MESSAGE, "--commits", "HEAD^..HEAD"), f"{MESSAGE}\nAssisted-by: LLM\n")

    def test_a_description_of_commits_by_people_keeps_its_line(self):
        text = f"{MESSAGE}\nAssisted-by: GPT-6 High\n"
        self.assertEqual(self.run_script(text, "--commits", "HEAD..HEAD"), text)

    def test_stops_if_git_cannot_read_the_commits(self):
        path = self.top / "message.txt"
        path.write_text(MESSAGE, encoding="utf-8")
        command = [sys.executable, str(SCRIPT), "--commits", "nowhere..HEAD", str(path)]
        done = subprocess.run(command, cwd=self.clone, env=self.environment, capture_output=True, check=False)
        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(path.read_text(encoding="utf-8"), MESSAGE)

    def test_a_description_of_commits_by_people_names_the_model_that_wrote_it(self):
        said = self.run_script(MESSAGE, "--commits", "HEAD..HEAD")
        self.assertEqual(said, f"{MESSAGE}\nAssisted-by: Claude Opus 5.6 Low\n")


if __name__ == "__main__":
    unittest.main()
