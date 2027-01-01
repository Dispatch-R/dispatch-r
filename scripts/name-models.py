#!/usr/bin/env python3
"""Names the LLMs that wrote a change, in the last lines of a commit message or of a pull request's description.

A message about an agent's work ends with one line for each model that wrote the
change, such as `Assisted-by: Claude Sonnet 5.6 Low`. The last word is the
effort that the model ran at. To add these lines to a commit message, run this
command from the repository root:

    python3 scripts/name-models.py message.txt

Our commit hook runs this command in an LLM agent's clone. Claude Code
(https://claude.com/product/claude-code) keeps a log of each session on your
computer. The log has the model and the effort of every step. The script looks
there for the models that edited the staged files. If no model in the log edited
them, the script names the model that runs the command. The script keeps every
model that the message already names. It reads only the logs of the session that
runs the command, and it sends nothing anywhere. With any other tool, the script
changes nothing, and the agent writes the lines itself.

A description lists the models that the commits name.
scripts/open-pull-request.py uses this command for that:

    python3 scripts/name-models.py --commits origin/main..HEAD description.md

The log records each shell command, but it does not list the files that the
command changed. The script looks for commands that write to a staged file. If a
model changed a file in some other way, add its line yourself.

Claude Code can also give the model and the effort to its own hooks
(https://code.claude.com/docs/en/hooks). Those hooks do not run in a project's
cloud thread, as docs/process/checks.md explains. A git hook runs there too. The
line `Co-Authored-By: Claude`, which Claude Code adds, has no effort and leaves
out the helpers. The documentation of Claude Code does not describe the format
of the log. If the script cannot read the log, it prints the reason and leaves
the message as it is, and the agent writes the lines.
"""

import argparse
import json
import os
import re
import subprocess
import sys
from datetime import datetime
from pathlib import Path, PurePosixPath

KEY = "Assisted-by"
LINE = re.compile(rf"^{KEY}:[ \t]*(.*?)\s*$", re.IGNORECASE)
UNNAMED = re.compile(r"(LLM|AI)?", re.IGNORECASE)
MODEL_ID = re.compile(r"claude-([a-z]+)-(\d+)(?:-(\d{1,2}))?(?:-\d{8})?(?:\[\w+\])?")
EDIT_TOOLS = ("Edit", "Write", "NotebookEdit")
# A reviewer gets the names of the changed files, but never edits them.
REVIEWER = "reviewer"
HEREDOC = re.compile(r"<<-?\s*(['\"]?)(\w+)\1([^\n]*)\n.*?^\s*\2$", re.DOTALL | re.MULTILINE)
QUOTED = re.compile(r"'([^']*)'|\"((?:\\.|[^\"\\])*)\"")
# A quoted text like this one can be the path of a file.
PLAIN = re.compile(r"[\w./$~{}-]+")
EDITS_IN_PLACE = re.compile(r"\s*(?:(?:sudo|do|then|else)\s+)*(?:(?:sed|perl)\b.*\s-(?:\w*i|-in-place)|tee\b)")
APPLIES_PATCH = re.compile(r"\s*(git apply|patch)\b")
RUNS_PYTHON = re.compile(r"\bpython[\d.]*\b")
PYTHON_WRITES = re.compile(r"\bwrite_text\(|\bopen\([^)\n]*[\"'][wa]\b")


def git(*arguments, **settings):
    command = ["git", "-c", "core.quotePath=false", *arguments]
    return subprocess.run(command, stdout=subprocess.PIPE, encoding="utf-8", check=True, **settings).stdout


def model_name(model, effort):
    """Turns the ID `claude-sonnet-5-6` and the effort `low` into "Claude Sonnet 5.6 Low"."""
    if found := MODEL_ID.fullmatch(model):
        family, *version = found.groups()
        model = f"Claude {family.capitalize()} {'.'.join(filter(None, version))}"

    return f"{model} {effort.capitalize()}" if effort else model


def session_logs():
    """Returns the logs of this Claude Code session and of the helpers that it started."""
    session = os.environ.get("CLAUDE_CODE_SESSION_ID")
    if not session:
        return []

    projects = Path(os.environ.get("CLAUDE_CONFIG_DIR") or Path.home() / ".claude", "projects")
    return [*projects.glob(f"*/{session}.jsonl"), *projects.glob(f"*/{session}/**/*.jsonl")]


def steps():
    """Returns what read_logs returns. If it cannot read a log, prints the reason and returns an empty list."""
    try:
        return read_logs()
    except (AttributeError, KeyError, TypeError, ValueError, OSError) as error:
        print(f"name-models: cannot read the log of this session: {error!r}", file=sys.stderr)
        print("Write one `Assisted-by:` line for each model that wrote the change.", file=sys.stderr)
        return []


def read_logs():
    """Returns each use of a tool in this session as its time, the model's name, the tool, and the tool's input. The oldest comes first."""
    found = []
    for log in session_logs():
        with log.open(encoding="utf-8") as lines:
            # Claude Code may still be writing the last line of a log.
            whole = (line for line in lines if '"tool_use"' in line and line.endswith("\n"))
            entries = [json.loads(line) for line in whole]

        for entry in entries:
            if entry.get("type") != "assistant" or entry.get("attributionAgent") == REVIEWER:
                continue

            time = datetime.fromisoformat(entry["timestamp"].replace("Z", "+00:00")).timestamp()
            name = model_name(entry["message"]["model"], entry.get("effort"))
            uses = (part for part in entry["message"]["content"] if part["type"] == "tool_use")
            found += [(time, name, use["name"], use["input"]) for use in uses]

    return sorted(found, key=lambda step: step[0])


def is_same_file(name, path):
    """Returns true if a longer name, such as `/home/someone/clone/src/car.rs`, is the name of the staged file."""
    # Many folders can have a file such as `Cargo.toml`. If the staged file is in the
    # top folder, the longer name must lead to the top folder of a clone.
    in_right_folder = "/" in path or Path(name).with_name(".git").exists()
    return name.endswith(f"/{path}") and in_right_folder


def mentions(text, path):
    """Returns true if the text has the path, or the end of the path, such as `src/car.rs` for `app/src/car.rs`."""
    found = re.findall(rf"[\w./$~{{}}-]*{re.escape(PurePosixPath(path).name)}(?![\w-])", text)
    # In a patch, git puts `a/` or `b/` in front of each path.
    ends = (re.sub(r"^(\.{1,2}/|[ab]/)+", "", name) for name in found)
    return any(is_same_file(end, path) or f"/{path}".endswith(f"/{end}") for end in ends)


def without_texts(command):
    """Returns a shell command without its here-documents and quoted texts. A quoted path stays, without the quotes."""

    def path_or_nothing(found):
        text = found[1] or found[2] or ""
        return text if PLAIN.fullmatch(text) else "TEXT"

    return QUOTED.sub(path_or_nothing, HEREDOC.sub(r"\3", command))


def command_writes(command, path):
    """Returns true if a shell command seems to write to the file."""
    shell = without_texts(command)
    if any(mentions(target, path) for target in re.findall(r">\|?\s*([^\s|;&<>()]+)", shell)):
        return True

    parts = re.split(r"[|;&\n]+", shell)
    if any(EDITS_IN_PLACE.match(part) and mentions(part, path) for part in parts):
        return True

    changes_files = any(map(APPLIES_PATCH.match, parts)) or (
        RUNS_PYTHON.search(shell) and PYTHON_WRITES.search(command)
    )
    return bool(changes_files) and mentions(command, path)


def writes(tool, details, path):
    """Returns true if this use of a tool seems to write to the file."""
    if tool in EDIT_TOOLS:
        edited = details.get("file_path") or details.get("notebook_path")
        return bool(edited) and is_same_file(edited.replace("\\", "/"), path)

    return tool == "Bash" and command_writes(details["command"], path)


def running_model(taken):
    """Returns a list with the model that ran the newest shell command. That command runs this script."""
    return [name for _, name, tool, _ in taken if tool == "Bash"][-1:]


def writers():
    """Returns the models that edited the staged files. If no model edited them, returns the model that runs this script."""
    taken = steps()
    names = []
    for path in git("diff", "--cached", "--name-only", "--no-renames").splitlines():
        # An edit from before the file's last commit belongs to that commit.
        last_commit = int(git("log", "-1", "--format=%ct", "--", path) or 0)
        names += [name for time, name, tool, details in taken if time > last_commit and writes(tool, details, path)]

    return names or running_model(taken)


def credits(text):
    """Returns the value of each `Assisted-by:` line at the end of a text."""
    lines = git("interpret-trailers", "--parse", "--no-divider", input=text).splitlines()
    return [found[1] for line in lines if (found := LINE.match(line))]


def without_unnamed(values):
    """Leaves out each value that names no model, such as "LLM"."""
    return [value for value in values if not UNNAMED.fullmatch(value)]


def models_of_change(text):
    """Returns the models for a commit message."""
    return without_unnamed(credits(text)) + writers()


def models_of_commits(commits, text):
    """Returns the models for a description."""
    log = git("log", "--reverse", f"--format=%(trailers:key={KEY},valueonly)", commits)
    values = [line.strip() for line in log.splitlines() if line.strip()]
    # Some old commits have only the line `Assisted-by: LLM`. Nobody can tell which
    # model wrote them. If no commit names a model, the description gets the
    # old line too.
    return without_unnamed(values) or values or credits(text) or running_model(steps())


def with_credits(text, names):
    """Replaces the `Assisted-by:` lines of a text with one line for each name."""
    if credits(text):
        text = "\n".join(line for line in text.splitlines() if not LINE.match(line))

    # If the last line of the text has no line break, git leaves out the blank line
    # above the credits.
    lines = [f"--trailer={KEY}: {name}" for name in dict.fromkeys(names)]
    return git("interpret-trailers", "--no-divider", "--if-exists=add", *lines, input=f"{text.rstrip()}\n")


def merge_is_open():
    merge = subprocess.run(["git", "rev-parse", "--quiet", "--verify", "MERGE_HEAD"], capture_output=True, check=False)
    return merge.returncode == 0


def main():
    parser = argparse.ArgumentParser(description="Names the models that wrote a change.")
    parser.add_argument("message", type=Path, help="the file with the commit message or the description")
    parser.add_argument("--commits", metavar="RANGE", help="list the models that these commits name")
    parser.add_argument("--dry-run", action="store_true", help="print the new text and leave the file as it is")
    arguments = parser.parse_args()
    text = arguments.message.read_text(encoding="utf-8")
    if arguments.commits:
        # In a description, a line that starts with `#` is a heading. By default,
        # git reads such a line as a comment.
        count = int(os.environ.get("GIT_CONFIG_COUNT") or 0)
        os.environ |= {
            "GIT_CONFIG_COUNT": str(count + 1),
            f"GIT_CONFIG_KEY_{count}": "core.commentChar",
            f"GIT_CONFIG_VALUE_{count}": ";",
        }
        names = models_of_commits(arguments.commits, text)
    else:
        # Git writes the message of a merge, and the merged commits have their own lines.
        names = [] if merge_is_open() else models_of_change(text)

    if names:
        text = with_credits(text, names)

    if arguments.dry_run:
        print(text, end="")
    elif names:
        arguments.message.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
