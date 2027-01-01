"""You give a date and a time, and this program finds the messages that the project's owner wrote then.

The file with the owner's messages has one entry for each message or group of messages. An entry starts with a heading
such as "## 2026-12-05 10:15 UTC, the color of the boxcars". Each line of the owner's words starts with ">".
"""

import re
import sys

import settings

# This pattern matches a heading such as "## 2026-12-25 07:25 to 07:30 UTC (...)" or "## 2026-12-25 about 00:46 UTC".
HEADING = re.compile(
    r"## (?P<date>\d{4}-\d\d-\d\d)(?:/\d\d)?,? (?:about )?(?P<first>\d\d:\d\d)(?::\d\d)?"
    r"(?:(?P<joiner> to | and |-)(?P<last>\d\d:\d\d))?"
)
# An entry can have more than one message. This pattern matches the start of a later message, such as "At 20:49 UTC,
# ...", "- 05:13, ...", or "09:24 UTC, the owner ...".
LATER = re.compile(r"^(?=(?:At |- )\d\d:\d\d|\d\d:\d\d(?: UTC|Z))", flags=re.MULTILINE)
LATER_TIME = re.compile(r"(?:At |- )?(\d\d:\d\d)")
WHO_WROTE_IT = "The owner wrote the lines that start with one >. A line that starts with two > quotes somebody else."
# An item of a list starts with a mark such as "- ", "2. ", or "2) ".
ITEM = r"[ \t]*(?:[-*+\u2022]|\d+[.)])\s"
WORD = re.compile(r"[^\W_]+(?:'[^\W_]+)*")


def entries(path):
    """Returns every entry of the file. Each entry starts with its "## " heading."""
    return re.split(r"^(?=## )", path.read_text(encoding="utf8"), flags=re.MULTILINE)[1:]


def heading(entry):
    return entry.splitlines()[0][3:]


def heading_covers(found, time):
    """Returns whether a heading has a range, such as "10:00 to 10:30", that includes the time."""
    return found["joiner"] in (" to ", "-") and found["first"] <= time <= found["last"]


def end_of_message(part):
    """Cuts off a "**date, ...:**" line that starts the next group of messages."""
    return re.split(r"^(?=\*\*)", part, flags=re.MULTILINE)[0]


def words_at(all_entries, date, time):
    """Returns what the owner wrote at a date and a time. If one message of an entry has that time, the result has that
    message without the rest of the entry.
    """
    matches = []

    for entry in all_entries:
        if not entry.startswith(f"## {date}"):
            continue

        head, *later = LATER.split(entry)
        found = HEADING.match(entry)
        title = f'## {date} {time} UTC, a later message in the entry "{heading(head)}"'
        inside = [f"{title}\n\n{end_of_message(part)}" for part in later if LATER_TIME.match(part)[1] == time]

        # If a later message has exactly the wanted time, the function ignores a range in the heading that includes the
        # time.
        in_heading = found and (time in (found["first"], found["last"]) or (not inside and heading_covers(found, time)))
        # An entry can have no words of the owner between its heading and the start of the second message. In that case,
        # if a later message has the wanted time, the function returns that message. If no later message has the time,
        # the function returns the whole entry.
        only_a_heading = len(head.strip().splitlines()) == 1

        if in_heading and not (inside and only_a_heading):
            matches.append(head if later and not only_a_heading else entry)

        matches += inside

    if matches:
        return matches

    # If the time is only inside a line, as in "Alex added at 21:12 UTC", the function returns the whole entry.
    spoken = re.compile(rf"\b{time} UTC\b")
    return [entry for entry in all_entries if entry.startswith(f"## {date}") and spoken.search(entry)]


def own_words(entry):
    """Returns only the owner's words of an entry, with an empty line in place of every other line. A line that starts
    with two ">" has words that the owner quoted.
    """
    lines = [line if line.startswith(">") and not re.match(r"> ?>", line) else "" for line in entry.splitlines()]
    return "\n".join(line[1:].rstrip() for line in lines)


def words_of(text):
    """Returns the words of a text in small letters and without punctuation."""
    return " ".join(WORD.findall(text.lower().replace("\u2019", "'")))


def indentation(line):
    return len(line) - len(line.lstrip(" \t"))


def sentences_of(text):
    """Returns the words of each sentence. A list counts as a part of the sentence above it, because a line such as "Do
    not do these:" changes what each item means. If the line above the list ends with a period, the list stands alone.
    """
    sentences, above, joined = [], "", False

    for gap, piece in re.findall(rf"(\A|\n\s*\n|\n(?={ITEM}))(.*?)(?=\n\s*\n|\n{ITEM}|\Z)", text, re.DOTALL):
        mark, above_is_item = re.match(ITEM, piece), re.match(ITEM, above)
        # A line such as "**Do not do these:**" can have other marks after the colon.
        end = above.rstrip(" \t\n*_)\"'")[-1:]
        is_list_below = mark and not above_is_item and gap == "\n" and end not in ".!?"
        is_inside_item = above_is_item and indentation(piece) > indentation(above)
        joined = bool(end == ":" or is_list_below or is_inside_item or (mark and joined))

        if joined:
            sentences[-1] += f" {piece}"
        else:
            start = mark.end() if mark else 0
            sentences += [piece[:start], *re.split(r"(?<=[.!?])\s+", piece[start:])]
        above = piece

    return [words for sentence in sentences if (words := words_of(sentence))]


def why_not_quoted(quotation, written):
    """Compares a quotation with the owner's words. If the quotation is correct, returns `None`. Otherwise, returns the
    problem. A quotation has to have whole sentences, because a part of a sentence can mean the opposite: "paint the
    boxcars" is a part of "Do not paint the boxcars".
    """
    quoted, sentences = sentences_of(quotation), sentences_of(written)
    # Each sentence is on its own line here.
    lines, wanted = ("\n" + "\n".join(one) + "\n" for one in (sentences, quoted))

    # A list below a colon counts as one sentence, although its items can end with a period. For this reason, the
    # function also compares the whole quotation with each sentence.
    if quoted and (wanted in lines or " ".join(quoted) in sentences):
        return None
    if quoted and wanted.replace("\n", " ") in lines.replace("\n", " "):
        return "it does not have whole sentences. Quote each sentence in full, with the punctuation at its end"
    return "the owner's words of that time do not have it"


def read_all():
    """Returns every entry of the file that the settings name. If the program cannot read the file, it stops."""
    file = settings.FILES / settings.OWNER_WORDS

    try:
        return entries(file)
    except OSError as error:
        sys.exit(
            f"The program cannot read the file with the owner's messages: {error}. settings.example.toml explains the settings."
        )
