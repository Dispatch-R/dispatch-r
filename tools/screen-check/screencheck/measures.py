"""Measures the web page for grade.py.

Each measure returns a value and the place of that value on the page. A question in rubric.json names its measure.
"""

import re
from contextlib import contextmanager
from functools import cached_property
from typing import NamedTuple

from .axe import contrasts
from .phone import CannotDoStep, do_step, is_done, open_page, phone, shorter_side
from .railroad import TOP, CannotGrade
from .session import js

THEMES = ("light", "dark", "contrast")
SMALL_TAP = 58  # about 9 mm on a phone. We chose this limit. The README gives the reason.
INSTALL_GUIDE = TOP / "docs" / "install.md"
ALSO_NEEDED = "To run the program directly, you also need:"  # the list after this line in the install guide


class Measured(NamedTuple):
    """A value and the place where the program found it."""

    value: object
    where: str = ""


CONTROLS = "() => [...document.querySelectorAll('[data-control]')].map((e) => e.dataset.control)"


class App:
    """The running web page. Holds the screens and jobs to measure."""

    def __init__(self, browser, address, rubric, jobs):
        self.browser, self.address = browser, address
        self.screens, self.jobs = rubric["screens"], jobs
        self.not_reached = {}  # the name of each screen that did not open, and why
        self.selectors = {question["on_page"] for question in rubric["questions"] if "on_page" in question}

    @contextmanager
    def screen(self, screen, theme="light"):
        """Opens one screen on a pretend phone."""
        with phone(self.browser, theme) as context:
            page = open_page(context, self.address, screen)
            for step in screen["steps"]:
                do_step(page, step)
            yield page

    @cached_property
    def seen(self):
        """Reads each screen once. Keeps what `read` returned under the name of the screen."""
        return {name: self.read(page) for name, page in self.each_screen()}

    def each_screen(self, theme="light"):
        """Opens each screen in turn. If a screen opens, yields the name of the screen and the page."""
        for screen in self.screens:
            try:
                with self.screen(screen, theme) as page:
                    yield screen["name"], page
            except CannotDoStep as error:
                self.not_reached[screen["name"]] = str(error)

    def read(self, page):
        """Reads everything that the measures need from one screen."""
        return {
            "controls": page.evaluate(CONTROLS),
            "taps": js(page, "tapSizes()"),
            "texts": js(page, "textSizes()"),
            "words": js(page, "wordsBeforeScrolling()"),
            "matches": {selector: page.locator(selector).count() > 0 for selector in self.selectors},
        }

    @cached_property
    def runs(self):
        """Runs the steps of every job. Keeps what `do_job` returned under the ID of the job."""
        return {job["id"]: do_job(self, job) for job in self.jobs}

    def has(self, selector):
        """True if any screen has something that matches the selector."""
        return any(screen["matches"][selector] for screen in self.seen.values())

    def missing(self):
        """Names the screens that did not open."""
        return "did not open: " + ", ".join(sorted(self.not_reached))

    def controls(self):
        """Returns the IDs of all the controls on the screens."""
        return {name for screen in self.seen.values() for name in screen["controls"]}


def smallest(found):
    """Returns the Measured that has the smallest value."""
    return min(found, key=lambda one: one.value)


def smallest_button(app):
    return smallest(
        Measured(round(min(box["width"], box["height"])), f"{box['id']} on {name}")
        for name, screen in app.seen.items()
        for box in screen["taps"]
    )


def smallest_text(app):
    return smallest(
        Measured(text["size"], f'"{text["text"]}" on {name}')
        for name, screen in app.seen.items()
        for text in screen["texts"]
    )


def usual_text(app):
    """Finds the text size in the middle: half of all characters are this size or smaller."""
    texts = sorted((t["size"], t["characters"]) for screen in app.seen.values() for t in screen["texts"])
    half = sum(characters for _, characters in texts) / 2
    for size, characters in texts:
        half -= characters
        if half <= 0:
            return Measured(size)
    raise ValueError("the page shows no text")


def lowest_contrast(app):
    return smallest(
        Measured(contrast, f"{selector} on {name}, {theme} theme")
        for theme in THEMES
        for name, page in app.each_screen(theme)
        for contrast, selector in contrasts(page)
    )


def most_words(app):
    found = [Measured(screen["words"], name) for name, screen in app.seen.items()]
    return max(found, key=lambda one: one.value)


def do_job(app, job):
    """Runs the steps of a job. If the job fails, returns `None`.

    Otherwise, returns the length of the shorter side of each control in the steps.
    """
    with phone(app.browser) as context:
        page = open_page(context, app.address, job)
        sides = []
        for step in job["steps"]:
            try:
                sides.append(shorter_side(page, step))
                do_step(page, step)
            except CannotDoStep:
                return None

        return sides if is_done(page, job) else None


def jobs_by_taps(app):
    failed = [name for name, sides in app.runs.items() if sides is None]
    return Measured(len(app.jobs) - len(failed), "failed: " + ", ".join(failed) if failed else "")


def small_taps(app):
    failed = [name for name, sides in app.runs.items() if sides is None]
    if failed:
        return Measured(None, "failed: " + ", ".join(failed))
    sides = [side for sides in app.runs.values() for side in sides]
    return Measured(sum(side < SMALL_TAP for side in sides), f"of {len(sides)} taps")


def steps(app, name):
    job = next(job for job in app.jobs if job["id"] == name)
    sides = app.runs[name]
    if sides is None:
        return Measured(None, "the job cannot be done")
    return Measured(len(sides), " > ".join(step.get("tap") or f"type in {step['in']}" for step in job["steps"]))


def offers_try_again(app):
    """If the list does not load, a person needs a button to try again. Checks that this button shows without scrolling."""
    screen = next(screen for screen in app.screens if "no_list_until" in screen)
    try:
        with app.screen(screen) as page:
            button = page.locator(f'[data-control="{screen["no_list_until"]}"]')
            box = button.bounding_box() if button.count() else None
            return Measured(bool(box) and box["y"] + box["height"] <= page.viewport_size["height"])
    except CannotDoStep as error:
        return Measured(None, str(error))


def guide_section(title):
    """Returns one section of the install guide."""
    guide = INSTALL_GUIDE.read_text(encoding="utf-8")
    found = re.search(rf"^## {title}$(.*?)(?=^## |\Z)", guide, re.MULTILINE | re.DOTALL)
    if not found:
        raise CannotGrade(f"docs/install.md has no section {title!r}. Correct the measures in measures.py.")
    return found[1]


def commands_to_start(_app):
    text = guide_section("Build the program") + guide_section("Start the server")
    blocks = re.findall(r"^```sh\n(.*?)^```", text, re.MULTILINE | re.DOTALL)
    return Measured(sum(len(block.splitlines()) for block in blocks), "docs/install.md, without a container")


def other_software(_app):
    _, found, listed = guide_section("What you need").partition(ALSO_NEEDED)
    if not found:
        raise CannotGrade(f"docs/install.md has no line {ALSO_NEEDED!r}. Correct the measures in measures.py.")
    return Measured(len(re.findall(r"^- ", listed, re.MULTILINE)), "docs/install.md, without a container")


ON_EVERY_SCREEN = {"smallest_button", "smallest_text", "usual_text", "lowest_contrast", "most_words"}
MEASURES = {
    one.__name__: one
    for one in (
        smallest_button,
        smallest_text,
        usual_text,
        lowest_contrast,
        most_words,
        jobs_by_taps,
        small_taps,
        offers_try_again,
        commands_to_start,
        other_software,
    )
}


def measure(app, name):
    """Runs a measure by its name in rubric.json. `steps:<job>` counts the steps of a job."""
    base, _, job = name.partition(":")
    if base == "steps":
        return steps(app, job)
    measured = MEASURES[base](app)
    # If a screen is missing, the other screens could make the program look better than it is.
    if base in ON_EVERY_SCREEN and app.not_reached:
        return Measured(None, app.missing())
    return measured
