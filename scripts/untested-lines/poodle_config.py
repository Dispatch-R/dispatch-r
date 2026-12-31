"""Settings for poodle (https://github.com/WiredNerd/poodle).

scripts/check-untested-lines.py starts poodle. Poodle looks for its settings in a
Python (https://www.python.org/) file with the name `poodle_config.py`.
"""

import ast
import json
import os
import subprocess
from copy import deepcopy
from pathlib import Path

from poodle import mutate
from poodle.mutate import builtin_mutators

# Poodle has no option that takes a list of lines. The check passes the list in an
# environment variable.
CHANGED_LINES = frozenset(json.loads(os.environ["UNTESTED_LINES"]))
# This list turns off the edits that change a number, such as 31 minutes in place
# of 30. It also turns off the edits that replace a lookup such as `cars[0]` with
# `None`. We tried those edits on five of our scripts. They added eight reports,
# and seven of the eight were about the text of a message.
KINDS = [mutator for name, mutator in builtin_mutators.items() if name not in {"Number", "DictArray"}]
# We also leave out the edit from `<` to `<=`. Many of our limits could move by
# one, and nobody would notice.
ALMOST_THE_SAME = ({ast.Lt, ast.LtE}, {ast.Gt, ast.GtE})


def tracked_files(_config, _folder):
    """Lists the files that poodle copies for each edit."""
    command = ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"]
    listed = subprocess.check_output(command, text=True)
    return [Path(name) for name in listed.split("\0") if Path(name).is_file()]


def count_in_characters(edit, file_lines):
    """Python counts the columns of a line in bytes, and poodle needs them in characters."""
    first, last = file_lines[edit.lineno - 1].encode(), file_lines[edit.end_lineno - 1].encode()
    edit.col_offset = len(first[: edit.col_offset].decode())
    edit.end_col_offset = len(last[: edit.end_col_offset].decode())


def original(edit, file_lines):
    """Returns the code that an edit replaces."""
    lines = file_lines[edit.lineno - 1 : edit.end_lineno]
    lines[-1] = lines[-1][: edit.end_col_offset]
    lines[0] = lines[0][edit.col_offset :]
    return "\n".join(lines)


def operators(code):
    comparison = ast.parse(f"({code}\n)", mode="eval").body
    return [type(operator) for operator in getattr(comparison, "ops", [])]


def is_worth_a_test(edit, file_lines):
    """If a test should notice this edit, returns True."""
    if edit.mutator_name == "String":
        # A test should notice a wrong option of a command. We leave the other
        # strings alone. Most are messages, and a test does not need to check their
        # exact words.
        text = original(edit, file_lines).strip("\"'")
        return text.startswith("-") and text != "--" and " " not in text

    if edit.mutator_name == "Compare":
        before, after = operators(original(edit, file_lines)), operators(edit.text)
        pairs = zip(before, after, strict=True)  # nomut - poodle never adds or removes an operator
        return not any({old, new} in ALMOST_THE_SAME for old, new in pairs)

    if edit.mutator_name == "Return":
        # This edit replaces the returned value with `None`. We skip the edit for a
        # constant. A condition treats `None` the same as 0 or [], so a test often
        # cannot notice it.
        value = ast.parse(original(edit, file_lines)).body[0].value
        return any(isinstance(node, (ast.Name, ast.Call)) for node in ast.walk(value))

    return True


def edits_of_changed_lines(config, parsed_ast, file_lines):
    """Returns the edits that poodle tries."""
    kinds = [kind(config=config, echo=print) for kind in KINDS]
    edits = [edit for kind in kinds for edit in kind.create_mutations(deepcopy(parsed_ast), file_lines=file_lines)]
    for edit in edits:
        count_in_characters(edit, file_lines)

    return [edit for edit in edits if edit.lineno in CHANGED_LINES and is_worth_a_test(edit, file_lines)]


def the_script(work):
    """Returns the only file that poodle edits."""
    return {folder: [Path(os.environ["UNTESTED_SCRIPT"])] for folder in work.config.source_folders}


source_folders = ["."]
# If another folder holds a copy of the script, poodle on its own edits that copy
# too, even if git ignores the folder. scripts/check-with-main.py makes a copy in
# target/. Poodle has no setting to skip a folder when it looks for the files in
# `only_files`, so we replace its search function.
mutate.get_target_files = the_script
# Without this setting, poodle leaves one processor free. On a computer with one
# processor, poodle would then stop with an error.
max_workers = os.cpu_count()  # nomut - needs a computer with one processor
work_folder = os.environ["UNTESTED_FOLDER"]
file_copy_lister = "poodle_config.tracked_files"
skip_mutators = ["all"]
add_mutators = [edits_of_changed_lines]
runner_opts = {"command_line": os.environ["UNTESTED_TESTS"]}
reporters = ["json"]
reporter_opts = {"json_report_file": os.environ["UNTESTED_REPORT"]}
