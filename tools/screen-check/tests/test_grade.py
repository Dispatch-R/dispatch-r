"""Tests of grade.py, which answers questions about Dispatch-R.

The tests open a small made-up page. Most of them measure the page as it is. Then they measure a copy
with one thing spoiled. The tests do not start Dispatch-R's server.
"""

import io
import json
import os
import socket
import subprocess
import sys
import tempfile
import unittest
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import grade
from run_tool import BROWSER
from screencheck import axe, measures, railroad, rubric
from screencheck.checklist import CHECKS
from screencheck.server import Server

TOOL = Path(__file__).resolve().parent.parent
STOP_SECONDS = 20

# The first screen has 9 words. The page asks the server for the list, as Dispatch-R's page does.
PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Cars</title>
<meta name="viewport" content="width=device-width, initial-scale=1"><style>
  body { margin: 20px; background: #fff; color: #000; font: 18px sans-serif }
  button, input { display: block; width: 200px; height: 60px; margin: 20px 0; font: inherit }
  button { border: 2px solid #000; background: #fff; color: #000 }
</style></head><body><main>
  <h1 style="font-size: 30px">Cars</h1>
  <p id="intro">This list has all your cars.</p>
  <button data-control="open">Open list</button>
  <div id="list" hidden><input data-control="find" aria-label="Find"></div>
  <p id="result"></p>
</main><script>
  const list = document.getElementById('list'), result = document.getElementById('result');
  const failed = '<button data-control="try-again">Try again</button>';
  const load = () => fetch('/api/v0/equipment/items')
    .then(() => { list.hidden = false; result.textContent = ''; }, () => { result.innerHTML = failed; });
  document.querySelector('[data-control=open]').onclick = load;
  result.onclick = load;
  document.querySelector('input').oninput = (e) => {
    result.textContent = e.target.value === '5145' ? 'BVN 5145' : 'Nothing matches';
  };
</script></body></html>"""
OPEN_BUTTON = '<button data-control="open">Open list</button>'
INTRO = '<p id="intro">This list has all your cars.</p>'

WORDLESS = '><svg width="9" height="9"></svg></button>'

FIND = {
    "id": "find",
    "steps": [{"tap": "open"}, {"type": "5145", "in": "find"}],
    "done": {"shows": "BVN 5145"},
}
RETRY = {
    "id": "retry",
    "no_list_until": "try-again",
    "steps": [{"tap": "open"}, {"tap": "try-again"}, {"type": "5145", "in": "find"}],
    "done": {"shows": "BVN 5145"},
}
RUBRIC = {
    "known_controls": ["open", "find", "try-again"],
    "screens": [
        {"name": "Start", "steps": []},
        {"name": "No list", "no_list_until": "try-again", "steps": [{"tap": "open"}]},
    ],
    "questions": [
        {
            "id": "button",
            "group": "Buttons",
            "question": "How small is it?",
            "measure": "smallest_button",
            "unit": "px",
            "at_least": 44,
        },
        {
            "id": "wordless",
            "group": "Buttons",
            "question": "How many have no words?",
            "checks": ["icon-only"],
            "at_most": 0,
        },
        {"id": "help", "group": "Help", "question": "Is there help?", "on_page": "[data-control=help]"},
    ],
}
GUIDE = """# Install

## What you need

- A computer

To run the program directly, you also need:

- Rust
- Node

## Build the program

```sh
one
two
```

## Start the server

```sh
three
```
"""

# A server that answers every request. It reads its port from the settings, as Dispatch-R's server does.
FAKE_SERVER = """#!{python}
import http.server, pathlib, re, sys
class Answer(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
settings = pathlib.Path(sys.argv[1], "install.toml").read_text()
port = int(re.search(r"port = ([0-9]+)", settings)[1])
http.server.HTTPServer(("127.0.0.1", port), Answer).serve_forever()
"""
# Starts the made-up railroad, prints the address, and waits to be stopped.
KEEP_RUNNING = """
import sys, time, pathlib
sys.path.insert(0, {tool!r})
from screencheck import railroad
railroad.SERVER = pathlib.Path({server!r})
with railroad.made_up_railroad("mega.jmri") as address:
    print(address, flush=True)
    time.sleep(60)
"""


@contextmanager
def served(html):
    """Serves a page. Gives its address."""
    with tempfile.TemporaryDirectory() as folder:
        file = Path(folder) / "page.html"
        file.write_text(html, encoding="utf-8")
        server = Server()
        try:
            yield server.add(file)
        finally:
            server.close()


def spoiled(old, new):
    """The made-up page with one thing changed."""
    if old not in PAGE:
        raise AssertionError(f"the page does not have {old!r}")
    return PAGE.replace(old, new)


@unittest.skipUnless(BROWSER == "chromium", "grade.py always opens Chromium")
class PageMeasures(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.playwright = sync_playwright().start()
        cls.addClassCleanup(cls.playwright.stop)
        cls.browser = cls.playwright.chromium.launch()
        cls.addClassCleanup(cls.browser.close)

    def measured(self, name, html=PAGE, jobs=(FIND, RETRY)):
        """Runs one measure on a page."""
        with served(html) as address:
            return measures.measure(measures.App(self.browser, address, RUBRIC, jobs), name)

    def test_smallest_button_is_the_shorter_side_of_the_smallest_button(self):
        self.assertEqual(self.measured("smallest_button").value, 60)
        tiny = spoiled(OPEN_BUTTON, OPEN_BUTTON.replace(">", ' style="width: 20px">', 1))
        self.assertEqual(self.measured("smallest_button", tiny), (20, "open on Start"))

    def test_a_link_inside_a_sentence_does_not_count_as_a_button(self):
        with_link = spoiled(INTRO, '<p>Read <a href="#help" data-control="help">the help</a> first.</p>')
        self.assertEqual(self.measured("smallest_button", with_link).value, 60)

    def test_smallest_text_finds_one_small_line(self):
        self.assertEqual(self.measured("smallest_text").value, 18)
        faint = spoiled(INTRO, INTRO + '<p style="font-size: 9px">Tiny</p>')
        self.assertEqual(self.measured("smallest_text", faint), (9, '"Tiny" on Start'))

    def test_usual_text_is_the_size_of_most_characters(self):
        self.assertEqual(self.measured("usual_text").value, 18)
        mostly_large = spoiled(INTRO, f'<p style="font-size: 24px">{"Many large words. " * 20}</p>')
        self.assertEqual(self.measured("usual_text", mostly_large).value, 24)

    def test_lowest_contrast_agrees_with_the_formula_in_wcag(self):
        # By the formula in WCAG 2.2, #000 on white has a contrast of 21 to 1, and #767676 on white has 4.54 to 1.
        self.assertEqual(self.measured("lowest_contrast").value, 21)
        gray = spoiled(INTRO, INTRO.replace(">", ' style="color: #767676">', 1))
        self.assertAlmostEqual(self.measured("lowest_contrast", gray).value, 4.54, places=2)

    def test_most_words_counts_only_what_shows_before_scrolling(self):
        # The start has 9 words. If the list does not load, "Try again" adds 2 more.
        self.assertEqual(self.measured("most_words"), (11, "No list"))
        below = spoiled(INTRO, INTRO + '<p style="position: absolute; top: 2000px">Far below the screen</p>')
        self.assertEqual(self.measured("most_words", below).value, 11)

    def test_a_job_counts_its_steps(self):
        self.assertEqual(self.measured("steps:find"), (2, "open > type in find"))
        self.assertEqual(self.measured("steps:retry").value, 3)
        self.assertEqual(self.measured("jobs_by_taps"), (2, ""))

    def test_a_tap_on_a_link_inside_a_sentence_counts_as_a_step(self):
        link = '<p>To see it, <a href="#list" data-control="open">open the list</a> now.</p>'
        self.assertEqual(self.measured("steps:find", spoiled(OPEN_BUTTON, link), [FIND]).value, 2)

    def test_a_job_fails_if_its_control_or_its_result_is_missing(self):
        no_field = spoiled('<input data-control="find" aria-label="Find">', "")
        wrong_result = spoiled("? 'BVN 5145'", "? 'Something else'")
        for html in (no_field, wrong_result):
            with self.subTest(html=html):
                self.assertEqual(self.measured("jobs_by_taps", html, [FIND]), (0, "failed: find"))
                self.assertIsNone(self.measured("steps:find", html, [FIND]).value)

    def test_the_real_job_needs_the_place_of_the_locomotive(self):
        find = next(job for job in rubric.read(rubric.JOBS)["jobs"] if job["id"] == "find-locomotive")
        page = """<!doctype html><html lang="en"><title>Shop</title><main><button data-control="card-shop">Shop</button>
            <input data-control="find"><table><tr><th>BVN 5145</th><td data-value="place">%s</td></tr></table></main>"""
        self.assertEqual(self.measured("jobs_by_taps", page % "Town 146, Yard 1", [find]).value, 1)
        self.assertEqual(self.measured("jobs_by_taps", page % "", [find]).value, 0)

    def test_a_job_fails_if_something_covers_its_control(self):
        cover = '<div style="position: fixed; inset: 0; background: #fff"></div>'
        covered = spoiled("</main>", cover + "</main>")
        self.assertEqual(self.measured("jobs_by_taps", covered, [FIND]).value, 0)

    def test_small_taps_counts_the_taps_on_small_buttons(self):
        self.assertEqual(self.measured("small_taps", jobs=[FIND]), (0, "of 2 taps"))
        small = spoiled(OPEN_BUTTON, OPEN_BUTTON.replace(">", ' style="height: 50px">', 1))
        self.assertEqual(self.measured("small_taps", small, [FIND]), (1, "of 2 taps"))
        no_field = spoiled('<input data-control="find" aria-label="Find">', "")
        self.assertEqual(self.measured("small_taps", no_field, [FIND]), (None, "failed: find"))

    def test_offers_try_again_needs_a_button_that_shows(self):
        self.assertIs(self.measured("offers_try_again").value, True)
        dead_end = spoiled('<button data-control="try-again">Try again</button>', "<p>Something went wrong</p>")
        self.assertIs(self.measured("offers_try_again", dead_end).value, False)
        too_low = spoiled(
            '<button data-control="try-again">', '<button data-control="try-again" style="margin: 900px 0">'
        )
        self.assertIs(self.measured("offers_try_again", too_low).value, False)

    def test_offers_try_again_says_why_the_screen_did_not_open(self):
        no_way_in = spoiled(OPEN_BUTTON, "<button>Open list</button>")
        self.assertEqual(self.measured("offers_try_again", no_way_in), (None, "nobody can tap open"))


@unittest.skipUnless(BROWSER == "chromium", "grade.py always opens Chromium")
class WholeGrade(unittest.TestCase):
    def grade(self, html, *options):
        """Grades a made-up page. Returns the exit status and what grade.py printed."""

        @contextmanager
        def page_instead_of_server(_railroad):
            with served(html) as address:
                yield address

        printed = io.StringIO()
        with tempfile.TemporaryDirectory() as folder:
            questions, jobs = Path(folder) / "rubric.json", Path(folder) / "jobs.json"
            questions.write_text(json.dumps(RUBRIC), encoding="utf-8")
            jobs.write_text(json.dumps({"railroad": "made up", "jobs": [FIND]}), encoding="utf-8")
            with (
                mock.patch.object(grade, "made_up_railroad", page_instead_of_server),
                mock.patch.object(rubric, "RUBRIC", questions),
                mock.patch.object(rubric, "JOBS", jobs),
                mock.patch.object(sys, "argv", ["grade.py", *options]),
                redirect_stdout(printed),
            ):
                return grade.main(), printed.getvalue()

    def test_a_good_page_and_a_bad_page_get_different_answers(self):
        with tempfile.TemporaryDirectory() as folder:
            last_week, this_week = f"{folder}/last.json", f"{folder}/this.json"
            status, good = self.grade(PAGE, "--save", last_week)
            self.assertEqual(status, 0)
            self.assertIn("meets the goal | 60 px | goal: at least 44", good)
            self.assertIn("  2 meets the goal\n", good)
            self.assertIn("  1 not built\n", good)
            self.assertNotIn("note:", good)

            wordless = f'<button data-control="new" style="width: 30px" {WORDLESS}'
            status, bad = self.grade(spoiled(INTRO, wordless), "--save", this_week, "--before", last_week)
            self.assertEqual(status, 0)
            self.assertIn("misses the goal | 30 px | goal: at least 44 | new on Start | worse", bad)
            self.assertIn("  2 misses the goal\n", bad)
            self.assertIn("does not list the control new", bad)
            saved = json.loads(Path(this_week).read_text(encoding="utf-8"))
            self.assertEqual({name: answer["value"] for name, answer in saved.items()}["button"], 30)

    def test_a_screen_that_does_not_open_never_looks_better(self):
        small = spoiled(OPEN_BUTTON, OPEN_BUTTON.replace(">", ' style="height: 50px">', 1))
        with tempfile.TemporaryDirectory() as folder:
            self.grade(small, "--save", f"{folder}/last.json")
            no_way_in = spoiled(OPEN_BUTTON, "<button>Open list</button>")
            _, printed = self.grade(no_way_in, "--before", f"{folder}/last.json")
        self.assertIn("COULD NOT MEASURE | did not open: No list", printed)
        self.assertNotIn("not built", printed)
        self.assertNotIn("better", printed)
        self.assertIn("The screen No list did not open, so its values are missing: nobody can tap open.", printed)

    def test_a_missing_file_or_folder_is_not_a_grade(self):
        for options in (("--before", "/no/such/file.json"), ("--save", "/no/such/folder/this.json")):
            complaint = io.StringIO()
            with self.subTest(options), redirect_stderr(complaint):
                self.assertEqual(self.grade(PAGE, *options)[0], 2)
                self.assertIn("/no/such/", complaint.getvalue())

    def test_a_missing_tool_is_not_a_grade(self):
        no_browser = mock.patch.dict(os.environ, {"PLAYWRIGHT_BROWSERS_PATH": "/no/such/browser"})
        no_axe = mock.patch.object(axe, "AXE_SCRIPT", Path("/no/such/axe"))
        for missing, words in ((no_browser, "/no/such/browser"), (no_axe, "axe-core is not installed")):
            complaint = io.StringIO()
            with self.subTest(words), missing, redirect_stderr(complaint):
                self.assertEqual(self.grade(PAGE)[0], 2)
                self.assertIn(words, complaint.getvalue())

    def test_a_missing_server_is_not_a_grade(self):
        complaint = io.StringIO()
        with (
            mock.patch.object(railroad, "SERVER", Path("/no/such/server")),
            mock.patch.object(sys, "argv", ["grade.py"]),
            redirect_stderr(complaint),
        ):
            self.assertEqual(grade.main(), 2)
        self.assertIn("/no/such/server is missing", complaint.getvalue())

    def test_a_problem_that_shows_only_in_one_width_or_theme_or_on_a_gradient_counts(self):
        def problems(html, check):
            with served(html) as address:
                question = {"checks": [check]}
                return rubric.count_problems(question, rubric.problems_found(address, [question])).value

        wide = spoiled(INTRO, '<p style="width: 340px">This line is wider than the narrowest phone.</p>')
        self.assertEqual(problems(PAGE, "sideways"), 0)
        self.assertEqual(problems(wide, "sideways"), 1)

        close = spoiled("</style>", "@media (prefers-color-scheme: dark) { button { width: 30px } }</style>")
        faint = spoiled("</style>", "p { background: linear-gradient(#fff, #eee); color: #aaa }</style>")
        self.assertEqual(problems(PAGE, "pixel-contrast"), 0)
        self.assertGreater(problems(faint, "pixel-contrast"), 0)

        self.assertEqual(problems(PAGE, "touch-target"), 0)
        self.assertEqual(problems(close, "touch-target"), 1)

    def test_a_problem_on_two_views_or_against_two_rules_counts_once(self):
        faint = f'<button data-control="one" {WORDLESS}<p style="color: #aaa">Faint</p>'
        links = '<a href="#cars">Cars</a> <a href="#trains">Trains</a>'
        questions = [
            {"checks": ["icon-only"]},
            {"checks": ["axe:color-contrast", "axe:color-contrast-enhanced"]},
        ]
        with served(spoiled(INTRO, faint + links)) as address:
            problems = rubric.problems_found(address, questions)
        self.assertGreater(len(next(iter(problems.views["icon-only"].values()))), 1)  # more than one view has it
        self.assertEqual([rubric.count_problems(question, problems).value for question in questions], [1, 1])

    def test_a_computer_with_one_processor_can_grade(self):
        with mock.patch.object(os, "cpu_count", return_value=1):
            self.assertEqual(self.grade(PAGE)[0], 0)


class Judging(unittest.TestCase):
    app = SimpleNamespace(jobs=[FIND, RETRY])

    def result(self, question, value):
        return rubric.judge(value, rubric.goal(question, self.app))

    def test_a_value_is_compared_with_the_goal(self):
        cases = (
            ({"at_least": 44}, 44, "meets the goal"),
            ({"at_least": 44}, 43, "misses the goal"),
            ({"at_most": 0}, 0, "meets the goal"),
            ({"at_most": 0}, 1, "misses the goal"),
            ({"at_least": "all"}, 2, "meets the goal"),
            ({"at_least": "all"}, 1, "misses the goal"),
            ({"at_least": True}, True, "meets the goal"),
            ({"at_least": True}, False, "misses the goal"),
            ({"at_least": True}, None, "COULD NOT MEASURE"),
            ({"better": "lower"}, None, "COULD NOT MEASURE"),
        )
        for question, value, expected in cases:
            with self.subTest(question=question, value=value):
                self.assertEqual(self.result(question, value), expected)

    def test_a_suggestion_never_makes_an_answer_miss(self):
        question = {"better": "higher", "suggested": 24, "unit": "px"}
        self.assertEqual(self.result(question, 14), "measured only")
        self.assertEqual(rubric.show_goal(question, self.app), "no goal, suggested: 24")

    def test_change_knows_which_direction_is_better(self):
        cases = (
            ({"at_least": 44}, 44, 50, "better"),
            ({"at_least": 44}, 50, 44, "worse"),
            ({"at_most": 0}, 2, 1, "better"),
            ({"better": "lower"}, 3, 4, "worse"),
            ({"better": "higher"}, 14, 16, "better"),
            ({"at_least": True}, True, False, "worse"),
            ({"better": "lower"}, 3, 3, ""),
            ({"better": "lower"}, None, 3, ""),
        )
        for question, before, now, expected in cases:
            with self.subTest(question=question, before=before, now=now):
                self.assertEqual(rubric.change(question, before, now), expected)

    def is_built(self, question, roadmap):
        """Asks if a part is built. The roadmap is made up, and the page has only a menu."""
        app = SimpleNamespace(has=lambda selector: selector == "nav")
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "ROADMAP.md"
            file.write_text(roadmap, encoding="utf-8")
            with mock.patch.object(rubric, "ROADMAP", file):
                return rubric.is_built(app, question)

    def test_the_roadmap_says_what_is_not_built(self):
        roadmap = "| Phone throttle | later |\n| Find screen | done |\n| Find box | next |\n"
        self.assertFalse(self.is_built({"waits_for": "Phone throttle"}, roadmap))
        self.assertFalse(self.is_built({"waits_for": "Find box"}, roadmap))
        self.assertTrue(self.is_built({"waits_for": "Find screen"}, roadmap))
        for unclear in ("Find", "Yard"):
            with self.subTest(unclear), self.assertRaises(railroad.CannotGrade):
                self.is_built({"waits_for": unclear}, roadmap)

    def test_the_page_says_what_is_not_built(self):
        self.assertTrue(self.is_built({"on_page": "nav"}, ""))
        self.assertFalse(self.is_built({"on_page": "[data-control=help]"}, ""))

    def test_a_built_part_without_a_measure_is_not_hidden(self):
        app = SimpleNamespace(has=lambda _: True)
        self.assertEqual(rubric.answer(app, {"on_page": "nav"}, {}).result, "NOT MEASURED YET")


class InstallGuide(unittest.TestCase):
    def measured(self, name, guide):
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "install.md"
            file.write_text(guide, encoding="utf-8")
            with mock.patch.object(measures, "INSTALL_GUIDE", file):
                return measures.measure(None, name).value

    def test_the_commands_and_the_other_programs_are_counted(self):
        self.assertEqual(self.measured("commands_to_start", GUIDE), 3)
        self.assertEqual(self.measured("other_software", GUIDE), 2)

    def test_a_guide_with_other_headings_is_not_counted_as_zero(self):
        with self.assertRaisesRegex(railroad.CannotGrade, "Build the program"):
            self.measured("commands_to_start", GUIDE.replace("## Build", "## Make"))
        with self.assertRaisesRegex(railroad.CannotGrade, "you also need"):
            self.measured("other_software", GUIDE.replace("you also need", "install"))


class RubricFiles(unittest.TestCase):
    """The rubric and the jobs name only things that exist."""

    def test_every_question_can_be_answered(self):
        questions, jobs = rubric.read(rubric.RUBRIC), rubric.read(rubric.JOBS)
        names = {*measures.MEASURES, *(f"steps:{job['id']}" for job in jobs["jobs"])}
        ids = [question["id"] for question in questions["questions"]]
        self.assertEqual(len(ids), len(set(ids)))
        for question in questions["questions"]:
            with self.subTest(question["id"]):
                self.assertTrue({"measure", "checks", "on_page", "waits_for"} & set(question))
                self.assertIn(question.get("measure", "smallest_button"), names)
                self.assertLessEqual({check.split(":")[0] for check in question.get("checks", [])}, set(CHECKS))
                if "waits_for" in question:
                    rubric.roadmap_status(question["waits_for"])

        steps = [step for one in questions["screens"] + jobs["jobs"] for step in one["steps"]]
        self.assertLessEqual({step.get("tap") or step["in"] for step in steps}, set(questions["known_controls"]))


@unittest.skipIf(sys.platform == "win32", "Windows cannot start the stand-in server, which is a script")
class MadeUpRailroad(unittest.TestCase):
    def test_the_server_gets_no_command_station(self):
        with tempfile.TemporaryDirectory() as folder:
            data = railroad.write_folders(Path(folder), "mega.jmri", 1)
            # A command station would be named in the layout's settings, layout.toml.
            self.assertEqual([file.name for file in data.iterdir()], ["install.toml"])

    def fake_server(self, text):
        """Writes a program that stands in for Dispatch-R's server. Returns its path."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        file = Path(folder.name) / "server"
        file.write_text(text, encoding="utf-8")
        file.chmod(0o755)
        return file

    def test_a_server_that_ends_at_once_is_reported(self):
        broken = self.fake_server("#!/bin/sh\necho 'port 80 is in use' >&2\nexit 1\n")
        with (
            mock.patch.object(railroad, "SERVER", broken),
            self.assertRaisesRegex(railroad.CannotGrade, "port 80 is in use"),
            railroad.made_up_railroad("mega.jmri"),
        ):
            pass

    def test_the_server_stops_if_someone_stops_the_program(self):
        server = self.fake_server(FAKE_SERVER.format(python=sys.executable))
        program = KEEP_RUNNING.format(tool=str(TOOL), server=str(server))
        with subprocess.Popen(  # noqa: S603 - runs the program above
            [sys.executable, "-c", program], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True
        ) as running:
            address = running.stdout.readline().strip()
            self.assertTrue(address.startswith("http://127.0.0.1:"))
            running.terminate()
            running.wait(STOP_SECONDS)

        with self.assertRaises(ConnectionRefusedError), socket.socket() as probe:
            probe.connect(("127.0.0.1", int(address.rstrip("/").rsplit(":", 1)[1])))


if __name__ == "__main__":
    unittest.main()
