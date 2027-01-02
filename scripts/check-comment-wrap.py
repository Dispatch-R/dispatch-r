#!/usr/bin/env python3
"""Checks that code comments are wrapped at column 80.

The script reads the `//`, `///`, and `//!` comments in Rust
(https://www.rust-lang.org/) files. It also reads the `#` comments in shell
scripts and in the workflows of GitHub (https://github.com/). If a comment line
runs past column 80, the script reports the line. The script counts the indentation as part of the 80
columns. rustfmt counts it the same way for `comment_width`. If the first word
of a line would fit at the end of the line above, the script reports that the
line above is broken early.

A blank comment line, a list item, or a heading starts a new paragraph. The
indented lines below a list item belong to that list item. The script skips
headings, code blocks, table rows, link definitions, quotes, and other indented
lines. If a line holds only one long word, the line may run past column 80.

In a shell script, the script skips the `#!` line, the instructions for
ShellCheck (https://www.shellcheck.net/), and the text between `<<END` and
`END`. That text is usually the content of another file.

Similar tools: rustfmt wraps long comments only on nightly Rust. If a line is
broken early, rustfmt does not join it to the next line. cargo-spellcheck can
reflow doc comments. It cannot reflow plain `//` comments, and it is a large
program to install for this one rule.

Run this script from the repository root. If you name no files, the script reads
every Rust file, shell script, and workflow that git tracks. If you name files,
it reads only those:

    python3 scripts/check-comment-wrap.py [file ...]

Lists every found problem. If anything is wrong, the script exits with status
1.

To fix the wrapping, set the width in your editor to 80 and run its rewrap
command. In Vim, use `:set textwidth=80` and then `gq`. In VS Code, use Rewrap.
"""

import re
import subprocess
import sys
from fnmatch import fnmatch
from pathlib import Path

COMMENT_WIDTH = 80
RUST_COMMENT = re.compile(r"^(\s*)(//[/!]?)(.*)$")
HASH_COMMENT = re.compile(r"^(\s*)(#)(?!!)(.*)$")
# To check more files, add a line here, and change the `files` setting of the
# hook check-comment-wrap in .pre-commit-config.yaml.
COMMENT_IN = {
    "*.rs": RUST_COMMENT,
    "*.sh": HASH_COMMENT,
    ".github/workflows/*.yml": HASH_COMMENT,
}
LIST_ITEM = re.compile(r"^\s*(?:[-*]|\d+\.)\s+")
HEADING = re.compile(r"^\s*#+\s")
KEPT_AS_WRITTEN = re.compile(r"^(?:\s{2,}\S|\s*>|\s*\||\s*\[[^\]]+\]:\s)")
FENCE = re.compile(r"^\s*```")
SHELLCHECK_LINE = re.compile(r"^\s*shellcheck\s+\w+=")
TEXT_FOR_A_COMMAND = re.compile(r"""(?<!<)<<-?(['"]?)(\w+)\1""")


def tracked_files():
    command = ["git", "ls-files", "--", *COMMENT_IN]
    return subprocess.run(command, capture_output=True, text=True, check=True).stdout.splitlines()


def comment_pattern(path):
    """Returns the pattern of a comment line in this file. If the script skips the file, returns `None`."""
    absolute = Path(path).resolve().as_posix()
    return next((pattern for name, pattern in COMMENT_IN.items() if fnmatch(absolute, f"*/{name}")), None)


def without_text_for_commands(source):
    """Empties each line between `<<END` and `END` in a shell script, so the line numbers stay the same."""
    lines = source.splitlines()
    end = 0

    for number, line in enumerate(source.splitlines()):
        start = TEXT_FOR_A_COMMAND.search(line)

        if number < end or not start or HASH_COMMENT.match(line):
            continue

        ends = (later for later in range(number, len(lines)) if lines[later].strip() == start.group(2))
        # If `END` is missing, `end` is 0, and the next line changes nothing.
        end = next(ends, 0)
        lines[number + 1 : end] = [""] * (end - number - 1)

    return "\n".join(lines)


def comment_lines(source, pattern):
    """Yields (line number, indentation, comment marker, text after it) for each comment line."""
    for number, line in enumerate(source.splitlines(), start=1):
        match = pattern.match(line)
        if match and not (pattern is HASH_COMMENT and SHELLCHECK_LINE.match(match.group(3))):
            yield number, match.group(1), match.group(2), match.group(3)


def comment_paragraphs(source, pattern):
    """Yields each comment paragraph as a list with the number, the text, and the words of each line."""
    paragraph, previous, in_fence, list_column = [], None, False, None
    for number, indent, marker, text in comment_lines(source, pattern):
        if previous != (number - 1, indent, marker):
            in_fence, list_column = False, None
            yield from flush(paragraph)
        previous = (number, indent, marker)
        if FENCE.match(text):
            in_fence = not in_fence
        list_item = LIST_ITEM.match(text)
        if list_item:
            list_column = len(list_item.group())
        continues_item = list_column is not None and re.match(rf" {{{list_column}}}\S", text)
        if in_fence or FENCE.match(text) or not text.strip() or HEADING.match(text):
            yield from flush(paragraph)
            continue
        if KEPT_AS_WRITTEN.match(text) and not continues_item:
            list_column = None
            yield from flush(paragraph)
            continue
        if list_item:
            yield from flush(paragraph)
        paragraph.append((number, indent + marker + text.rstrip(), text.split()))
    yield from flush(paragraph)


def flush(paragraph):
    """Yields a copy of the paragraph if it has lines, and empties it."""
    if paragraph:
        yield list(paragraph)
    paragraph.clear()


def wrap_findings(source, pattern):
    for paragraph in comment_paragraphs(source, pattern):
        following = [words[0] for _, _, words in paragraph[1:]] + [None]
        for (number, line, words), next_word in zip(paragraph, following):
            if len(line) > COMMENT_WIDTH and len(words) > 1:
                yield number, f"comment line runs past column {COMMENT_WIDTH}"
            elif next_word and len(line) + 1 + len(next_word) <= COMMENT_WIDTH:
                yield number, f'comment line broken early; "{next_word}" fits on it'


def main(paths):
    findings = []
    for path in paths or tracked_files():
        pattern = comment_pattern(path)
        if not pattern or not Path(path).is_file():
            continue
        source = Path(path).read_text(encoding="utf-8")
        if path.endswith(".sh"):
            source = without_text_for_commands(source)
        findings += [f"{path}:{number}: {reason}" for number, reason in wrap_findings(source, pattern)]
    for finding in findings:
        print(finding)
    if findings:
        print("check-comment-wrap: the rule is in CODE_QUALITY.md, under Comments.", file=sys.stderr)
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
