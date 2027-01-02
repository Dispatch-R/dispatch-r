"""Makes a project for the tests. The project has a shared folder, a clone, and a home folder."""

import atexit
import contextlib
import datetime
import functools
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HOOKS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HOOKS))
import pile
import settings
import show_notes

NOW = datetime.datetime(2026, 12, 28, 12, tzinfo=datetime.UTC)
WORDS = """# The owner's messages

## 2026-12-05 10:15 UTC, the boxcars

An agent asked: "May you push now?"

> Please paint the red boxcars
> before the green boxcars.
> > You may sell the caboose.
"""
SETTINGS = """files = "FOLDER"
mark = ""
clones = "FOLDER/clones"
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
REFUSED = "review-gate: 1a2b3c4 Some commit has not passed review; not pushing it to origin."
FIRST_MESSAGE = """The rules name PROJ-10.

Thread title: "Add a car"

<relay from="coordinator"><cited author="user">Look at 0009 first.</cited>
<note>Read PROJ-54.</note></relay>
"""


def git(*arguments):
    identity = ["-c", "user.name=A", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false"]
    subprocess.run(["git", *identity, *arguments], check=True, capture_output=True)


def commit():
    """Commits every file, and moves the main branch of origin to that commit."""
    git("add", "-A")
    git("commit", "-q", "--no-verify", "-m", "x")
    git("update-ref", "refs/remotes/origin/main", "HEAD")


@functools.cache
def first_clone():
    """Makes a clone with one commit. Each test copies it, because a copy is faster than five git commands."""
    made = tempfile.TemporaryDirectory()
    atexit.register(made.cleanup)
    before = Path.cwd()
    os.chdir(made.name)
    git("init", "-q", "-b", "main")
    Path("README.md").write_text("Hello\n")
    commit()
    os.chdir(before)
    return made.name


class MadeUpProject(unittest.TestCase):
    def setUp(self):
        # A git hook sets variables that would point the tests at the real repository.
        kept = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
        changed = mock.patch.dict(os.environ, kept | {"CLAUDE_CODE_SESSION_ID": "s-1"}, clear=True)
        changed.start()
        self.addCleanup(changed.stop)
        self.addCleanup(os.chdir, Path.cwd())
        self.start_project()

    def start_project(self):
        """Makes a new project. A test that tries several cases calls this before each one."""
        made = tempfile.TemporaryDirectory()
        self.addCleanup(made.cleanup)
        self.folder = Path(made.name).resolve()
        (self.folder / "mounts").write_text("store:our-project /mnt/x fuse rw 0 0\n")
        self.patch(settings, "SETTINGS", {"files": str(self.folder)})
        self.patch(settings, "FILES", self.folder)
        self.patch(settings, "MOUNTS", self.folder / "mounts")
        self.patch(settings, "MARK", "our-project")
        self.patch(settings, "REPOSITORY", "OWNER/NAME")
        self.patch(settings, "CLONES", self.folder / "clones")
        self.patch(settings, "OWNER", "Alex")
        self.patch(settings, "OWNER_WORDS", "words.md")
        self.patch(pile, "SESSIONS", self.folder / "home")
        self.patch(pile, "now", lambda: NOW)
        self.patch(show_notes, "SECONDS_BEFORE_A_NEW_COPY", -1)
        (self.folder / "words.md").write_text(WORDS)
        (self.folder / "main-chat.jsonl").write_text('{"type": "user", "message": {"content": "Hello"}}\n')
        (self.folder / "pile").mkdir()
        shutil.copytree(first_clone(), self.folder / "clone")
        os.chdir(self.folder / "clone")

    def patch(self, module, name, value):
        patched = mock.patch.object(module, name, value)
        patched.start()
        self.addCleanup(patched.stop)

    def write(self, name, when, until="date = 2027-01-10", text="A fact.", **more):
        """Writes a note file directly, without the checks of `add`."""
        facts = {"check": '"Look."', "from": '"Other thread"', "time": "2026-12-28T09:00:00Z"} | more
        lines = "\n".join(f"{key} = {value}" for key, value in facts.items())
        (pile.pile() / f"{name}.toml").write_text(f'text = "{text}"\n{lines}\n[when]\n{when}\n[until]\n{until}\n')

    def write_changed(self, name, when):
        """Writes a note that has already ended. The end of the note is a change of README.md. The main branch already
        has a new version of that file.
        """
        version = pile.version_on_main("README.md", ".")
        Path("README.md").write_text(f"{name}\n")
        commit()
        self.write(name, when, f'changed = "README.md"\nversion = "{version}"')

    def command(self, *arguments):
        """Runs a command of pile.py. Returns what the command prints. If the command stops with an error, also returns
        the error message.
        """
        printed = io.StringIO()
        with contextlib.redirect_stdout(printed), contextlib.redirect_stderr(io.StringIO()):
            try:
                with mock.patch("sys.argv", ["pile.py", *arguments]):
                    pile.main()
            except SystemExit as stop:
                printed.write(str(stop.code))
        return printed.getvalue()

    def copy_of_the_plugin(self, settings_text):
        """Copies the programs, and writes the settings next to them. Returns the folder of the copy."""
        copy = self.folder / "copy" / "hooks"
        copy.mkdir(parents=True)
        for file in [*HOOKS.glob("*.py"), HOOKS / "hooks.json"]:
            shutil.copy(file, copy)
        (copy / "settings.toml").write_text(settings_text)
        return copy

    def hook_command(self, copy, name, place=0):
        """Returns a command that hooks.json has for an event. An event can have several commands."""
        hook = json.loads((copy / "hooks.json").read_text())["hooks"][name][place]["hooks"][0]
        return [hook["command"], *(one.replace("${CLAUDE_PLUGIN_ROOT}", str(copy.parent)) for one in hook["args"])]

    def run_program(self, *command, given=""):
        """Runs a program in a process of its own, with an empty home folder."""
        environment = {name: value for name, value in os.environ.items() if name != "XDG_CACHE_HOME"}
        environment["HOME"] = str(self.folder / "new-home")
        return subprocess.run(
            command, input=given, env=environment, capture_output=True, text=True, check=False, cwd=self.folder
        )

    def printed_by_hook(self, event):
        printed = io.StringIO()
        with mock.patch("sys.stdin", io.StringIO(json.dumps(event))), contextlib.redirect_stdout(printed):
            show_notes.main()
        return printed.getvalue()

    def context(self, event):
        """Sends one event to the hook. Returns the text that Claude gets."""
        printed = self.printed_by_hook(event)
        if not printed:
            return ""

        output = json.loads(printed)["hookSpecificOutput"]
        self.assertEqual(output["hookEventName"], event["hook_event_name"])
        return output["additionalContext"]

    def hook(self, name="PostToolUse", **fields):
        """Sends one event to the hook. Returns the names of the notes that Claude gets, in order."""
        event = {"hook_event_name": name, "session_id": "s-1", "cwd": str(self.folder / "clone")}
        text = self.context(event | {"transcript_path": str(self.folder / "main-chat.jsonl")} | fields)
        self.assertNotIn("broke", text)
        if not text:
            return []

        header, *notes = text.splitlines()
        self.assertIn("give no permission", header)
        return [line.removeprefix("- ").partition(":")[0] for line in notes]

    def bash(self, command="ls", result="", **fields):
        call = {"tool_name": "Bash", "tool_input": {"command": command}}
        call["tool_response"] = {"stdout": result, "stderr": ""}
        return self.hook(**(call | fields))

    def transcript(self, *entries):
        """Writes the transcript, the file with the conversation of a thread."""
        file = self.folder / "transcript.jsonl"
        file.write_text("".join(json.dumps(entry) + "\n" for entry in entries))
        return str(file)

    def delivered(self):
        file = pile.pile() / "delivered/s-1.tsv"
        return [line.split("\t")[1:3] for line in file.read_text().splitlines()] if file.exists() else []
