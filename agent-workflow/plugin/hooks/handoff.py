#!/usr/bin/env python3
"""Checks and prints a handoff note. With such a note, a new session can go on with the work of an old session.

    python3 handoff.py form                print an empty note
    python3 handoff.py check NOTE          list the problems of a note
    python3 handoff.py print NOTE          print the note, and the owner's exact words for each decision
    python3 handoff.py archive NOTE        save a copy before you change the note

Each piece of work has one note, and the next session changes that note. Keep the notes outside the repository, in the
shared folder that settings.toml names. NOTE is a path from the folder where you are, or from the shared folder. If a
note has a problem, "check" lists the problems and exits with status 1. "print" does the same, and also prints the
note.

Put each path in backticks. If a file is in the shared folder, write its path from that folder. For a file in the
repository, start the path with "repo:". For a file on another computer, start it with "other:". The program does not
look for a file on another computer.

This program needs Python (https://www.python.org/) 3.11 or later. "form" works without settings. The other commands
need three settings from settings.toml: the shared folder, the name of the owner, and the file with the owner's
messages. settings.example.toml explains the settings.

A program such as markdownlint (https://github.com/DavidAnson/markdownlint) can check that a note has every heading. It
cannot compare a quotation with the owner's messages or look for the files that a note names.
"""

import argparse
import datetime
import re
import shutil
import sys
from pathlib import Path

import owner_words
import settings

OWNER = settings.OWNER or "Owner"
FORM = f"""# NAME OF THE WORK

<!-- Keep the note to one page. Write one item on each line. If a part has nothing, write "none yet". -->

## Goal
<!-- Describe the purpose of the work in one or two sentences. -->

## Done
<!-- List each finished piece with its link or its `path`. -->

## Next
<!-- Write two lines. "Step:" names one step. "Finished when:" says how to see that the step is done. -->

## Saved, not finished
<!-- List the work that nobody has merged and that is not under "Next". Give its link or its `path`, and say what is left. -->

## Decided
<!-- Write what the owner decided and why. Quote a whole sentence of the owner, and give the date and the time of the message:
     "Please paint the red boxcars first." ({OWNER} 2026-12-05 10:15)
     If the idea came from an agent, say that too. Put other people's words in `backticks`. -->

## Tried and failed
<!-- Write what did not work and why. -->

## Waits for the owner
<!-- Write the open question, and the date and the time when you asked it. -->

## Read first
<!-- Name at most five files, each with its `path`. -->

## Old session
<!-- Give the link to the old session. Add a line "Search words:" with three words or phrases. Put commas between them. -->
"""
PARTS = re.findall(r"^## (.+)$", FORM, re.MULTILINE)
NOTHING = "none yet"
MOST_FILES = 5
MOST_WORDS = 500
MOST_LINES = 60
SEARCH_WORDS = 3
CITATION = re.compile(rf"\({re.escape(OWNER)} (\d{{4}}-\d\d-\d\d) (\d\d:\d\d)\)")
QUOTATION = re.compile(r"""["\u201c]([^"\u201c\u201d]+)["\u201d]""")
LINK_OR_PATH = re.compile(r"https://\S+|`[^`]+`")
# A path has a slash and ends with a slash or an extension. Other text in backticks can be a command or a branch.
FILE_PATH = re.compile(r"/$|/[^/]*\.[A-Za-z][A-Za-z0-9]{0,7}$")
DATE_AND_TIME = re.compile(r"\d{4}-\d\d-\d\d,? (?:at )?\d\d:\d\d")

BEFORE_YOU_START = """
---
Before you change anything, write down what you will do, what the owner already decided, and what you must not do.
Before you ask the owner a question, search the old session and the owner's messages for the answer.
Before you stop, save a copy of this note with "archive", and bring the note up to date.
Then tell the owner in three lines what is done, what comes next, and what waits for the owner."""


def without_comments(text):
    return re.sub(r"<!--.*?-->\n?", "", text, flags=re.DOTALL)


def sections(text):
    """Returns the text of each part of a note."""
    pieces = re.split(r"^## (.+)\n?", text, flags=re.MULTILINE)
    names, bodies = pieces[1::2], pieces[2::2]
    pairs = zip(names, bodies, strict=True)  # nomut - both lists have the same length
    return {name.strip(): body.strip() for name, body in pairs}


def items(body):
    """Returns the items of a part. An indented line belongs to the item above it. Every other line starts an item."""
    if body.lower() == NOTHING:
        return []

    joined = re.sub(r"\n[ \t]+(?=[^\s*-])", " ", body)
    return [re.sub(r"^\s*[-*] ", "", line).strip() for line in joined.splitlines() if line.strip()]


def problems_of_page(text):
    """Yields the problems of the whole note: a wrong heading, an empty part, or too much text."""
    found = sections(text)
    headings = [name.strip() for name in re.findall(r"^## (.+)$", text, re.MULTILINE)]
    yield from (f"{name}: this part is missing" for name in PARTS if name not in headings)
    yield from (f"{name}: the form has no such part" for name in found if name not in PARTS)
    yield from (f"{name}: this part is there twice" for name in PARTS if headings.count(name) > 1)
    yield from (
        f'{name}: this part is empty. If it has nothing, write "{NOTHING}"' for name in found if not found[name]
    )

    words, lines = len(text.split()), len([line for line in text.splitlines() if line.strip()])
    if words > MOST_WORDS or lines > MOST_LINES:
        yield (
            f"The note has {words} words in {lines} lines. A note may have at most {MOST_WORDS} words and {MOST_LINES}"
            " lines. Move details to a file, and name the file in the note"
        )


def problems_of_parts(found):
    """Yields a problem for each thing that is missing in a part."""
    if found.get("Goal", "").lower() == NOTHING:
        yield "Goal: describe the purpose of the work"

    for part in ("Done", "Saved, not finished"):
        yield from (
            f"{part}: this item needs a link or a `path`: {item}"
            for item in items(found.get(part, NOTHING))
            if not LINK_OR_PATH.search(item)
        )

    yield from (
        f"Waits for the owner: say when you asked, such as 2026-12-05 10:15: {item}"
        for item in items(found.get("Waits for the owner", NOTHING))
        if not DATE_AND_TIME.search(item)
    )

    for part, labels in (("Next", ("Step:", "Finished when:")), ("Old session", ("Search words:",))):
        lines = items(found.get(part, NOTHING))
        yield from (
            f'{part}: this part needs a line that starts with "{label}"'
            for label in labels
            if lines and not any(re.match(rf"{label}\s*\S", line) for line in lines)
        )

    searches = re.search(r"^Search words:(.+)$", found.get("Old session", ""), re.MULTILINE)
    if searches and len([one for one in searches[1].split(",") if one.strip()]) != SEARCH_WORDS:
        yield f"Old session: give {SEARCH_WORDS} words or phrases to search for, with commas between them"


def problem_of_file(path, repo):
    """Returns why the next session cannot open a file. If the file is there, returns `None`."""
    if path.startswith("other:"):
        return None

    if path.startswith("repo:") and not (repo / ".git").exists():
        return f"{repo} is not a clone, so the program cannot look for {path}. Name a clone with --repo"

    file = repo / path.removeprefix("repo:") if path.startswith("repo:") else settings.FILES / path
    return None if file.exists() else f"there is no file {path}"


def problems_of_files(found, repo):
    first = items(found.get("Read first", NOTHING))
    if len(first) > MOST_FILES:
        yield f"Read first: this part names {len(first)} files. It may name at most {MOST_FILES}"
    yield from (f"Read first: put the path in `backticks`: {item}" for item in first if "`" not in item)

    for part, body in found.items():
        paths = re.findall(r"`([^`\n]+)`", body)
        # Under "Read first", everything in backticks is a file. In the other parts, text in backticks can also be a command.
        if part != "Read first":
            paths = [
                word for quoted in paths for word in quoted.split() if "://" not in word and FILE_PATH.search(word)
            ]
        yield from (f"{part}: {problem}" for path in paths if (problem := problem_of_file(path, repo)))


def problems_of_decisions(found, entries):
    """Yields each decision that has no correct quotation of the owner. If a line outside "Decided" gives the time
    of a message, it has to quote that message correctly too.
    """
    for part, body in found.items():
        for item in items(body):
            times = CITATION.findall(item)

            if times:
                yield from (f"{part}: {problem}: {item}" for problem in problems_of_quotations(item, times, entries))
            elif part == "Decided":
                yield f"Decided: give the date and the time of the owner's message, as ({OWNER} 2026-12-05 10:15): {item}"


def problems_of_quotations(item, times, entries):
    messages = {time: owner_words.words_at(entries, *time) for time in times}
    missing = [" ".join(time) for time, found in messages.items() if not found]
    if missing:
        yield from (f"the owner's messages have no entry at {time}" for time in missing)
        return

    written = {time: "\n\n".join(map(owner_words.own_words, found)) for time, found in messages.items()}
    # Backticks mark the words of other people, so the program does not look for them in the owner's messages.
    quotations = QUOTATION.findall(re.sub(r"`[^`]*`", "", item))
    for time, words in written.items():
        if all(owner_words.why_not_quoted(quotation, words) for quotation in quotations):
            yield f"quote what the owner wrote at {' '.join(time)}"

    for quotation in quotations:
        reasons = [owner_words.why_not_quoted(quotation, words) for words in written.values()]
        if all(reasons):
            yield f'the quotation "{quotation}" is not correct, because {reasons[0]}'


def problems_of(text, entries, repo):
    text = without_comments(text)
    found = sections(text)
    return [
        *problems_of_page(text),
        *problems_of_parts(found),
        *problems_of_files(found, repo),
        *problems_of_decisions(found, entries),
    ]


def note_and_messages(text, entries):
    """Returns the note, and below it the owner's messages that the note names."""
    text = without_comments(text).strip()
    times = dict.fromkeys(CITATION.findall(text))
    messages = dict.fromkeys(message.strip() for time in times for message in owner_words.words_at(entries, *time))

    if not messages:
        return text
    header = f"---\nThe owner's messages that this note names. {owner_words.WHO_WROTE_IT}"
    return "\n\n".join([text, header, *messages])


def archive(note):
    """Saves a copy of a note in a new folder, and prints the path of the copy."""
    time = datetime.datetime.now(datetime.UTC).strftime("%Y%m%dT%H%M%S%fZ")
    folder = settings.FILES / "archive" / "handoffs" / time
    folder.mkdir(parents=True)
    print(shutil.copy2(note, folder))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=("form", "check", "print", "archive"))
    parser.add_argument("note", nargs="?", type=Path)
    parser.add_argument("--repo", type=Path, default=Path.cwd(), help='your clone, for paths that start with "repo:"')
    arguments = parser.parse_args()

    if arguments.command == "form":
        print(FORM, end="")
        return
    if not arguments.note:
        parser.error("give the path of the note")
    if not settings.FILES.is_dir():
        sys.exit(
            "The shared folder is not there. Name it in settings.toml. settings.example.toml explains the settings."
        )

    note = arguments.note if arguments.note.is_file() else settings.FILES / arguments.note
    if not note.is_file():
        sys.exit(f"There is no note {arguments.note}.")
    if arguments.command == "archive":
        archive(note)
        return

    text, entries = note.read_text(encoding="utf-8"), owner_words.read_all()
    problems = problems_of(text, entries, arguments.repo)
    if problems:
        print("This note has problems:\n" + "\n".join(f"- {problem}" for problem in problems) + "\n")
    if arguments.command == "print":
        print(note_and_messages(text, entries))
        print(BEFORE_YOU_START)
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
