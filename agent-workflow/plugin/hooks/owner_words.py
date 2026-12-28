"""You give a date and a time, and this program finds the messages that the project's owner wrote then.

The file with the owner's messages has one entry for each message or group of messages. An entry starts with a heading
such as "## 2026-12-05 10:15 UTC, the color of the boxcars". Each line of the owner's words starts with ">".
"""

import re

# This pattern matches a heading such as "## 2026-12-25 07:25 to 07:30 UTC (...)" or "## 2026-12-25 about 00:46 UTC".
HEADING = re.compile(
    r"## (?P<date>\d{4}-\d\d-\d\d)(?:/\d\d)?,? (?:about )?(?P<first>\d\d:\d\d)(?::\d\d)?"
    r"(?:(?P<joiner> to | and |-)(?P<last>\d\d:\d\d))?"
)
# An entry can have more than one message. This pattern matches the start of a later message, such as "At 20:49 UTC,
# ...", "- 05:13, ...", or "09:24 UTC, the owner ...".
LATER = re.compile(r"^(?=(?:At |- )\d\d:\d\d|\d\d:\d\d(?: UTC|Z))", flags=re.MULTILINE)
LATER_TIME = re.compile(r"(?:At |- )?(\d\d:\d\d)")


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
