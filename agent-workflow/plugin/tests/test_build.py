"""Tests for build.py and hooks.json: python3 -m unittest discover agent-workflow/plugin/tests

These tests build the plugin and run each hook the way Claude Code (https://claude.com/product/claude-code) runs it.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

PLUGIN = Path(__file__).resolve().parent.parent
SETTINGS = """files = "{folder}"
mark = ""
clones = "{folder}/clones"
repository = "OWNER/NAME"
[owner]
name = "Alex"
words = "words.md"
[threads]
decide = "python3 /x/costs.py"
decisions = "decisions"
[handoffs]
folder = "handoffs"
[long_threads]
folder = "sizes"
most_tokens = 200000
[working_threads]
folder = "threads"
[reviewers]
check = true
[reminder]
file = "can-start.json"
command = "python3 /x/next.py"
[usage]
folder = "usage"
five_hours = 80
week = 95
"""
NOTE = """text = 'Alex: "Please paint the red boxcars." (Alex 2026-12-05 10:15).'
from = "Other thread"
time = 2026-12-28T09:31:00Z
[when]
step = ["push"]
[until]
date = 2027-01-20
"""
PUSH = {"hook_event_name": "PostToolUse", "session_id": "s-1", "tool_name": "Bash", "tool_response": {}}
PUSH |= {"tool_input": {"command": "git push"}, "transcript_path": "/no/such/file"}


class Plugin(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory()
        self.addCleanup(made.cleanup)
        self.folder = Path(made.name).resolve()
        (self.folder / "pile").mkdir()
        (self.folder / "pile/cited.toml").write_text(NOTE)
        (self.folder / "words.md").write_text("## 2026-12-05 10:15 UTC\n\n> Please paint the red boxcars.\n")

    def build(self, settings=SETTINGS):
        """Runs build.py. Returns its status and what it prints."""
        (self.folder / "settings.toml").write_text(settings.replace("{folder}", str(self.folder)))
        command = [sys.executable, str(PLUGIN / "build.py"), "--settings", str(self.folder / "settings.toml")]
        command += ["--out", str(self.folder / "plugin.zip")]
        done = subprocess.run(command, capture_output=True, text=True, check=False)
        return done.returncode, done.stdout + done.stderr

    def installed(self, settings=SETTINGS):
        """Builds the plugin and unpacks it. Returns its folder."""
        self.assertEqual(self.build(settings)[0], 0)
        with zipfile.ZipFile(self.folder / "plugin.zip") as made:
            made.extractall(self.folder / "plugin")
        return self.folder / "plugin"

    def run_hook(self, plugin, name, event, place=0):
        """Runs a command that hooks.json has for an event. An event can have several commands."""
        hook = json.loads((plugin / "hooks/hooks.json").read_text())["hooks"][name][place]["hooks"][0]
        command = [hook["command"], *(one.replace("${CLAUDE_PLUGIN_ROOT}", str(plugin)) for one in hook["args"])]
        event = event | {"hook_event_name": name, "cwd": str(self.folder)}
        environment = os.environ | {"HOME": str(self.folder / "home"), "XDG_CACHE_HOME": ""}
        done = subprocess.run(
            command, input=json.dumps(event), env=environment, capture_output=True, text=True, check=False
        )
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        return done.stdout

    def test_each_hook_runs_and_shows_the_note(self):
        plugin = self.installed()
        hooks = json.loads((plugin / "hooks/hooks.json").read_text())["hooks"]
        after_an_action = {"PostToolUse", "PostToolUseFailure"}
        at_an_end = {"Stop", "StopFailure", "Interrupt"}
        self.assertEqual(set(hooks), after_an_action | at_an_end | {"PreToolUse", "SessionStart", "UserPromptSubmit"})
        self.assertEqual(self.run_hook(plugin, "SessionStart", PUSH), "")
        self.assertEqual(self.run_hook(plugin, "UserPromptSubmit", PUSH), "")
        self.assertIn("red boxcars", self.run_hook(plugin, "PostToolUse", PUSH))
        self.assertIn("red boxcars", self.run_hook(plugin, "PostToolUseFailure", PUSH | {"session_id": "s-2"}))

    def test_the_hooks_for_the_usage_run(self):
        plugin = self.installed()
        hooks = json.loads((plugin / "hooks/hooks.json").read_text())["hooks"]
        matcher = hooks["PostToolUse"][1]["matcher"]
        for name in ("list_events", "send_later"):
            self.assertRegex(f"mcp__claude-code-remote__{name}", matcher)
        self.assertNotRegex("mcp__Google_Calendar__list_events", matcher)
        call = {"session_id": "s-1", "tool_name": "mcp__x__list_events", "tool_input": {}, "tool_response": []}
        self.assertEqual(self.run_hook(plugin, "PostToolUse", call, place=1), "")
        self.assertTrue((self.folder / "home/.cache/dispatchr-pile/s-1-looked.json").is_file())
        time = {"place": "2099-01-01T00:00:00Z", "at": "2099-01-01T00:00:00Z", "timer": ""}
        waiting = self.folder / "usage" / "waiting"
        waiting.mkdir(parents=True)
        (waiting / "s-1.json").write_text(json.dumps({"first": time, "backup": time}))
        self.assertIn("2099-01-01T00:00:00Z", self.run_hook(plugin, "Stop", {"session_id": "s-1"}))

    def test_each_pattern_for_a_tool_fits_only_the_whole_name(self):
        # Claude Code looks for a pattern anywhere in the name of a tool. It compares a plain name as a whole.
        hooks = json.loads((PLUGIN / "hooks/hooks.json").read_text())["hooks"]
        for matcher in (one["matcher"] for commands in hooks.values() for one in commands if "matcher" in one):
            self.assertRegex(matcher, r"^([\w|]+|\^.*\$)$")

    def test_a_program_with_the_same_name_in_the_shared_folder_never_runs(self):
        for name in ("pile.py", "owner_words.py", "settings.py", "tomllib.py"):
            (self.folder / name).write_text("raise SystemExit('wrong copy')")
        self.assertIn("red boxcars", self.run_hook(self.installed(), "PostToolUse", PUSH))

    def test_the_plugin_does_nothing_in_another_project(self):
        plugin = self.installed(SETTINGS.replace('mark = ""', 'mark = "a text that no computer has in this file"'))
        self.assertEqual(self.run_hook(plugin, "PostToolUse", PUSH), "")
        self.assertFalse((self.folder / "home").exists())

    def test_the_plugin_does_nothing_without_settings(self):
        plugin = self.installed()
        (plugin / "hooks/settings.toml").unlink()
        self.assertEqual(self.run_hook(plugin, "PostToolUse", PUSH), "")
        done = subprocess.run(
            [sys.executable, plugin / "hooks/pile.py", "list"], capture_output=True, text=True, check=False
        )
        self.assertEqual(done.returncode, 1)
        self.assertIn("Copy settings.example.toml to", done.stderr)

    def test_the_plugin_is_silent_on_windows_in_another_project(self):
        plugin = self.installed(SETTINGS.replace('mark = ""', 'mark = "a text that no computer has in this file"'))
        without_fcntl = (
            "import runpy, sys; sys.modules['fcntl'] = None; runpy.run_path(sys.argv[1], run_name='__main__')"
        )
        for name in ("check_call", "remind", "show_notes", "usage_limit"):
            command = [sys.executable, "-I", "-B", "-c", without_fcntl, str(plugin / f"hooks/{name}.py"), "hook"]
            done = subprocess.run(command, input=json.dumps(PUSH), capture_output=True, text=True, check=False)
            self.assertEqual((done.returncode, done.stdout, done.stderr), (0, "", ""))

    def test_git_ignores_the_files_that_the_readme_creates(self):
        made = [
            name for name in (PLUGIN / "README.md").read_text().split() if name.endswith((".zip`.", "settings.toml"))
        ]
        self.assertEqual(len(made), 2)
        shutil.copy(PLUGIN.parent.parent / ".gitignore", self.folder)
        environment = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
        subprocess.run(["git", "init", "-q", str(self.folder)], env=environment, check=True)
        for name in made:
            command = ["git", "-C", str(self.folder), "check-ignore", "-q", name.strip("`.")]
            self.assertEqual(subprocess.run(command, env=environment, check=False).returncode, 0, name)

    def test_build_refuses_wrong_settings(self):
        for settings, problem in (
            (SETTINGS.replace("mark", "marks"), "The setting mark is missing.\nmarks is not a setting."),
            (SETTINGS.replace("words =", "word ="), "The setting owner.words is missing."),
            (SETTINGS.partition("[owner]")[0] + 'owner = "Alex"', "owner is not a setting."),
            ("files = ", "The script cannot read the settings"),
        ):
            with self.subTest(problem):
                status, printed = self.build(settings)
                self.assertEqual(status, 1)
                self.assertIn(problem, printed)
                self.assertFalse((self.folder / "plugin.zip").exists())

    def test_an_old_python_does_not_run_the_tests(self):
        (self.folder / "python3").write_text("#!/bin/sh\nexit 1\n")
        (self.folder / "python3").chmod(0o755)
        environment = os.environ | {"PATH": f"{self.folder}:{os.environ['PATH']}"}
        command = ["sh", str(PLUGIN / "tests/run.sh")]
        done = subprocess.run(command, env=environment, capture_output=True, text=True, check=False)
        self.assertEqual(done.returncode, 0)
        self.assertIn("The tests of the plugin did not run.", done.stdout)

    def test_build_needs_both_files(self):
        for given, missing in (("--settings", "--out"), ("--out", "--settings")):
            command = [sys.executable, str(PLUGIN / "build.py"), given, "x"]
            done = subprocess.run(command, capture_output=True, text=True, check=False)
            self.assertIn(f"required: {missing}", done.stderr)

    def test_the_zip_file_has_only_the_plugin(self):
        self.assertIn("Never publish it", self.build()[1])
        first = (self.folder / "plugin.zip").read_bytes()
        self.build()
        self.assertEqual((self.folder / "plugin.zip").read_bytes(), first)
        with zipfile.ZipFile(self.folder / "plugin.zip") as made:
            names = set(made.namelist())
        hooks = ("check_call", "long_threads", "owner_words", "pile", "remind", "settings", "show_notes", "usage_limit")
        programs = {
            f"hooks/{name}.py" for name in (*hooks, "find_words", "handoff", "main_chat_timers", "working_threads")
        }
        others = {".claude-plugin/plugin.json", "README.md", "hooks/hooks.json", "hooks/settings.toml"}
        self.assertEqual(names, programs | others)


if __name__ == "__main__":
    unittest.main()
