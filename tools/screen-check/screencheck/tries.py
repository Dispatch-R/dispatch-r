"""A pretend phone for try_jobs.py. The tester gets pictures of the screen, and can only tap, scroll, and type.

The phone writes what happens to a file. try_jobs.py takes the counts from that file. It never asks the tester for them.
"""

import json
import math
import random
import re
from itertools import pairwise

from .phone import PHONE, TYPING_MS, is_done, settle

ACTIONS = 20  # If a tester uses this many actions, the phone switches off, and the job counts as not finished.
SLIP_EVERY = 3  # Every third tap lands beside the point that the tester chose.
SLIP = 24  # Such a tap lands this many pixels beside the point. On a phone, 24 px is about 4 mm.
SCROLL = {"down": 500, "up": -500}  # A swipe moves the page by this many pixels, a little more than half the screen.
SAME_PLACE = 24  # If two taps are at most this many pixels apart, they count as taps on the same place.
FREE = {"look", "finish", "give_up"}  # These three do not use up an action.
NOT_ENDED = "not ended"
PHONE_IS_OFF = "The phone is off. You are done."
KEYBOARD_IS_CLOSED = "The keyboard is not open. Tap a text box first."
KEYBOARD_IS_OPEN = "() => document.activeElement.matches('input:not([type=radio], [type=checkbox]), textarea')"

# Returns the ID of the control at a point. If the control has no ID, returns its words. If there is no control,
# returns null.
CONTROL_AT = """([x, y]) => {
    const there = document.elementFromPoint(x, y);
    const control = there?.closest('label')?.control || there?.closest('[data-control], a[href], button, input');
    return control ? control.dataset.control || control.innerText.trim() || control.tagName : null;
}"""

# Lists the buttons and fields that a person can see. Each line has the type, the words, the state, and the point to tap.
CONTROLS = r"""() => [...document.querySelectorAll('a[href], button, input, select, textarea, summary')].flatMap((e) => {
    const whole = (e.type === 'radio' || e.type === 'checkbox') && e.labels?.[0] || e; // a tap on the words counts too
    const box = whole.getBoundingClientRect();
    const middle = [box.x + box.width / 2, box.y + box.height / 2].map(Math.round);
    if (!whole.contains(document.elementFromPoint(...middle))) return []; // hidden, covered, or not on the screen
    const words = e.ariaLabel || e.labels?.[0]?.innerText || e.innerText || e.placeholder || '';
    const type = { A: 'link', INPUT: e.type, SELECT: 'list', TEXTAREA: 'field' }[e.tagName] || 'button';
    const chosen = e.checked || e.ariaChecked === 'true' || e.ariaPressed === 'true';
    const typed = !['radio', 'checkbox'].includes(e.type) && e.value;
    const state = [e.disabled && 'off', chosen && 'chosen', typed].filter(Boolean).join(', ');
    return [`${type} "${words.replace(/\s+/g, ' ').trim()}"${state && ` (${state})`} at ${middle.join(' ')}`];
})"""


class Phone:
    """A phone that one tester uses for one job."""

    def __init__(self, page, job, log, *, pictures_only=False):
        self.page, self.job, self.log, self.pictures_only = page, job, log, pictures_only
        self.random = random.Random(log.stem)  # noqa: S311 - the same phone slips in the same way each time
        self.events, self.taps, self.reached = [], 0, False
        self.ended, self.answer, self.finished = NOT_ENDED, "", False
        self.save()

    def do(self, action, *details, **rating):
        """Does one action for the tester. Returns a message for the tester and a picture of the screen."""
        if self.ended != NOT_ENDED:
            return PHONE_IS_OFF, None
        before = len(self.events)
        problem = getattr(self, action)(*details)
        if len(self.events) > before:
            self.events[before] |= rating
        settle(self.page)
        self.reached = self.reached or is_done(self.page, self.job)
        left = ACTIONS - self.used()
        if left <= 0 and self.ended == NOT_ENDED:
            self.ended = "out of actions"
        self.save()
        if self.ended != NOT_ENDED:
            return PHONE_IS_OFF, None

        shown = [] if self.pictures_only else ["Buttons and fields on the screen:", *self.page.evaluate(CONTROLS)]
        text = [problem, f"Your job: {self.job['job']}", *shown, f"Actions left: {left}"]
        return "\n".join(line for line in text if line), self.page.screenshot()

    def look(self):
        self.events.append({"action": "look"})

    def tap(self, x, y):
        """Taps a point. If the finger slips, the tap lands beside the point."""
        if not (0 <= x < PHONE["width"] and 0 <= y < PHONE["height"]):
            return "That point is not on the screen."
        self.taps += 1
        landed = self.slip(x, y) if self.taps % SLIP_EVERY == 0 else (x, y)
        aimed, hit = (self.page.evaluate(CONTROL_AT, point) for point in ((x, y), landed))
        self.events.append({"action": "tap", "at": (x, y), "aimed": aimed, "hit": hit})
        self.page.touchscreen.tap(*landed)
        return None

    def slip(self, x, y):
        """Returns a point on the screen that is a little beside the point that the tester chose."""
        across, down = self.random.choice([(SLIP, 0), (-SLIP, 0), (0, SLIP), (0, -SLIP)])
        return min(max(x + across, 0), PHONE["width"] - 1), min(max(y + down, 0), PHONE["height"] - 1)

    def scroll(self, way):
        self.events.append({"action": "scroll", "way": way})
        self.page.evaluate("(by) => scrollBy(0, by)", SCROLL[way])

    def type(self, words):
        self.events.append({"action": "type", "words": words})
        if not self.page.evaluate(KEYBOARD_IS_OPEN):
            return KEYBOARD_IS_CLOSED
        self.page.keyboard.type(words)
        self.page.wait_for_timeout(TYPING_MS)
        return None

    def erase(self):
        self.events.append({"action": "erase"})
        if not self.page.evaluate(KEYBOARD_IS_OPEN):
            return KEYBOARD_IS_CLOSED
        self.page.keyboard.press("ControlOrMeta+a")
        self.page.keyboard.press("Backspace")
        self.page.wait_for_timeout(TYPING_MS)
        return None

    def finish(self, answer):
        self.events.append({"action": "finish"})
        self.ended, self.answer, self.finished = "finish", answer, self.is_right(answer)

    def give_up(self):
        self.events.append({"action": "give_up"})
        self.ended = "gave up"

    def is_right(self, answer):
        """Returns `True` if the page showed the result of the job and the answer is right."""
        if "answer" not in self.job:
            return is_done(self.page, self.job)
        said = " ".join(re.findall(r"\w+", answer.lower()))
        return self.reached and all(re.search(rf"\b{re.escape(part.lower())}\b", said) for part in self.job["answer"])

    def used(self):
        return sum(event["action"] not in FREE for event in self.events)

    def save(self):
        """Writes the file after every action. If a tester stops in the middle, the file still has the counts."""
        run = {
            "job": self.job["id"],
            "pictures_only": self.pictures_only,
            "ended": self.ended,
            "answer": self.answer,
            "finished": self.finished,
            **self.counts(),
            "events": self.events,
        }
        self.log.write_text(json.dumps(run, indent=1) + "\n", encoding="utf-8")

    def counts(self):
        taps = [event for event in self.events if event["action"] == "tap"]
        right = {step.get("tap") or step["in"] for step in self.job["steps"]} | set(self.job.get("also", []))
        return {
            "steps": self.used(),
            "shortest": sum(2 if "type" in step else 1 for step in self.job["steps"]),  # a tap opens the keyboard
            "wrong_turns": sum(tap["aimed"] not in right for tap in taps),
            "missed": sum(tap["aimed"] is not None and tap["hit"] != tap["aimed"] for tap in taps),
            "repeated": sum(
                one["action"] == two["action"] == "tap" and math.dist(one["at"], two["at"]) <= SAME_PLACE
                for one, two in pairwise(self.events)
            ),
        }
