#!/usr/bin/env python3
"""Finds sentences that stop being true once a missing part of Dispatch-R is built.

"Until sign-in is built, anyone can see the list" is such a sentence. If such a
sentence is not in scripts/temporary-wording.toml, the script refuses it. For
each sentence, that list names the part of Dispatch-R that will make the sentence
false. After the part is built, the script reports each sentence listed for that
part.

The script looks for phrases such as "until ... is built", "Dispatch-R has no
... yet", and "for now". A sentence with other words passes. The script skips the
text that comes after TODO in a comment or a paragraph, because a search for TODO
already finds that text. Run the script from the repository root:

    pre-commit run check-temporary-wording --all-files

Lists every found problem. If anything is wrong, the script exits with status 1.

Similar tools: Vale (https://vale.sh/) can find these phrases. But a rule in
Vale cannot leave out the sentences on our list, and it cannot tell whether a
part of Dispatch-R is built.
"""

import re
import subprocess
import sys
from pathlib import Path

import tomli

LIST = "scripts/temporary-wording.toml"
ROADMAP = Path("docs/ROADMAP.md")
# The script skips these files because they quote sentences that it refuses.
SKIPPED = re.compile(r"\.vale/|scripts/(tests/test-)?(check-)?temporary-wording\.")

BUILT = r"(?:built|designed|implemented|merged|supported)"
TEMPORARY = re.compile(
    # The script allows "waits until a page is built", because those words describe
    # a running program. It also allows "until the train is built", because a
    # railroad builds trains every day.
    rf"(?<!wait )(?<!waits )(?<!waiting )\buntil (?:[^\s.;:]+ ){{1,12}}?(?<!\btrain )(?<!\btrains )(?:is|are|has been|have been) {BUILT}\b"
    r"|\bDispatch-R (?:has no|does not have|doesn't have)\b[^.]*? yet\b"
    # In code, `for now in` starts a loop.
    r"|\bfor now\b(?! in\b)",
    re.IGNORECASE,
)
COMMENT_MARKER = re.compile(r"^\s*(//[/!]?|#+|<!--)?\s*")
LIST_MARKER = re.compile(r"(?:[-*]|\d+\.)\s+")
SENTENCE_END = re.compile(r"(?<=[.!?])\s+(?=[A-Z`\"“*])")


def paragraphs_in(text):
    """Returns each paragraph, list item, and comment with the number of its first line."""
    lines, start = [], 1
    in_comment = False  # nomut - no paragraph can end before the first line
    for number, line in enumerate([*text.splitlines(), ""], 1):
        opening = COMMENT_MARKER.match(line)
        words = line[opening.end() :].rstrip()
        marker = LIST_MARKER.match(words)
        was_in_comment, in_comment = in_comment, bool(opening[1])
        if lines and (marker or not words or in_comment != was_in_comment):
            yield start, "\n".join(lines)
            lines = []
        if words:
            start = start if lines else number
            lines.append(words[marker.end() :] if marker else words)


def temporary_sentences(text):
    for start, whole in paragraphs_in(text):
        paragraph, end = whole.partition("TODO")[0], 0
        for sentence in SENTENCE_END.split(paragraph):
            first = paragraph.index(sentence, end)
            end = first + len(sentence)
            match = TEMPORARY.search(" ".join(sentence.split()))
            if match:
                yield start + paragraph.count("\n", 0, first), " ".join(sentence.split())


def tracked_files():
    names = subprocess.run(["git", "ls-files", "-z"], capture_output=True, text=True, check=True).stdout
    for name in names.split("\0"):
        if name and not SKIPPED.match(name) and Path(name).is_file():
            yield name


def read(name):
    """Reads a file. If the file is not text, the function returns an empty string."""
    try:
        return Path(name).read_text(encoding="utf-8")
    except UnicodeDecodeError:
        return ""


def joined(text):
    return " ".join(line for _, paragraph in paragraphs_in(text) for line in paragraph.split())


def is_built(part):
    """Finds out whether the part is built. If the roadmap has no line for the part, the function returns `None`."""
    if "path" in part:
        return any(Path().glob(part["path"]))
    if "gone" in part:
        return part["gone"]["words"] not in joined(read(part["gone"]["file"]))

    for line in ROADMAP.read_text(encoding="utf-8").splitlines():
        if line.startswith(f"| {part['roadmap']}"):
            return line.rstrip("| ").endswith("| done")
    return None


def problems_with(part):
    built = is_built(part)
    if built is None:
        yield (
            f'{LIST}: {ROADMAP} has no line that begins with "{part["roadmap"]}".'
            f' Correct the `roadmap` key of the part "{part["name"]}".'
        )
    for sentence in part["sentences"]:
        file, words = sentence["file"], sentence["words"]
        if not Path(file).is_file() or words not in joined(read(file)):
            yield f'{LIST}: {file} does not have the words "{words}". Correct the entry or delete it.'
        elif built:
            yield (
                f'{file}: The part "{part["name"]}" is built, so "{words}" is out of date.'
                " Rewrite or remove that sentence."
            )


def main():
    parts = tomli.loads(Path(LIST).read_text(encoding="utf-8")).get("part", [])
    problems = [problem for part in parts for problem in problems_with(part)]
    listed = [(entry["file"], entry["words"]) for part in parts for entry in part["sentences"]]
    for name in tracked_files():
        for line, sentence in temporary_sentences(read(name)):
            if not any(name == file and words in sentence for file, words in listed):
                problems.append(f"{name}:{line}: {sentence}")

    for problem in problems:
        print(problem)
    if problems:
        print(
            f"If a sentence is true only for now, add it to {LIST} under the part that will make it false.",
            file=sys.stderr,
        )
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
