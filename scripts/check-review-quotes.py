#!/usr/bin/env python3
"""Checks the quotes in a reviewer's reply.

A reviewer can quote a line that does not exist. The author then loses time on a
problem that is not there. The brief in docs/process/review.md asks the reviewer
to write the name of the quoted file on the line above each quote. For example:

    File: docs/process/checks.md
    > This page lists the checks.

This script checks that the quote is in that file. Save the whole reply in a file.
Then run the script from the top folder of the clone:

    python3 scripts/check-review-quotes.py REPLY --base BASE --tree TREE

REPLY is the path of the file with the reply. Copy BASE and TREE from the line of
the brief that starts with "The staged tree".

A reviewer can quote a line that the change removed. For that reason, the script
looks for each quote in the file both before and after the change. A reviewer can
also quote a file outside the repository (for example, a saved commit message). If
the "File:" line gives the full path of such a file, the script reads the file
from the disk.

When the script compares a quote with a file, it ignores line breaks, indentation,
and comment signs. It also ignores the signs that Markdown uses for code and bold
text. If a quote has "..." in it, the script looks for the text on
each side of the dots, in the same order.

Lists every quote that it cannot find. If there is such a quote, the script exits
with status 1. Even if a quote is wrong, the finding may be right. Read the
finding before you drop it.

Similar tools: The parser markdown-it-py
(https://github.com/executablebooks/markdown-it-py) can read the quotes in a
reply. With markdown-it-py, we would still have to write the code that compares
each quote with its file. That code is most of this script. If a change is in a
pull request, GitHub (https://github.com/) can attach a comment to one of its
lines. We review each change before we open a pull request for it.
"""

import argparse
import re
import subprocess
import sys
from itertools import groupby
from pathlib import Path

# Many reviewers add line numbers to a "File:" line, for example
# "File: src/lib.rs:12-14" or "File: `src/lib.rs`, line 12".
FILE_LINE = re.compile(r"[\s*-]*File:[\s*]*(?:`([^`]+)`.*|(.+?)(?:,? \(?lines? .*)?)$")
LINE_NUMBERS = re.compile(r"(:\d+(-\d+)?)?:?\s*$")
CODE_FENCE = ("```", "~~~")
# These signs can start a line of a comment, a list, or a quote.
LINE_START = re.compile(r"^\s*(?:(?://[/!]?|#+!?|\*|-|>)(?:\s+|$))*")
DOTS = re.compile(r"\[?(?:\.\.\.|…)\]?")


def plain(text):
    """Joins the lines of a text.

    Leaves out the indentation, the signs that start a comment, and the signs that
    Markdown uses for code and bold text.
    """
    lines = text.replace("`", "").replace("**", "").splitlines()
    return " ".join(" ".join(LINE_START.sub("", line) for line in lines).split())


def quotes(reply):
    """Yields each quote and the path in the `File:` line above it. If there is no such line, the path is None."""
    path = None
    for is_quote, lines in groupby(reply.splitlines(), key=lambda line: line.lstrip().startswith(">")):
        if is_quote:
            yield path, "\n".join(line.lstrip().removeprefix(">").removeprefix(" ") for line in lines)
            continue

        for line in lines:
            named = FILE_LINE.match(line)
            if named:
                path = LINE_NUMBERS.sub("", named[1] or named[2])
            elif line.strip() and not line.lstrip().startswith(CODE_FENCE):
                path = None


def versions(path, trees):
    """Finds the versions of a file that a reviewer can quote.

    If the path is relative, returns the text of the file before and after the
    change. If the path is absolute, returns the text of the file on the disk.
    """
    if Path(path).is_absolute():
        return [Path(path).read_text(encoding="utf-8")] if Path(path).is_file() else []

    shown = [
        subprocess.run(["git", "show", f"{tree}:{path}"], capture_output=True, encoding="utf-8", check=False)
        for tree in trees
    ]
    return [result.stdout for result in shown if result.returncode == 0]


def problem(path, quote, trees):
    """Returns the problem with a quote. If the quote is in the file, returns an empty string."""
    if path is None:
        return 'has no line "File: PATH" above it'

    texts = versions(path, trees)
    if not texts:
        return f"names a file that the script cannot find ({path})"

    pieces = [plain(piece) for piece in DOTS.split(quote)]
    if not any(pieces):
        return "has no words"

    pattern = ".*".join(re.escape(piece) for piece in pieces)
    if any(re.search(pattern, plain(text)) for text in texts):
        return ""

    return f"is not in {path}"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("reply", type=Path, help="the file that holds the whole reply")
    parser.add_argument("--base", required=True, help="the commit or tree that the reviewed change starts from")
    parser.add_argument("--tree", required=True, help="the tree that the reviewer read")
    args = parser.parse_args()
    if not args.reply.is_file():
        sys.exit(f"{args.reply} is not a file.")

    for tree in (args.base, args.tree):
        if subprocess.run(["git", "cat-file", "-e", f"{tree}^{{tree}}"], capture_output=True, check=False).returncode:
            sys.exit(f"Git has no commit or tree with the name {tree}.")

    found = list(quotes(args.reply.read_text(encoding="utf-8")))
    wrong = [(quote, why) for path, quote in found if (why := problem(path, quote, (args.base, args.tree)))]
    for quote, why in wrong:
        print(f"This quote {why}:\n" + "\n".join(f"> {line}" for line in quote.splitlines()) + "\n")

    print(f"Quotes checked: {len(found)}. Wrong quotes: {len(wrong)}.")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
