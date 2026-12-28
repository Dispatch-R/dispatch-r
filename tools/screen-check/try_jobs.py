#!/usr/bin/env python3
"""Try jobs: gives a pretend phone and a job from jobs.json to testers, and counts what happens.

    python tools/screen-check/try_jobs.py start
    python tools/screen-check/try_jobs.py phone
    python tools/screen-check/try_jobs.py report

Each tester is an LLM agent. `start` makes a folder for a new round. An LLM tool starts `phone` for each tester. `phone`
offers the tester a phone that shows Dispatch-R with a made-up railroad. The tester can tap, scroll, and type. Some taps
land beside the point that the tester chose, because a real finger misses too. `report` prints how many testers finished
each job, their steps, their wrong turns, and their missed taps.

`phone` uses the Model Context Protocol (https://modelcontextprotocol.io/), because many LLM tools can start a program
that speaks it. Nobody has to run this program to contribute to Dispatch-R. grade.py does not need a tester.
"""

import argparse
import json
import sys
import threading
import traceback
from collections import defaultdict
from concurrent.futures import Future
from contextlib import contextmanager
from datetime import datetime
from pathlib import Path
from queue import SimpleQueue
from statistics import mean, median
from typing import Annotated, Literal, NamedTuple

try:
    from mcp.server.mcpserver import Image, MCPServer
    from playwright.sync_api import sync_playwright
    from pydantic import Field
    from screencheck import phone, railroad, rubric
    from screencheck.output import complain, say
    from screencheck.tries import Phone
except ImportError as error:
    sys.stderr.write(
        f"try_jobs.py could not start ({error}): pip install -r tools/screen-check/testers-requirements.txt\n"
    )
    sys.exit(2)

COULD_NOT_RUN = 2
ROUNDS = railroad.TOP / "target" / "try-jobs"
INSTRUCTIONS = railroad.TOP / ".agents" / "agents" / "phone-tester.md"
# This many testers try each job in a round. The last of them gets only pictures, without the list of buttons.
TESTERS = 4
BROKEN = "broken"

X = Annotated[int, Field(description=f"How far from the left, from 0 to {phone.PHONE['width'] - 1}")]
Y = Annotated[int, Field(description=f"How far from the top, from 0 to {phone.PHONE['height'] - 1}")]
Confusing = Annotated[
    int, Field(ge=1, le=5, description="How confusing the screen is, from 1 (clear) to 5 (I am lost)")
]
Why = Annotated[str, Field(description="Why you chose that number")]


class CannotTry(Exception):
    """The round cannot give the tester a phone."""


def newest_round():
    rounds = sorted(folder for folder in ROUNDS.glob("*") if folder.is_dir())
    if not rounds:
        raise CannotTry("No round has started. Run: python tools/screen-check/try_jobs.py start")
    return rounds[-1]


def take_place(folder, jobs):
    """Takes the next free place in a round. Returns the file for the counts and the job. The third value is
    `True` if the tester gets only pictures.
    """
    for number in range(len(jobs) * TESTERS):
        log, job = folder / f"phone-{number + 1:02}.json", jobs[number % len(jobs)]
        pictures_only = number >= len(jobs) * (TESTERS - 1)
        try:
            # If several testers start at the same moment, only one of them can make the file.
            with log.open("x", encoding="utf-8") as file:
                json.dump({"job": job["id"], "pictures_only": pictures_only, "ended": BROKEN}, file)
        except FileExistsError:
            continue
        return log, job, pictures_only

    raise CannotTry("Every place in this round is taken. Start a new round.")


@contextmanager
def new_phone():
    """Opens the web page of a made-up railroad on a phone, for one tester."""
    folder, jobs = newest_round(), rubric.read(rubric.JOBS)
    with railroad.made_up_railroad(jobs["railroad"]) as address, sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        with phone.phone(browser) as context:
            log, job, pictures_only = take_place(folder, jobs["jobs"])
            one = Phone(phone.open_page(context, address, job), job, log, pictures_only=pictures_only)
            try:
                yield one
            except Exception:
                one.ended = BROKEN
                one.save()
                raise
        browser.close()


class Request(NamedTuple):
    """Holds one call of a tool by the tester. `done` gets the text and the picture that the tester gets back."""

    done: Future
    action: str
    details: tuple
    rating: dict


def answer_tester(requests):
    """Hands out one phone at the first request, and does every request on it. `None` in the queue ends the work."""
    request = requests.get()
    if request is None:
        return
    try:
        with new_phone() as one:
            greeting = INSTRUCTIONS.read_text(encoding="utf-8") + "\n"
            while request is not None:
                text, picture = one.do(request.action, *request.details, **request.rating)
                request.done.set_result((greeting + text, picture))
                greeting = ""
                request = requests.get()
    except Exception as error:  # noqa: BLE001 - the tester reports every error, also a mistake in this program
        traceback.print_exc()

        while request is not None:
            request.done.set_result((f"The phone does not work. Stop here, and report this: {error}", None))
            request = requests.get()


def phone_tools(requests):
    """Returns the tool server that a tester uses. It has one tool for each thing that a person can do with the phone."""
    server = MCPServer("phone")

    def ask(action, *details, **rating):
        request = Request(Future(), action, details, rating)
        requests.put(request)
        text, picture = request.done.result()
        return [text] if picture is None else [text, Image(data=picture, format="png")]

    @server.tool(structured_output=False)
    def look():
        """Shows the screen of the phone and your job. Call this first."""
        return ask("look")

    @server.tool(structured_output=False)
    def tap(x: X, y: Y, confusing: Confusing, why: Why):
        """Taps a point on the screen."""
        return ask("tap", x, y, confusing=confusing, why=why)

    @server.tool(structured_output=False)
    def scroll(way: Literal["down", "up"], confusing: Confusing, why: Why):
        """Scrolls the screen."""
        return ask("scroll", way, confusing=confusing, why=why)

    @server.tool(name="type", structured_output=False)
    def type_words(words: str, confusing: Confusing, why: Why):
        """Types words. Tap a text box first."""
        return ask("type", words, confusing=confusing, why=why)

    @server.tool(structured_output=False)
    def erase(confusing: Confusing, why: Why):
        """Empties the text box that you tapped."""
        return ask("erase", confusing=confusing, why=why)

    @server.tool(structured_output=False)
    def finish(answer: str, confusing: Confusing, why: Why):
        """Ends the job. If the job asks for no answer, leave the answer empty."""
        return ask("finish", answer, confusing=confusing, why=why)

    @server.tool(structured_output=False)
    def give_up(confusing: Confusing, why: Why):
        """Ends the job without an answer."""
        return ask("give_up", confusing=confusing, why=why)

    return server


def offer_phone():
    """Speaks to the LLM tool until it closes the connection."""
    requests = SimpleQueue()

    def speak():
        try:
            phone_tools(requests).run()
        finally:
            requests.put(None)

    # The phone runs in the main thread, because `kill` interrupts only the main thread. In another thread, the
    # railroad would keep running.
    threading.Thread(target=speak, daemon=True).start()
    answer_tester(requests)


def start_round():
    """Makes the folder for a new round."""
    if not railroad.SERVER.exists():
        raise CannotTry(f"{railroad.SERVER} is missing. Build it as docs/install.md describes.")
    folder = ROUNDS / datetime.now().astimezone().strftime("%Y-%m-%d-%H%M%S")
    try:
        folder.mkdir(parents=True)
    except FileExistsError as error:
        raise CannotTry(f"{folder} exists already. A new round can start one second later.") from error
    places = len(rubric.read(rubric.JOBS)["jobs"]) * TESTERS
    say(f"{folder} has places for {places} testers. Start each tester with only the tools of the phone.")


def report(folder):
    """Prints the counts for each job. The testers who saw only pictures get lines of their own."""
    if not folder.is_dir():
        raise CannotTry(f"{folder} does not exist")
    runs = defaultdict(list)
    for path in sorted(folder.glob("phone-*.json")):
        try:
            run = json.loads(path.read_text(encoding="utf-8"))
        except ValueError as error:
            raise CannotTry(f"{path} is not complete. Print the report again after the tester has finished.") from error
        runs[run["job"], run["pictures_only"]].append(run)

    if not runs:
        say(f"{folder}: no tester has started")
    for (job, pictures_only), tries in sorted(runs.items()):
        say(job + (" (pictures only)" if pictures_only else ""))
        report_job(tries)


def report_job(tries):
    """Prints what happened to the testers of one job. A phone that broke is left out of the other counts."""
    worked = [run for run in tries if run["ended"] != BROKEN]
    if len(worked) < len(tries):
        say(f"    phones that broke: {len(tries) - len(worked)}")
    if not worked:
        return
    finished = [run for run in worked if run["finished"]]
    say(f"    {len(finished)} of {len(worked)} testers finished")
    if finished:
        say(f"    {median(run['steps'] for run in finished):g} steps (shortest way: {worked[0]['shortest']})")
    wrong, missed, repeated = (sum(run[count] for run in worked) for count in ("wrong_turns", "missed", "repeated"))
    say(f"    {wrong} wrong turns, {missed} missed taps, {repeated} taps on the same place again")
    ratings = [event for run in worked for event in run["events"] if "confusing" in event]
    if ratings:
        worst = max(ratings, key=lambda event: event["confusing"])
        average = mean(event["confusing"] for event in ratings)
        say(f"    how confusing, from 1 (clear) to 5 (lost): {average:.1f} on average")
        say(f"    the most confusing screen: {worst['confusing']}, {worst['why']}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("command", choices=["start", "phone", "report"])
    ap.add_argument(
        "folder", type=Path, nargs="?", help="the folder of the round to report. The default is the newest round"
    )
    options = ap.parse_args()
    try:
        if options.command == "start":
            start_round()
        elif options.command == "phone":
            offer_phone()
        else:
            report(options.folder or newest_round())
    except CannotTry as error:
        complain(str(error))
        return COULD_NOT_RUN
    return 0


if __name__ == "__main__":
    sys.exit(main())
