"""If nobody has chosen a model for a new thread, this program refuses to start the thread. If a change has not passed
our checks, the program refuses to start a reviewer. If a usage limit is nearly reached, the program refuses each
agent that a thread wants to start. It does not check the limits before a new thread. See usage_limit.py. If a thread
already has a long conversation, the program refuses a message to that thread once. See long_threads.py.

Claude Code (https://claude.com/product/claude-code) runs this program before each tool call that starts a thread or an
agent, and before each message to a thread. The program gets the call as JSON. If the call breaks a rule, the program prints a refusal. The refusal names
the missing step and the command for it. If the program itself breaks, it allows the call and asks Claude to report the
problem.

A thread needs a decision about the model and the effort. A program that you name in settings.toml saves the decision.
Before a reviewer starts, the files that the reviewer reads have to pass our checks.
"""

import json
import re
import shlex
import subprocess
import sys
import traceback
from datetime import UTC, datetime, timedelta
from pathlib import Path

# hooks.json starts Python (https://www.python.org/) with -I. Python then looks for our other programs only in the
# folders that this line adds.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import long_threads
import settings
import usage_limit

# In a project on claude.ai, the coordinator starts a thread with this tool. hooks.json has the same name.
START_THREAD = "mcp__hearthbot__start_thread"
# These tools start no agent inside a thread, so the usage limits do not matter for them.
NO_AGENT = (START_THREAD, long_threads.MESSAGE_THREAD)
# The coordinator chooses the model just before it starts a thread. If a decision is older than this limit, we treat it
# as a decision for an earlier thread with the same title.
GOOD_FOR = timedelta(hours=1)
# The shared folder can record the time of a file a few seconds late.
STORED_LATE = timedelta(seconds=10)
TAKEOVER = "--note NOTE --newer-than TIME_OF_THE_LAST_CHANGE"
# If scripts/run-checks.sh has the option --has-passed, this program uses the option to ask whether the checks passed.
CHECKS = "scripts/run-checks.sh"
HAS_PASSED = "--has-passed"
MAIN = "refs/remotes/origin/main"
REVIEWER_MESSAGE = re.compile(
    r"(?:You are reviewing work for the Dispatch-R project\. )?"
    r"Your whole brief is the file (?P<brief>/\S+)\. Read it in full and follow it\."
)
DIFF = re.compile(r"git diff (?P<base>[0-9a-f]{40}) (?P<change>[0-9a-f]{40})")


class Refused(Exception):
    """The call breaks a rule. The text of this error names the missing step."""


def name_of(title):
    """Returns the name of the files about a thread. The program that saves the decisions uses the same name."""
    return re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")  # nomut - the text has only small letters


def set_aside(file):
    return (
        f"Keep a copy, and decide again:\nmv --backup=numbered {file} {file}.damaged\n{settings.DECIDE} decide --help"
    )


def last_decision(title):
    file = settings.FILES / settings.DECISIONS / f"{name_of(title)}.decisions.json"
    if not file.is_file():
        raise Refused(
            f'Nobody has decided how to do "{title}" yet. Run this first, with the same title:\n'
            f"{settings.DECIDE} decide {shlex.quote(title)} --nothing-before\n"
            f"If the thread takes over existing work, use {TAKEOVER} in place of --nothing-before.\n"
            f"{settings.DECIDE} decide --help explains the other options that the command needs."
        )

    try:
        decision = json.loads(file.read_text(encoding="utf-8"))[-1]
        age = datetime.now(UTC) - datetime.fromisoformat(decision["time"])
        missing = {"thread", "model", "effort", "note"} - decision.keys()
    except (ValueError, LookupError, TypeError, AttributeError) as error:
        raise Refused(
            f"The program cannot read the decision, because {file} is damaged ({error}). {set_aside(file)}"
        ) from error

    if missing:
        names = ", ".join(sorted(missing))
        raise Refused(f"The last decision in {file} does not have {names}. {set_aside(file)}")

    if age > GOOD_FOR:
        raise Refused(
            f'The decision for "{title}" is from {decision["time"]}. A decision that old belongs to an earlier thread. Decide again:\n'
            f'{settings.DECIDE} change {shlex.quote(title)} --thread new {TAKEOVER} --reason "..."\n'
            "If nobody has started the work, use --nothing-before in place of --note and --newer-than."
        )

    return decision


def check_choice(call, title, decision):
    if decision["thread"] != "new":
        raise Refused(
            f"The decision is to use the old thread {decision['thread']}. Send the work there with message_thread."
            f' If a new thread is better, run:\n{settings.DECIDE} change {shlex.quote(title)} --thread new {TAKEOVER} --reason "..."'
        )

    # The coordinator can write the length of the context after the name of a model, as in claude-opus-5-6[1m].
    call = call | {"model": (call.get("model") or "").partition("[")[0]}
    wrong = [name for name in ("model", "effort") if call.get(name) != decision[name]]
    if wrong:
        decided = " and ".join(f"{name} {decision[name]}" for name in wrong)
        called = " and ".join(f"{name} {call.get(name) or 'not set'}" for name in wrong)
        options = " ".join(f"--{name} VALUE" for name in wrong)
        raise Refused(
            f"The decision is {decided}, and the call has {called}. Start the thread as decided. If the work needs a"
            f' stronger model or more effort, save the reason first:\n{settings.DECIDE} change {shlex.quote(title)} {options} --reason "..."'
        )


def check_note(call, title, decision):
    """If the thread takes over existing work, the decision names a note about that work. The instructions have to name
    the same note. If someone changed the note after the decision, the program refuses the call.
    """
    note = decision["note"]
    if note is None:
        return

    if Path(note).name not in call.get("instructions", ""):
        raise Refused(f"The new thread takes over existing work. Tell it in the instructions to read {note} first.")

    file = settings.FILES / note
    latest = datetime.fromisoformat(decision["time"]) + STORED_LATE
    if not file.is_file() or file.stat().st_mtime > latest.timestamp():
        raise Refused(
            f"The note {note} is gone, or someone changed it after the decision. Check what happened to the note, and then save the decision again:\n"
            f'{settings.DECIDE} change {shlex.quote(title)} --reason "the note changed"'
        )


def check_new_thread(call):
    title = call.get("title", "")
    if not name_of(title):
        raise Refused(
            f"Give the thread a title, and decide with the same title. To see how, run:\n{settings.DECIDE} decide --help"
        )

    decision = last_decision(title)
    check_choice(call, title, decision)
    check_note(call, title, decision)


def git(folder, *arguments):
    """Returns what git prints. If git reports an error, returns an empty text."""
    command = ["git", "-C", str(folder), *arguments]
    # The program runs git directly. The command names git without a folder, because git can be in a different folder on
    # each computer.
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    return "" if result.returncode else result.stdout.strip()


def find_changes(base, change, folder):
    """A review compares two versions of the files. Returns each clone that has both versions. Also returns the hash of
    the changed files.

    The brief can name a commit, and it can also name changes that nobody has committed. The function also looks in the
    usual folder for clones, because Claude Code may run in the folder above the clone.
    """
    places = [Path(folder), *sorted(settings.CLONES.glob("*/"))]
    trees = [
        (place, git(place, "rev-parse", "--verify", "--quiet", f"{change}^{{tree}}"))
        for place in places
        if git(place, "cat-file", "-t", base)
    ]
    return [(place, tree) for place, tree in trees if tree]


def knows_main(clone):
    return bool(git(clone, "rev-parse", "--verify", "--quiet", MAIN))


def script_of_main(clone, base):
    """Returns scripts/run-checks.sh from the newest commit of main that the change builds on.

    The program never runs an edited copy of the script. If the change builds on an older commit of main, the program
    runs the script from that commit.
    """
    # If a change starts from files that are staged and not committed, the base is the hash of those files. In a clone
    # without the full history, git may not find the commit where the branch of the change left main. In both cases,
    # `merge-base` prints nothing.
    start = git(clone, "merge-base", MAIN, base) or git(clone, "merge-base", MAIN, "HEAD")
    return git(clone, "show", f"{start or MAIN}:{CHECKS}")


def advice_about_checks(clone, base, tree):
    """Returns what to do before the review. If the checks passed, returns an empty text."""
    script = script_of_main(clone, base)
    if HAS_PASSED not in script:
        return ""

    command = ["sh", "-c", script, CHECKS, HAS_PASSED, tree]
    # The program runs only a script that a person has merged into main. An agent could have edited any other copy.
    result = subprocess.run(command, cwd=clone, capture_output=True, text=True, timeout=10, check=False)
    if result.returncode not in (0, 1):
        raise RuntimeError(f"{CHECKS} {HAS_PASSED} broke: {result.stdout}{result.stderr}")

    return f"In {clone}:\n{result.stdout.strip()}" if result.returncode else ""


def check_reviewer(brief, folder):
    if not brief.is_file():
        raise Refused(f"The brief {brief} does not exist. Write it with scripts/write-review-brief.py.")

    diff = DIFF.search(brief.read_text(encoding="utf-8"))
    if not diff:
        return

    found = find_changes(diff["base"], diff["change"], folder)
    if not found:
        raise Refused(
            f"No clone here holds the change {diff['change']} and the commit {diff['base']} that it starts from. Go to the"
            " folder of your clone, and try again."
        )

    advice = [advice_about_checks(clone, diff["base"], tree) for clone, tree in found if knows_main(clone)]
    if not advice:
        raise RuntimeError(
            f"Your clone with the change {diff['change']} has no main branch of `origin`. Run git fetch in that clone."
        )

    if all(advice):
        raise Refused(f"{advice[0]}\nThen write the brief again.")


def check(event):
    call = event["tool_input"]
    if event["tool_name"] == long_threads.MESSAGE_THREAD:
        if problem := long_threads.check(event):
            raise Refused(problem)
        return

    if event["tool_name"] == START_THREAD:
        if settings.DECIDE:
            check_new_thread(call)
        return

    if not settings.CHECK_REVIEWERS:
        return

    message = REVIEWER_MESSAGE.fullmatch(call.get("prompt", "").strip())
    if message:
        check_reviewer(Path(message["brief"]), event["cwd"])
        return

    if call.get("subagent_type") == "reviewer":
        raise Refused(
            "Send a reviewer only the line that scripts/write-review-brief.py prints. To see how to write a brief,"
            " run:\npython3 scripts/write-review-brief.py --help"
        )


def answer(**fields):
    print(json.dumps({"hookSpecificOutput": {"hookEventName": "PreToolUse", **fields}}))


def main():
    try:
        if settings.in_project():
            event = json.load(sys.stdin)
            check(event)
            # This check comes last. If another rule already refuses the call, the thread does not have to set timers.
            if event["tool_name"] not in NO_AGENT and (message := usage_limit.check(event)):
                answer(additionalContext=message)
    except (Refused, usage_limit.MustWait) as refusal:
        answer(permissionDecision="deny", permissionDecisionReason=f"Refused by dispatch-r-rules. {refusal}")
    # The program catches every error, because a mistake in this program must never stop a call.
    except Exception:  # noqa: BLE001
        answer(
            additionalContext="The dispatch-r-rules plugin broke, and nobody checked this call. Tell the coordinator, and"
            f" send this text too:\n{traceback.format_exc()}"
        )


if __name__ == "__main__":
    main()
