"""Opens the web page on a pretend phone and taps through the steps of a job. grade.py and try_jobs.py use this file."""

from contextlib import contextmanager

from playwright.sync_api import TimeoutError as PlaywrightTimeout

from .railroad import LIST
from .session import CALL, SETTLE_MS, wait_for_text

PHONE = {"width": 390, "height": 844}
STEP_MS = 5000  # a person would give up on a button that cannot be tapped for this long
TYPING_MS = 400  # the page waits a moment after the last letter before it searches


@contextmanager
def phone(browser, theme="light"):
    """Opens a browser context that has the size and the touch screen of a phone."""
    contrast = theme == "contrast"
    context = browser.new_context(
        viewport=PHONE,
        has_touch=True,
        is_mobile=True,
        reduced_motion="reduce",
        color_scheme="light" if contrast else theme,
        contrast="more" if contrast else "no-preference",
    )
    try:
        yield context
    finally:
        context.close()


def hold_back_list(page, control):
    """Makes every request for the list fail until the program taps `control`."""
    allowed = []
    page.expose_function("allowList", lambda: allowed.append(True))
    page.add_init_script(
        "addEventListener('click', (e) => e.target.closest(`[data-control='" + control + "']`) && allowList(), true)"
    )
    page.route("**" + LIST, lambda route: route.continue_() if allowed else route.abort())


def open_page(context, address, setup):
    """Opens the page. `setup` is a screen from rubric.json or a job from jobs.json."""
    page = context.new_page()
    if "no_list_until" in setup:
        hold_back_list(page, setup["no_list_until"])
    page.goto(address)
    wait_for_text(page)
    settle(page)
    return page


def settle(page):
    """Waits until the page shows the result of the last step."""
    page.wait_for_timeout(SETTLE_MS)
    page.wait_for_function(f"() => !{CALL}.loading()")


def control(page, step):
    """Finds the visible control that a step names."""
    name = step.get("tap") or step["in"]
    return page.locator(f'[data-control="{name}"]').filter(visible=True).first


class CannotDoStep(Exception):
    """The control of a step is missing, hidden, or covered."""

    def __init__(self, step):
        super().__init__(f"nobody can tap {step.get('tap') or step['in']}")


def shorter_side(page, step):
    """Measures the box to tap for one step. Returns the length of its shorter side."""
    measure = f"(e) => {{ const box = {CALL}.tapBox(e); return Math.min(box.width, box.height); }}"
    try:
        return control(page, step).evaluate(measure, timeout=STEP_MS)
    except PlaywrightTimeout as error:
        raise CannotDoStep(step) from error


def do_step(page, step):
    """Taps the control of one step. If the step has text to type, types the text too."""
    try:
        control(page, step).tap(timeout=STEP_MS)
    except PlaywrightTimeout as error:
        raise CannotDoStep(step) from error
    if "type" in step:
        page.keyboard.type(step["type"])
        page.wait_for_timeout(TYPING_MS)
    settle(page)


def is_done(page, job):
    """True if the page shows what the job asks for."""
    done = job["done"]
    found = page.locator(done["selector"]) if "selector" in done else page.locator("main").get_by_text(done["shows"])
    return found.filter(visible=True).count() > 0
