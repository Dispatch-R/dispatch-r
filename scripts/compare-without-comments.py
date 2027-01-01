#!/usr/bin/env python3
"""Finds out whether two versions of the repository differ only in comments and documents.

    pip install -r tools/requirements-dev.txt
    python3 scripts/compare-without-comments.py OLD NEW

OLD and NEW are commits, or hashes that `git write-tree` printed. If only
comments and documents differ, the script exits with status 0. If the script
finds any other change, it names the first file that has one. It then exits with
status 1. If the script cannot parse a file, it treats every change to
that file as a change to the program. Any other status means that the script broke.
scripts/run-checks.sh runs this script to find out whether it can skip the slowest
tests.

The script reads Rust (https://www.rust-lang.org/), Python (https://www.python.org/),
and shell files. It removes the comments from both versions of a file. If the rest of
the text is the same, only comments changed. If scripts/pick-checks.py lists a file as
a document, and none of our tests reads the file, compare-without-comments.py ignores
every change to the file. If any other type of file changes, the script treats that as
a change to the program.

Some comments change what a program or a check does. The script treats these
comments as code:

- the first line of a script, such as `#!/bin/sh`
- a comment with `nomut` or `no mutate`, because scripts/check-untested-lines.py
  reads it
- a shell comment below a line that ends with a backslash, because the comment
  ends the command

The script treats a Python docstring as code, because a program can print it. It
treats a Rust doc comment like any other comment. An example in a doc comment has
to compile. For that reason, after a change to a doc comment, scripts/run-checks.sh
still runs the checks that read doc comments.

The script finds comments with ast-grep (https://ast-grep.github.io/). Our other
scripts use ast-grep too. We also looked at difftastic
(https://difftastic.wilfred.me.uk/). Its option `--ignore-comments` ignores every
comment. This script has to treat some comments as code.
"""

import argparse
import re
import subprocess
import sys
from pathlib import Path

from ast_grep_py import SgRoot

LANGUAGES = {".rs": "rust", ".py": "python", ".sh": "bash"}
COMMENTS = {"rust": ("line_comment", "block_comment"), "python": ("comment",), "bash": ("comment",)}
MARK_FOR_A_CHECK = re.compile(r"nomut|no mutate")
# scripts/pick-checks.py lists these files as documents. But some of our tests read
# these files, so a change to one of the files has to start those tests. If a test
# with a `files` setting in .pre-commit-config.yaml opens a document that is not on this
# list, scripts/tests/test-pick-checks.py fails.
READ_BY_A_TEST = {
    ".github/pull_request_template.md",
    "agent-workflow/plugin/README.md",
    "docs/process/review.md",
}
PICK_CHECKS = Path(__file__).with_name("pick-checks.py")


def git(*arguments):
    return subprocess.run(["git", *arguments], capture_output=True, check=True).stdout


def is_document(name):
    if name in READ_BY_A_TEST:
        return False

    command = [sys.executable, PICK_CHECKS, "--is-document", name]
    return subprocess.run(command, check=False).returncode == 0


def counts_as_code(source, start, comment):
    if start == 0 and comment.startswith("#!"):
        return True

    line_above = source[:start].rstrip(" \t").removesuffix("\n")
    return MARK_FOR_A_CHECK.search(comment) is not None or line_above.endswith("\\")


def without_comments(source, language):
    """Returns the source without its comments. If ast-grep cannot read the source, returns `None`.

    If a comment has a line to itself, the function removes the whole line.
    """
    root = SgRoot(source, language).root()
    if root.find(kind="ERROR"):
        return None

    comments = [comment for kind in COMMENTS[language] for comment in root.find_all(kind=kind)]
    pieces = []
    end_of_last = 0
    for comment in sorted(comments, key=lambda comment: comment.range().start.index):
        start = comment.range().start.index
        # ast-grep counts the newline after a Rust doc comment as part of the comment.
        text = comment.text().rstrip("\n")
        if counts_as_code(source, start, text):
            continue

        end = start + len(text)
        before = source[end_of_last:start]
        if source[end : end + 1] in ("", "\n"):
            before = before.rstrip(" \t")
            start_of_line = source.rfind("\n", 0, start) + 1
            if source[start_of_line:start].strip() == "":
                end += 1
        else:
            # Without this space, `a/* b */c` would turn into the one name `ac`.
            before += " "

        pieces.append(before)
        end_of_last = end

    return "".join([*pieces, source[end_of_last:]])


def only_comments_differ(name, old, new):
    language = LANGUAGES.get(Path(name).suffix)
    if language is None:
        return False

    old, new = (without_comments(git("cat-file", "blob", blob).decode(), language) for blob in (old, new))
    return old is not None and old == new


def changed_files(old, new):
    """Yields the name, the modes, and the hashes of each changed file. The old mode and the old hash come first."""
    fields = git("diff-tree", "-r", "-z", "--no-renames", old, new).decode().split("\0")
    for about, name in zip(fields[::2], fields[1::2], strict=False):
        old_mode, new_mode, old_blob, new_blob, _ = about.removeprefix(":").split()
        yield name, (old_mode, new_mode), (old_blob, new_blob)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("old", help="a commit, or a hash that `git write-tree` printed")
    parser.add_argument("new", help="the commit or the hash to compare OLD with")
    args = parser.parse_args()
    for name, (old_mode, new_mode), (old, new) in changed_files(args.old, args.new):
        if is_document(name):
            continue

        # The modes show whether a file is new, deleted, or a link. They also show
        # whether its permissions changed.
        if old_mode != new_mode or not old_mode.startswith("100") or not only_comments_differ(name, old, new):
            print(f"{name} has changes outside its comments.")
            return 1

    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError as error:
        print(error.stderr.decode().strip(), file=sys.stderr)
        sys.exit(3)
