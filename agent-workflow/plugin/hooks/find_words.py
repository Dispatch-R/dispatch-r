#!/usr/bin/env python3
"""Finds what the project's owner wrote about a topic.

    python3 find_words.py boxcar window     list the entries that have one of the words
    python3 find_words.py --read boxcar     print these entries in full
    python3 find_words.py --list            list the heading of every entry
    python3 find_words.py 'label*'          also find "labels" and "labeled"

The program searches for whole words. To find longer words too, put a * at the start or the end of your word, and put
quotation marks around it. If no entry has any of the words, the program exits with status 1.

This program needs Python (https://www.python.org/) 3.11 or later. The setting `words` in settings.toml names the file
with the owner's messages. The README.md of the plugin describes that file.

"grep" prints only the lines that have a word. With --read, this program prints the whole message with its date and
time, so an agent also reads the rest of the message.
"""

import argparse
import re
import sys

import owner_words


def pattern(word):
    """Returns a pattern for a search word. A * at the start or the end lets the word be a part of a longer word."""
    start = "" if word.startswith("*") else r"(?<![^\W_])"
    end = "" if word.endswith("*") else r"(?![^\W_])"
    return re.compile(start + re.escape(word.strip("*")) + end, re.IGNORECASE)


def matching(entries, words):
    patterns = [pattern(word) for word in words]
    return [entry for entry in entries if any(one.search(entry) for one in patterns)]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("words", nargs="*")
    parser.add_argument("--read", action="store_true", help="print the entries in full")
    parser.add_argument("--list", action="store_true", help="list the heading of every entry")
    arguments = parser.parse_args()

    if not arguments.words and not arguments.list:
        parser.error("give at least one word, or --list")
    if any(not word.strip("* ") for word in arguments.words):
        parser.error("a word needs at least one letter or digit")

    entries = owner_words.read_all()
    found = entries if arguments.list else matching(entries, arguments.words)
    if arguments.read and found:
        print(f"{owner_words.WHO_WROTE_IT}\n")
    for entry in found:
        print(entry if arguments.read else owner_words.heading(entry))

    wider = [f"*{word.strip('*')}*" for word in arguments.words]
    more = len(matching(entries, wider)) - len(found)
    if more > 0:
        command = " ".join(["find_words.py", *(f"'{word}'" for word in wider)])
        print(
            f"Entries that have a word only inside a longer word: {more}. This command finds them: {command}",
            file=sys.stderr,
        )
    if arguments.words and not found:
        sys.exit(
            "No entry has any of these words. Try other words for the same topic, or read the headings with --list."
        )


if __name__ == "__main__":
    main()
