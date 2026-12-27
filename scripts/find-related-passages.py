#!/usr/bin/env python3
"""Lists the passages in our documents that share the most words with your change.

If you change a rule in one document, another document may still state the old
rule. This script helps you find such a passage before a reviewer does. It
compares the Markdown files in your working copy with a commit. For each
paragraph that you added, changed, or deleted, it searches the rest of the
Markdown files for paragraphs with the same words. Rare words count more than
common ones. The script prints the 40 closest paragraphs that you did not
change. The closest one comes first. Read each one, and ask whether your change
makes it false. Run the script from the repository root:

    python3 scripts/find-related-passages.py

To compare with a commit other than the start of your branch, add the commit to
the command. To save the list in a file, add `> passages.local.md`. Git and this
script skip a file with that ending.

The script cannot tell whether two paragraphs disagree, so it never fails
because of what it finds. The script was tried on merged pull requests, and the
list contained about 60% of the other paragraphs that those requests edited. The
script misses a paragraph that uses different words for the old rule. Search for
those words yourself.

The search uses the FTS5 extension of SQLite (https://sqlite.org/). Python
(https://www.python.org/) includes SQLite. With `git grep`, you have to think of
the words to search for. This script takes the words from your change. The tool
yore (https://github.com/rahulrajaram/yore) finds similar documents, but not
single paragraphs. BlockWatch (https://github.com/mennanov/blockwatch) does not
fit, because someone would have to mark every paragraph by hand.
"""

import argparse
import re
import sqlite3
import subprocess
import sys
from collections import Counter
from pathlib import Path
from typing import NamedTuple

# A longer list finds more passages and takes longer to read.
PASSAGES_TO_PRINT = 40
MATCHES_FOR_EACH_CHANGE = 20
# Each changed text gets its own search. The closest passage gets one fifth of a
# point. The second closest gets one sixth, and so on. The script adds up the
# points and prints the passages with the most points.
RANK_OFFSET = 5
# Shorter passages are mostly headings and labels, so the script never lists them.
FEWEST_WORDS_TO_LIST = 6

STARTS_A_PASSAGE = re.compile(r"\s*([-*]|\d+\.)\s|#|\|")


class Passage(NamedTuple):
    file: str
    line: int
    text: str


def git(*arguments):
    return subprocess.run(["git", *arguments], stdout=subprocess.PIPE, text=True, encoding="utf-8", check=True).stdout


def words_in(text):
    return re.findall(r"\w+", text.lower())


def passages_in(file, text):
    """Splits a document into paragraphs, list items, and table rows."""
    blocks = []
    after_a_blank_line = True
    for number, line in enumerate(text.splitlines(), start=1):
        if after_a_blank_line or STARTS_A_PASSAGE.match(line):
            blocks.append((number, []))
        blocks[-1][1].append(line.strip())
        after_a_blank_line = not line.strip()

    passages = [Passage(file, number, " ".join(lines).strip()) for number, lines in blocks]
    return [passage for passage in passages if words_in(passage.text)]


def passages_at(commit):
    files = git("ls-tree", "-r", "-z", "--name-only", commit).split("\0")
    documents = [file for file in files if file.endswith(".md")]
    return [passage for file in documents for passage in passages_in(file, git("show", f"{commit}:{file}"))]


def passages_in_working_copy():
    files = git("ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.md").split("\0")
    # Git still lists a file that you deleted without staging the deletion.
    documents = [file for file in files if Path(file).is_file()]
    return [passage for file in documents for passage in passages_in(file, Path(file).read_text(encoding="utf-8"))]


def changed_and_unchanged(before, now):
    """Returns the text of every changed passage, and the passages that stayed the same."""
    old = {(passage.file, passage.text) for passage in before}
    new = {(passage.file, passage.text) for passage in now}
    changed = sorted(text for _, text in old ^ new)
    unchanged = [passage for passage in now if (passage.file, passage.text) in old]
    return changed, unchanged


def closest(changed, unchanged):
    """Returns the unchanged passages that share the most words with the changed texts."""
    candidates = [passage for passage in unchanged if len(words_in(passage.text)) >= FEWEST_WORDS_TO_LIST]
    index = sqlite3.connect(":memory:")
    # The Porter stemmer makes "stops" match "stopped".
    index.execute("create virtual table passages using fts5(text, tokenize = 'porter')")
    index.executemany("insert into passages(rowid, text) values (?, ?)", enumerate(p.text for p in candidates))

    scores = Counter()
    for text in changed:
        search = " OR ".join(f'"{word}"' for word in sorted(set(words_in(text))))
        matches = index.execute(
            "select rowid from passages where passages match ? order by rank limit ?", (search, MATCHES_FOR_EACH_CHANGE)
        )
        for place, (row,) in enumerate(matches):
            scores[row] += 1 / (RANK_OFFSET + place)

    return [candidates[row] for row, _ in scores.most_common(PASSAGES_TO_PRINT)]


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("commit", nargs="?", help="the commit to compare with. The default is the start of your branch")
    commit = parser.parse_args().commit or git("merge-base", "refs/remotes/origin/main", "HEAD").strip()

    changed, unchanged = changed_and_unchanged(passages_at(commit), passages_in_working_copy())

    if not changed:
        print("No Markdown file has a changed paragraph.", file=sys.stderr)
        return 0

    for passage in closest(changed, unchanged):
        print(f"{passage.file}, line {passage.line}:\n\n> {passage.text}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
