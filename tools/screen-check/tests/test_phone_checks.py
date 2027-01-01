"""Fixture tests for the checks found on a phone. Each page breaks the rule, and a twin page keeps it.

    python -m unittest discover tools/screen-check/tests

They start a browser, so they need the tool's requirements installed.
"""

import http.server
import subprocess
import sys
import threading
import unittest
from http import HTTPStatus
from types import SimpleNamespace
from unittest import mock

from playwright.sync_api import Error as PlaywrightError
from playwright.sync_api import sync_playwright
from run_tool import BROWSER, CHECK, needs, of_check, run_pages, run_tool
from screencheck import jobs
from screencheck.checklist import CANNOT_RUN
from screencheck.long_language import PASSES
from screencheck.report import Report
from screencheck.session import Run, Target, js

HEAD = '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title><style>body {margin: 0; font: 18px sans-serif} %s</style></head><body><main><h1>T</h1>%s</main></body></html>'


def problems(check, css, body, width="412"):
    """The lines the tool prints for one check on a small page."""
    lines = run_tool(HEAD % (css, body), *options_for(check, width))
    return of_check(lines, check)


def options_for(check, width):
    """The options that run one check in this process, with one phone width, look, and theme."""
    return ["--widths", width, "--themes", "light", "--looks", "a", "--checks", check, "--jobs", "1"]


BAR = "#nav {position: fixed; left: 0; right: 0; height: 56px; background: #ddd} #stop {position: fixed; left: 0; right: 0; height: 60px; background: #c00}"


class NeverPressesWhatCouldMoveATrain(unittest.TestCase):
    """The tool presses every control it finds, so it must never be pointed at real hardware by accident."""

    def test_a_web_address_is_refused_without_simulated(self):
        run = subprocess.run(  # noqa: S603 - this repository's own tool
            [sys.executable, str(CHECK), "http://127.0.0.1:9/", "--checks", "axe"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(run.returncode, 2)
        self.assertIn("--simulated", run.stderr)

    def test_a_page_file_cannot_reach_another_server_on_this_machine(self):
        """A page that calls a local server (as a real one would drive trains) is stopped and reported."""
        hits = []

        class Counter(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                hits.append(self.path)
                self.send_response(HTTPStatus.NO_CONTENT)
                self.end_headers()

            def log_message(self, *_):
                return

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Counter)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        port = server.server_address[1]
        body = (
            f'<button data-control="go" onclick="fetch(\'http://localhost:{port}/throttle?speed=100\')">Go</button>'
            f'<button data-control="pop" onclick="window.open(\'http://localhost:{port}/popup\')">Pop</button>'
            f"<script>new WebSocket('ws://localhost:{port}/')</script>"
        )
        # Every pass that presses or loads a page: the click pass, the slow-phone taps, and the look reloads.
        wanted = ("dead-control", "no-network", "slow", "look-persists")
        checks = ",".join(check for check in wanted if check not in CANNOT_RUN[BROWSER])
        try:
            lines = run_tool(HEAD % ("", body), *options_for(checks, "412"))
        finally:
            server.shutdown()
        self.assertEqual(hits, [])  # a web socket would arrive here too, as an HTTP upgrade request
        stopped = of_check(lines, "no-network")
        self.assertTrue(
            [m for m in stopped if m.endswith(f"request to another host (stopped): localhost:{port}")], lines
        )
        self.assertTrue([m for m in stopped if "web socket to another host (stopped)" in m], lines)

    def test_the_arrow_keys_pick_no_radio_button_that_the_tool_must_not_press(self):
        """If an arrow key picked a radio button on this page, the page would send a request."""
        sends = "onclick=\"fetch('http://localhost:9/power')\""
        radio = f'<label><input type="radio" name="%s" %s {sends}>%s</label> '
        body = (
            f"<button>Before</button><div data-check-skip>{radio % ('power', 'checked', 'On')}{radio % ('power', '', 'Off')}</div><button>One</button>"
            f"<div data-estop>{radio % ('stop', 'checked', 'Run')}{radio % ('stop', '', 'Stop')}</div><button>Two</button>"
            f"{radio % ('track', 'checked', 'Main')}{radio % ('track', 'data-check-skip', 'Siding')}"
        )
        lines = run_tool(HEAD % ("", body), *options_for("keyboard,no-network", "412"))
        self.assertEqual(of_check(lines, "keyboard") + of_check(lines, "no-network"), [])

    def test_the_arrow_keys_leave_a_slider_alone(self):
        """If a person picks a radio button on this page, the focus moves to a slider."""
        body = (
            '<label><input type="radio" name="unit" checked>Feet</label> <label><input type="radio" name="unit">Inches</label>'
            '<input type="range" id="speed" aria-label="Speed"><script>const speed = document.getElementById("speed");'
            "document.addEventListener('change', () => speed.focus());"
            "speed.addEventListener('input', () => fetch('http://localhost:9/speed'));</script>"
        )
        lines = run_tool(HEAD % ("", body), *options_for("keyboard,no-network", "412"))
        self.assertEqual(of_check(lines, "no-network"), [])

    def test_a_slider_that_takes_the_focus_from_a_group_gets_no_arrow_key(self):
        """On this page, a pick in the first group hides the second group and moves the focus to a slider."""
        radio = '<label><input type="radio" name="%s" data-control="%s" %s>%s</label> '
        moves = (
            "hides.hidden = true; speed.focus();",
            "hides.addEventListener('focusin', () => speed.focus());",
            "setTimeout(() => speed.focus(), 5);",
        )
        for move in moves:
            body = (
                f"{radio % ('unit', 'feet', 'checked', 'Feet')}{radio % ('unit', 'inches', '', 'Inches')}{radio % ('unit', 'meters', '', 'Meters')}<button>One</button>"
                f'<div id="hides">{radio % ("track", "main", "checked", "Main")}{radio % ("track", "siding", "", "Siding")}</div>'
                '<input type="range" id="speed" aria-label="Speed"><script>'
                "const [hides, speed] = ['hides', 'speed'].map((id) => document.getElementById(id));"
                f"document.addEventListener('change', (e) => {{ if (e.target.name === 'unit') {{ {move} }} }});"
                "speed.addEventListener('input', () => fetch('http://localhost:9/speed'));</script>"
            )
            with self.subTest(move):
                lines = run_tool(HEAD % ("", body), *options_for("keyboard,no-network", "412"))
                self.assertEqual(of_check(lines, "no-network"), [])

    def test_a_control_marked_data_check_skip_is_in_no_list_of_things_to_press(self):
        body = (
            '<div data-check-skip><button data-control="t" role="switch" aria-checked="false">Power</button>'
            '<button data-control="s" data-submits>Send</button><button data-control="a" data-announces>Call</button>'
            '<input data-control="f" type="text" aria-label="Note"><div data-card><button data-control="c">Open</button></div>'
            "<button>Plain</button></div>"
        )
        with sync_playwright() as playwright:
            page = playwright[BROWSER].launch().new_page()
            page.set_content(HEAD % ("", body))
            for listing in ("toggleControls()", "submitters()", "announceControls()", "textFields()", "cards()"):
                self.assertEqual(js(page, listing), [], listing)
            self.assertIsNone(js(page, "tapTarget('button')"))

    def test_a_card_holding_the_emergency_stop_is_never_clicked_as_a_card(self):
        body = '<div data-card><button data-control="stop" data-estop>Stop</button></div>'
        with sync_playwright() as playwright:
            page = playwright[BROWSER].launch().new_page()
            page.set_content(HEAD % ("", body))
            self.assertEqual(js(page, "cards()"), [])

    def test_the_corner_of_a_card_far_down_the_page_is_clicked(self):
        # The tool has to scroll to the second card, and a click on that card has to change the page.
        style = "<style>[data-card] {padding: 30px; margin-bottom: 2000px} button {border: 1px solid #000}</style>"
        card = '<div data-card %s><button data-control="%s">Open %s</button></div>'
        works = "onclick=\"document.querySelector('h1').textContent = 'Opened'\""
        body = style + card % (works, "near", "near") + card % (works, "far", "far")
        self.assertEqual(problems("whole-card", "", body), [])
        found = problems("whole-card", "", style + card % (works, "near", "near") + card % ("", "far", "far"))
        self.assertEqual(len(found), 1, found)
        self.assertIn("the card for far", found[0])


class SettingsPersist(unittest.TestCase):
    """A look chosen in the person menu must survive a view change and a reload."""

    def lines(self, onclick):
        body = f'<a href="#two">Two</a><button data-setting="dr-look=friendly" onclick="{onclick}">Friendly</button>'
        return problems("settings-persist", "", body)

    def test_a_look_that_is_stored_passes(self):
        self.assertEqual(self.lines("localStorage.setItem('dr-look', 'friendly')"), [])

    def test_a_look_that_is_not_stored_is_flagged(self):
        self.assertTrue(self.lines("document.title = 'friendly'"))

    def theme_menu(self, on_pick, on_load="localStorage.getItem('dr-theme') || 'auto'"):
        """Checks a menu with two themes.

        When the page loads, it runs the JavaScript in `on_load` to get the name of a theme. The menu marks that theme as
        picked. If a person then picks the other theme, the menu closes, and the page runs `on_pick` to save the choice.
        """
        body = (
            '<a href="#two">Two</a><button data-control="themes" aria-haspopup="menu" onclick="menu.hidden = false">Theme</button>'
            '<div id="menu" class="menu" hidden>'
            '<label><input type="radio" name="t" data-setting="dr-theme=auto">Auto</label>'
            '<label><input type="radio" name="t" data-setting="dr-theme=dark">Dark</label></div>'
            f"<script>const saved = {on_load};"
            "for (const e of document.querySelectorAll('input')) {"
            "const value = e.dataset.setting.split('=')[1]; e.checked = value === saved;"
            f"e.onchange = () => {{ menu.hidden = true; {on_pick} }} }}</script>"
        )
        return problems("settings-persist", "", body)

    def test_a_choice_that_was_already_picked_passes(self):
        self.assertEqual(self.theme_menu("localStorage.setItem('dr-theme', value)"), [])

    def test_a_page_that_never_saves_the_first_choice_again_is_flagged(self):
        found = self.theme_menu("if (value !== 'auto') localStorage.setItem('dr-theme', value)")
        self.assertEqual(len(found), 1, found)
        self.assertIn("dr-theme chosen as 'auto' is 'dark'", found[0])

    def test_a_page_that_forgets_the_saved_choice_after_a_reload_is_flagged(self):
        found = self.theme_menu("localStorage.setItem('dr-theme', value)", on_load="'auto'")
        self.assertEqual(len(found), 1, found)
        self.assertIn("picked dr-theme=dark and loaded the page again. The page then showed dr-theme=auto", found[0])

    def test_a_page_that_saves_a_choice_nobody_picked_is_flagged(self):
        body = '<a href="#two">Two</a><script>localStorage.setItem("dr-theme", "auto")</script>'
        body += (
            """<button data-setting="dr-theme=dark" onclick="localStorage.setItem('dr-theme', 'dark')">Dark</button>"""
        )
        found = problems("settings-persist", "", body)
        self.assertTrue(
            any("the page saved dr-theme as 'auto' before a person changed that setting" in line for line in found),
            found,
        )


class EstopAboveTheJobBar(unittest.TestCase):
    def test_stop_directly_above_the_bar_is_fine(self):
        css = BAR + "#nav {bottom: 0} #stop {bottom: 60px}"
        body = '<div id="nav" data-nav-level="job"><a href="#x">Job</a></div><div id="stop" data-estop>Stop</div>'
        self.assertEqual([m for m in problems("estop", css, body) if "job bar" in m], [])

    def test_stop_above_a_bottom_bar_is_not_called_unpinned(self):
        css = BAR + "#nav {bottom: 0} #stop {bottom: 56px}"
        body = '<div id="nav" data-nav-level="job"><a href="#x">Job</a></div><div id="stop" data-estop>Stop</div>'
        self.assertEqual([m for m in problems("estop", css, body) if "pinned" in m], [])

    def test_stop_below_the_bar_is_flagged(self):
        css = BAR + "#nav {bottom: 64px} #stop {bottom: 0}"
        body = '<div id="nav" data-nav-level="job"><a href="#x">Job</a></div><div id="stop" data-estop>Stop</div>'
        self.assertTrue([m for m in problems("estop", css, body) if "job bar" in m])

    def test_stop_too_far_above_the_bar_is_reported_once(self):
        css = BAR + "#nav {bottom: 0} #stop {bottom: 124px}"
        body = '<div id="nav" data-nav-level="job"><a href="#x">Job</a></div><div id="stop" data-estop>Stop</div>'
        found = problems("estop", css, body)
        self.assertTrue([m for m in found if "not pinned to the bottom of the job bar" in m], found)
        self.assertEqual([m for m in found if "px above the bottom job bar" in m], [])  # the same fault said twice


PINNED_STOP = "#stop {position: fixed; left: 0; right: 0; bottom: 0; height: 60px; background: #c00}"


class EstopRules(unittest.TestCase):
    """The stop is never disabled. On a throttle it is larger than any other control."""

    def test_a_stop_in_a_faded_out_bar_is_not_showing(self):
        body = '<div style="opacity: 0"><button id="stop" data-estop>Stop</button></div>'
        found = problems("estop", PINNED_STOP, body)
        self.assertTrue([m for m in found if "not showing" in m], found)

    def test_a_small_stop_is_flagged(self):
        css = "#stop {position: fixed; left: 0; bottom: 0; width: 30px; height: 30px}"
        found = problems("estop", css, '<button id="stop" data-estop>S</button>')
        self.assertTrue([m for m in found if "smaller than 44x44" in m], found)

    def test_a_covered_stop_is_flagged(self):
        css = (
            PINNED_STOP
            + " #lid {position: fixed; left: 0; right: 0; bottom: 0; height: 60px; background: #fff; z-index: 9}"
        )
        found = problems("estop", css, '<button id="stop" data-estop>Stop</button><div id="lid"></div>')
        self.assertTrue([m for m in found if "covered" in m], found)

    def test_a_disabled_stop_is_flagged(self):
        found = problems("estop", PINNED_STOP, '<button id="stop" data-estop disabled>Stop</button>')
        self.assertTrue([m for m in found if "disabled" in m], found)

    def test_a_control_bigger_than_the_stop_on_a_throttle_is_flagged(self):
        big = '<div data-region="throttle"><button style="width:400px;height:300px">Go</button></div>'
        found = problems("estop", PINNED_STOP, big + '<button id="stop" data-estop>Stop</button>')
        self.assertTrue([m for m in found if "largest control" in m], found)

    def test_a_bigger_control_away_from_a_throttle_passes(self):
        """A dispatcher's panel may have controls larger than the stop."""
        body = '<button style="width:400px;height:300px">Route</button><button id="stop" data-estop>Stop</button>'
        self.assertEqual([m for m in problems("estop", PINNED_STOP, body) if "largest" in m], [])

    def test_a_stop_bigger_than_every_other_control_passes(self):
        body = '<button>Go</button><button id="stop" data-estop>Stop</button>'
        self.assertEqual([m for m in problems("estop", PINNED_STOP, body) if "largest" in m or "disabled" in m], [])


SIDE = "#side {position: sticky; top: 0; width: 150px; height: 300px; background: #ddd} #stop {position: fixed; left: 0; right: 0; bottom: 0; height: 60px; background: #c00}"


class EstopWithASideColumn(unittest.TestCase):
    def test_a_pinned_side_column_is_not_a_bottom_job_bar(self):
        """The job nav is a side column at desktop widths; the bottom bar rule does not apply to it."""
        body = '<div id="side" data-nav-level="job"><a href="#x">Job</a></div><div id="stop" data-estop>Stop</div>'
        self.assertEqual([m for m in problems("estop", SIDE, body, width="1280") if "job bar" in m], [])


STRIP = ".strip {width: 200px; overflow-x: auto} .strip div {width: 600px}"


class TopBarHeight(unittest.TestCase):
    BAR = '<header data-topbar style="height: %dpx">Dispatch-R</header>'

    def found(self, text_size, height):
        return problems("topbar", f":root {{font-size: {text_size}}}", self.BAR % height)

    def test_a_bar_of_64_pixels_passes(self):
        for text_size in ("100%", "62.5%"):
            with self.subTest(text_size):
                self.assertEqual(self.found(text_size, 64), [])

    def test_a_taller_bar_is_flagged(self):
        self.assertIn("(limit 64)", "".join(self.found("100%", 70)))

    def test_a_bar_grows_with_the_text_size(self):
        self.assertEqual(self.found("150%", 96), [])

    def test_a_bar_that_grows_more_than_the_text_is_flagged(self):
        self.assertIn("(limit 96)", "".join(self.found("150%", 103)))


class ScrollCue(unittest.TestCase):
    def test_sideways_scroll_without_a_cue_is_flagged(self):
        self.assertTrue(problems("scroll-cue", STRIP, '<div class="strip"><div>wide</div></div>'))

    def test_a_cue_or_a_reason_passes(self):
        cue = '<div class="strip"><div>wide</div><span data-scroll-cue>&gt;</span></div>'
        self.assertEqual(problems("scroll-cue", STRIP, cue), [])
        reason = '<div class="strip" data-scroll-ok="a table people expect to scroll"><div>wide</div></div>'
        self.assertEqual(problems("scroll-cue", STRIP, reason), [])


class FilterDefault(unittest.TestCase):
    OPTIONS = '<option value="">All</option><option value="h" %s>Hoppers</option>'

    def test_a_filter_not_at_all_is_flagged(self):
        body = f"<select data-filter>{self.OPTIONS % 'selected'}</select>"
        self.assertTrue(problems("filter-default", "", body))

    def test_all_or_a_reason_passes(self):
        self.assertEqual(problems("filter-default", "", f"<select data-filter>{self.OPTIONS % ''}</select>"), [])
        reason = (
            f'<select data-filter data-default-reason="remembers the last choice">{self.OPTIONS % "selected"}</select>'
        )
        self.assertEqual(problems("filter-default", "", reason), [])


class FilterDefaultOnFirstLoadOnly(unittest.TestCase):
    def test_a_value_chosen_by_a_click_is_not_judged_as_the_default(self):
        body = (
            '<div data-filter data-filter-value="All"><button data-control="pick" '
            "onclick=\"this.parentNode.setAttribute('data-filter-value', 'Old'); this.textContent = 'Old'\">Pick</button></div>"
        )
        self.assertEqual(problems("filter-default", "", body), [])


class TallTextJudgesOnlyClipping(unittest.TestCase):
    def test_the_tall_pass_does_not_judge_words_breaking(self):
        tall = next(checks for name, _call, checks in PASSES if name.startswith("tall"))
        self.assertEqual(tall, {"clipped"})


class ShortTextJudgesSizeOnly(unittest.TestCase):
    def test_the_short_pass_does_not_judge_hint_or_layout_checks(self):
        short = next(checks for name, _call, checks in PASSES if name.startswith("short"))
        self.assertEqual(short, {"touch-target"})

    def test_a_search_field_hint_replaced_by_two_characters_is_not_a_field_hint_problem(self):
        # As wide as a phone's search field, so the hint fits at its translated length too.
        body = '<input type="search" data-control="q" placeholder="Search for a car\u2026" aria-label="Search">'
        lines = run_tool(
            HEAD % ("input {box-sizing: border-box; width: 100%}", body), *options_for("long-language", "412")
        )
        self.assertEqual([line for line in of_check(lines, "long-language") if "field-hint" in line], [])


class AttachedStrip(unittest.TestCase):
    CSS = "#sheet {position: absolute; left: 20px; top: 80px; width: 200px; height: 120px; border: 2px solid #000} #strip {position: absolute; left: 20px; top: 40px; width: 200px; height: 40px; display: flex; overflow-x: auto} .tab {flex: none; width: 90px; height: 36px; border: 1px solid #000}"

    def test_tabs_scrolled_out_of_view_are_not_judged_one_by_one(self):
        tabs = "".join(f'<div class="tab" data-part-of="#sheet">Tab {n}</div>' for n in range(4))
        body = f'<div id="sheet"></div><div id="strip">{tabs}</div>'
        self.assertEqual(problems("attached", self.CSS, body), [])

    def test_a_strip_that_does_not_touch_its_sheet_is_flagged(self):
        css = self.CSS.replace("top: 40px; width: 200px; height: 40px", "top: 10px; width: 200px; height: 40px")
        tabs = "".join(f'<div class="tab" data-part-of="#sheet">Tab {n}</div>' for n in range(4))
        self.assertTrue(problems("attached", css, f'<div id="sheet"></div><div id="strip">{tabs}</div>'))


class AttachedToAStackedSheet(unittest.TestCase):
    CSS = ".owner {width: 300px; height: 100px; background: #eee; margin-bottom: 14px; box-shadow: 0 10px 0 0 #999} .strip {overflow-x: auto; display: flex; margin-top: %s; height: 30px; background: #ccc}"
    BODY = '<div class="owner">Sheet</div><div class="strip"><button data-part-of=".owner">Tab</button></div>'

    def test_a_strip_touching_the_edge_of_the_stack_shadow_passes(self):
        self.assertEqual(problems("attached", self.CSS % "-4px", self.BODY), [])

    def test_a_strip_clear_of_the_stack_is_flagged(self):
        self.assertTrue(problems("attached", self.CSS % "10px", self.BODY))


class TargetSizeUnderPinnedChrome(unittest.TestCase):
    CSS = ".bar {position: %s; left: 0; right: 0; bottom: 0; height: 60px} .row {position: absolute; bottom: 30px; left: 10px} .row button {width: 44px; height: 44px}"
    BODY = '<div class="row"><button>A</button></div><div class="bar"><button style="width:100%%;height:60px">Stop</button></div>'

    def target_size(self, css):
        lines = run_tool(HEAD % (css, self.BODY), *options_for("axe", "412"))
        return of_check(lines, "axe:target-size")

    def test_a_control_partly_under_a_pinned_bar_is_not_a_small_target(self):
        self.assertEqual(self.target_size(self.CSS % "fixed"), [])

    def test_a_control_partly_under_another_control_that_is_not_pinned_is_flagged(self):
        css = (
            self.CSS % "absolute" + " .row {position: absolute; top: 20px; bottom: auto} .bar {top: 40px; bottom: auto}"
        )
        self.assertTrue(self.target_size(css))

    def test_a_small_control_partly_under_a_pinned_bar_is_still_a_small_target(self):
        """The check ignores a size failure under a bar only if the control is large enough.

        The tiny controls under the bar are too small at any scroll position.
        """
        css = ".bar {position: fixed; left: 0; right: 0; bottom: 0; height: 60px} .row {position: absolute; bottom: 52px; left: 10px; display: flex} .row button {width: 14px; height: 14px; padding: 0}"
        body = '<div class="row"><button>A</button><button>B</button></div><div class="bar"><button style="width:100%;height:60px">Stop</button></div>'
        lines = run_tool(HEAD % (css, body), *options_for("axe", "412"))
        self.assertTrue(of_check(lines, "axe:target-size"))

    def test_tiny_controls_inside_a_pinned_bar_are_still_small_targets(self):
        """The check ignores size failures only for controls that scrolled under a bar.

        The check still reports small, crowded controls in the bar itself.
        """
        body = '<div class="bar"><button style="width:14px;height:14px">a</button><button style="width:14px;height:14px">b</button></div>'
        lines = run_tool(
            HEAD % (".bar {position: fixed; top: 0; left: 0; display: flex}", body), *options_for("axe", "412")
        )
        self.assertTrue(of_check(lines, "axe:target-size"))


class TargetSizeUnderAnOpenList(unittest.TestCase):
    CSS = "#types {position: absolute; top: 80px; left: 0; width: 300px; height: 132px; background: #fff; z-index: 1} #types div {height: 44px} #weight {position: absolute; top: %s; left: 0; width: %s; height: %s; box-sizing: border-box}"
    BODY = '<button data-control="type" aria-expanded="false" onclick="types.hidden = false; this.setAttribute(\'aria-expanded\', true)">Type</button><div id="types" role="listbox" aria-label="Types" %s><div role="option" tabindex="0" data-control="boxcar">Boxcar</div><div role="option" tabindex="0">Tank car</div><div role="option" tabindex="0">Flatcar</div></div><button id="weight">Weight</button>'

    def target_size(self, box, hidden, body=BODY):
        # The tool opens lists only when it runs a layout check, so this test runs the layout check `clipped`.
        lines = run_tool(HEAD % (self.CSS % box, body % hidden), *options_for("axe,clipped", "412"))
        return of_check(lines, "axe:target-size")

    def test_a_control_partly_under_a_list_that_a_click_opened_passes(self):
        self.assertEqual(self.target_size(("190px", "200px", "44px"), "hidden"), [])

    def test_a_list_that_stays_open_after_a_choice_passes_too(self):
        # To try the second choice, the tool opens the page again and clicks the button again.
        script = "<script>types.onclick = (click) => { document.querySelector('h1').textContent = click.target.textContent; }</script>"
        tank = '<div role="option" tabindex="0" data-control="tank">Tank car'
        body = self.BODY.replace('<div role="option" tabindex="0">Tank car', tank) + script
        self.assertEqual(self.target_size(("190px", "200px", "44px"), "hidden", body), [])

    def test_a_control_under_a_list_that_is_always_open_is_flagged(self):
        self.assertTrue(self.target_size(("190px", "200px", "44px"), ""))

    def test_a_small_control_under_an_open_list_is_flagged(self):
        self.assertTrue(self.target_size(("200px", "200px", "22px"), "hidden"))


class TapSpacingInAScrolledList(unittest.TestCase):
    CSS = "#list {height: 100px; overflow: auto} #list button {display: block; height: 60px; width: 100%%} #save {position: absolute; top: %s; left: 0; width: 200px; height: 44px}"
    BODY = '<div id="list" style="position: absolute; top: 80px; left: 0; width: 200px"><button>Home</button><button>Settings</button><button>Help</button></div><button id="save">Save</button>'

    def test_a_button_scrolled_out_of_sight_is_not_too_close(self):
        # The list ends at 180 px, so a person cannot see the last button, which starts at 200 px.
        self.assertEqual(problems("tap-spacing", self.CSS % "264px", self.BODY), [])

    def test_a_button_cut_off_by_the_end_of_the_list_is_too_close(self):
        found = problems("tap-spacing", self.CSS % "184px", self.BODY)
        self.assertEqual(len(found), 1, found)
        self.assertIn("4px apart", found[0])

    def test_buttons_out_of_sight_in_the_same_list_are_too_close(self):
        # A person who scrolls the list sees both buttons.
        css = "#list {height: 100px; overflow: auto} #list div {height: 300px} #list button {display: block; height: 48px; margin-top: 4px}"
        pair = '<button class="save">Save</button><button class="delete">Delete</button>'
        inner = '<div style="height: 200px; overflow: auto"><div></div>%s</div>'
        for body in (pair, inner % pair):
            with self.subTest(body):
                found = problems("tap-spacing", css, f'<div id="list"><div></div>{body}</div>')
                self.assertEqual(len(found), 1, found)
                self.assertIn("4px apart", found[0])


class DeadControlChosen(unittest.TestCase):
    BODY = '<button data-control="a" aria-pressed="true">Chosen</button><button data-control="b">Plain</button>'

    def test_a_control_already_pressed_may_change_nothing_but_a_plain_one_may_not(self):
        found = problems("dead-control", "", self.BODY)
        self.assertEqual(len(found), 1)
        self.assertIn("clicking b", found[0])


class DeadControlThatMovesTheFocus(unittest.TestCase):
    """A message above a form can link to a field with a mistake. If that field is on the screen, a click only moves the focus to the field."""

    BODY = '<a data-control="message" href="#%s" onclick="event.preventDefault(); %s">Fill in the road</a> <input id="road" aria-label="Road">'
    FOCUS = "document.getElementById('road').focus()"

    def test_a_link_that_moves_the_focus_to_its_field_did_something(self):
        body = self.BODY % ("road", self.FOCUS)
        for page in (body, body.replace("road", "straße")):
            with self.subTest(page):
                self.assertEqual(problems("dead-control", "", page), [])

    GROUP = '<a data-control="message" href="#types" onclick="event.preventDefault(); types.focus()">Choose a type</a> <div id="types" role="group" aria-label="Type" tabindex="-1">Boxcar</div>'

    def test_a_link_that_draws_an_outline_around_its_group_did_something(self):
        # The click on the first link leaves the focus on the group, and the tool then clicks the second link.
        second = self.GROUP.split("</a>")[0].replace("message", "second") + "</a> "
        for body in (self.GROUP, second + self.GROUP):
            with self.subTest(body):
                self.assertEqual(problems("dead-control", "#types:focus {outline: 3px solid #00f}", body), [])

    def test_a_link_to_a_group_that_looks_the_same_is_flagged(self):
        clear = "#types:focus {outline: 3px solid transparent}"
        for css in ("#types {outline: 3px solid #00f}", clear, "#types:focus {outline: none}"):
            with self.subTest(css):
                self.assertIn("clicking message", "".join(problems("dead-control", css, self.GROUP)))

    def test_a_link_that_shows_the_person_nothing_is_flagged(self):
        """The check has to report each of these links.

        1. The focus stays on the link.
        2. The focus goes to a different field.
        3. The focus goes to a field below the bottom of the screen, and the page stays where it is.
        4. The focus goes to a field under a panel.
        5. The focus goes to a field in a box, and the field is scrolled out of sight there.
        6. The focus goes to a field at the bottom edge of the screen, and only the top of the field shows.
        7. The focus goes to a field at the right edge of a box, and only the left part of the field shows.
        8. The focus goes to a field that is transparent.
        9. The link names no field, and the field that gets the focus has no name.
        10. The page has a button in place of the link.
        11. The focus goes to a button, and the button looks the same as before.
        """
        below = '<div style="height: 3000px"></div>'
        far = self.BODY.replace("<input", below + "<input")
        still = self.FOCUS.replace("focus()", "focus({preventScroll: true})")
        covered = self.BODY + '<div style="position: fixed; inset: 0; top: 140px; background: #000"></div>'
        covered = covered.replace("<input", '<input style="position: absolute; top: 180px"')
        low = self.BODY.replace(
            "<input", below + '<input style="position: absolute; top: calc(100vh - 12px); height: 40px"'
        )
        wide = (
            '<div style="width: 60px; overflow: hidden"><input id="road" aria-label="Road" style="width: 200px"></div>'
        )
        wide = self.BODY.replace('<input id="road" aria-label="Road">', wide)
        nameless = self.BODY.replace('id="road" ', "") % ("", "document.querySelector('input').focus()")
        push = self.BODY.replace("<a", "<button").replace("</a>", "</button>")
        clear = self.BODY.replace("<input", '<input style="opacity: 0"')
        box = '<div style="height: 60px; overflow: auto"><div style="height: 100px"></div><input id="road" aria-label="Road"></div>'
        scrolled = self.BODY.replace('<input id="road" aria-label="Road">', box)
        button = self.BODY.replace('<input id="road" aria-label="Road">', '<button id="road">Road</button>')
        bodies = [page % ("road", self.FOCUS) for page in (covered, clear, push, button)]
        for body in (
            self.BODY % ("road", ""),
            self.BODY % ("number", self.FOCUS),
            nameless,
            *[page % ("road", still) for page in (far, scrolled, low, wide)],
            *bodies,
        ):
            with self.subTest(body):
                self.assertIn("clicking message", "".join(problems("dead-control", "", body)))


class DeadControlThatOnlyScrolls(unittest.TestCase):
    BODY = '<button data-control="down" onclick="document.getElementById(\'end\').scrollIntoView()">Down</button><div style="height:2000px"></div><div id="end">End</div>'

    def test_a_control_that_scrolls_the_page_did_something(self):
        self.assertEqual(problems("dead-control", "", self.BODY), [])


class DrawnTextCut(unittest.TestCase):
    SVG = '<svg width="120" height="40"><text x="%d" y="26" font-size="18">SIG 2</text></svg>'

    def test_text_cut_by_the_edge_of_its_drawing_is_flagged(self):
        self.assertTrue(problems("clipped", "", self.SVG % 90))

    def test_text_that_fits_passes(self):
        self.assertEqual(problems("clipped", "", self.SVG % 10), [])


class BrokenWord(unittest.TestCase):
    CSS = ".narrow {width: 70px; word-break: break-all}"

    def test_a_word_split_over_two_lines_is_flagged(self):
        self.assertTrue(problems("broken-word", self.CSS, '<p class="narrow">Supercalifragilistic</p>'))

    def test_a_word_split_in_a_picture_hidden_from_screen_readers_is_flagged(self):
        """A miniature drawn with text (aria-hidden) is still read by eye: "ON TIM / E" on a phone is a problem."""
        body = '<span aria-hidden="true"><span class="narrow">Northwestern</span></span>'
        self.assertTrue(problems("broken-word", self.CSS + " .narrow {display: block}", body))

    def test_a_word_beside_an_invisible_character_passes(self):
        """The heading holds an invisible character that makes the text run from right to left.

        In Firefox (https://www.firefox.com/), that character has an empty box of its own. The empty box sits lower
        than the rest of the heading.
        """
        self.assertEqual(problems("broken-word", "", "<h1>\u202eHome\u202c</h1>"), [])

    def test_whole_hyphenated_and_marked_words_pass(self):
        self.assertEqual(problems("broken-word", self.CSS, '<p style="width:70px">well-known road</p>'), [])
        self.assertEqual(
            problems("broken-word", self.CSS, '<p class="narrow" data-break-ok>Supercalifragilistic</p>'), []
        )


class DecorationOverText(unittest.TestCase):
    CSS = "li {position: relative; list-style: none; padding: 10px} .curl::after {content: ''; position: absolute; left: 0; bottom: 0; width: 120px; height: 30px; background: #ccc}"

    def test_a_curl_painted_over_the_text_is_flagged(self):
        self.assertTrue(problems("decoration-over-text", self.CSS, '<ul><li class="curl">Last row text here</li></ul>'))

    def test_a_decoration_behind_the_text_passes(self):
        css = self.CSS.replace("::after", "::before") + ".curl {z-index: 0}"
        self.assertEqual(problems("decoration-over-text", css, '<ul><li class="curl">Last row text here</li></ul>'), [])

    def test_an_aria_hidden_ornament_after_the_text_is_flagged(self):
        css = "li {position: relative; list-style: none; padding: 10px} .orn {position: absolute; left: 10px; top: 10px; width: 150px; height: 24px; background: #ccc}"
        self.assertTrue(
            problems(
                "decoration-over-text",
                css,
                '<ul><li>Row text here<span class="orn" aria-hidden="true"></span></li></ul>',
            )
        )


class DecorationInAnOpenMenu(unittest.TestCase):
    CSS = ".fld {position: relative; padding: 10px} .menu-list {position: absolute; top: 0; left: 0} .mk {position: absolute; left: 0; top: 0; width: 120px; height: 24px; background: #ccc}"
    OPTION = '<button role="menuitemradio" aria-checked="true"><span class="mk" aria-hidden="true"></span><span>Athearn</span></button>'

    def test_a_check_mark_in_an_open_menu_over_the_page_passes(self):
        body = f'<ul><li class="fld">Road name<div class="menu-list" role="menu">{self.OPTION}</div></li></ul>'
        self.assertEqual(problems("decoration-over-text", self.CSS, body), [])

    def test_the_same_mark_in_a_row_outside_a_menu_is_still_flagged(self):
        body = f'<ul><li class="fld">Road name<div class="menu-list">{self.OPTION}</div></li></ul>'
        self.assertTrue(problems("decoration-over-text", self.CSS, body))


class AlignConsistent(unittest.TestCase):
    CSS = ".grid {display: grid; grid-template-columns: 140px 140px; gap: 12px} .b {width: 140px; padding: 8px; font: 16px sans-serif; %s}"
    BODY = '<div class="grid"><button class="b">Short</button><button class="b">A much longer label that wraps</button></div>'

    def test_one_line_label_at_the_start_beside_a_wrapped_centered_one_is_flagged(self):
        """The flex buttons set justify-content: flex-start and text-align: center.

        They are like the buttons where a person picks the reason for a bad
        order. A short label then sits on the left, and a wrapped label is
        centered.
        """
        css = self.CSS % "display: flex; justify-content: flex-start; text-align: center"
        self.assertTrue(problems("align-consistent", css, self.BODY))

    def test_everything_centered_passes(self):
        css = self.CSS % "display: flex; justify-content: center; text-align: center"
        self.assertEqual(problems("align-consistent", css, self.BODY), [])

    def test_everything_left_passes(self):
        self.assertEqual(problems("align-consistent", self.CSS % "text-align: left", self.BODY), [])


class AlignConsistentInList(unittest.TestCase):
    """Each button is alone in its own list item.

    The check has to compare the buttons across the whole list. A person picks
    the reason for a bad order from a list like this one.
    """

    CSS = "ul {list-style: none; padding: 0; display: grid; grid-template-columns: 140px 140px; gap: 12px} .b {width: 140px; padding: 8px; font: 16px sans-serif; display: flex; justify-content: %s; text-align: center}"

    def body(self, first):
        items = "".join(f'<li><button class="b" style="justify-content: {j}">{t}</button></li>' for t, j in first)
        return f"<ul>{items}</ul>"

    def test_mixed_alignment_across_list_items_is_flagged(self):
        body = self.body([("Short", "flex-start"), ("Another", "center")])
        self.assertTrue(problems("align-consistent", self.CSS % "center", body))

    def test_same_alignment_across_list_items_passes(self):
        body = self.body([("Short", "center"), ("Another", "center")])
        self.assertEqual(problems("align-consistent", self.CSS % "center", body), [])


class OpenedStates(unittest.TestCase):
    """The click pass opens a menu or a dialog and checks it. Then the pass clicks the
    buttons inside, and checks anything they open."""

    SCRIPT = (
        "<script>document.getElementById('a').onclick = () => {"
        "document.getElementById('sheet').hidden = false};"
        "document.getElementById('b').onclick = () => {"
        "document.getElementById('more').hidden = false}</script>"
    )
    BODY = (
        '<button id="a" data-control="a">Open</button>'
        '<div id="sheet" hidden><button id="b" data-control="b">Next</button>'
        '<div id="more" hidden><ul style="list-style:none;padding:0">'
        '<li><button data-control="c1" style="width:140px;display:flex;justify-content:flex-start;text-align:center">Hi</button></li>'
        '<li><button data-control="c2" style="width:140px;display:flex;justify-content:center;text-align:center">Hello there</button></li>'
        "</ul></div></div>"
    )

    def test_a_fault_two_clicks_deep_is_found_with_its_route(self):
        found = problems("align-consistent", "", self.BODY + self.SCRIPT)
        self.assertEqual(len(found), 1)
        self.assertIn("after a > b", found[0])


class ReplayedAnimation(unittest.TestCase):
    CSS = "@keyframes rise {from {opacity: 0} to {opacity: 1}} .form {animation: rise 1s; padding: 8px} button {width: 120px; height: 44px}"

    def page(self, script):
        body = '<div id="form" class="form"><button data-control="go">Go</button><input data-control="name" type="text" id="name"></div>'
        return self.CSS, body + "<script>" + script + "</script>"

    def test_a_click_that_rebuilds_the_form_and_replays_its_entrance_is_flagged(self):
        css, body = self.page(
            "document.getElementById('form').addEventListener('click', e => { if (e.target.tagName === 'BUTTON') { var f = document.getElementById('form'); var n = f.cloneNode(true); f.replaceWith(n) } })"
        )
        self.assertTrue(problems("replayed-animation", css, body))

    def test_a_click_that_only_toggles_its_own_state_passes(self):
        css, body = self.page("document.querySelector('button').onclick = e => e.target.classList.toggle('on')")
        css = css.replace(".form {animation: rise 1s;", ".form {")
        self.assertEqual(problems("replayed-animation", css, body), [])


class SameJobSameComponent(unittest.TestCase):
    FLIP = "this.setAttribute('aria-checked', this.getAttribute('aria-checked') === 'true' ? 'false' : 'true'); %s"
    ROW = '<div data-component="%s"%s><span>%s</span> <button role="switch" aria-checked="false" data-control="%s" aria-label="%s" onclick="%s">%s</button></div>'

    def row(self, component, label, control, variant="", states=("OFF", "ON")):
        """A switch row whose text changes between the two states (or never, if states is one word)."""
        text = f"this.textContent = this.getAttribute('aria-checked') === 'true' ? '{states[-1]}' : '{states[0]}'"
        return self.ROW % (component, variant, label, control, label, self.FLIP % text, states[0])

    def test_a_module_tile_and_a_function_row_in_one_component_pass(self):
        body = self.row("switch-row", "Signals", "m1") + self.row("switch-row", "Horn", "f1", " data-variant=tile")
        self.assertEqual(problems("same-job-same-component", "", body), [])

    def test_any_state_text_that_changes_when_flipped_is_accepted(self):
        body = self.row("switch-row", "Link", "m1", states=("Not connected", "Connected"))
        self.assertEqual(problems("same-job-same-component", "", body), [])

    def test_state_text_that_never_changes_is_flagged(self):
        body = self.row("switch-row", "Horn", "f1", states=("OFF", "OFF"))
        self.assertTrue([m for m in problems("same-job-same-component", "", body) if "state text" in m])

    def test_two_components_for_toggles_are_flagged(self):
        body = self.row("switch-row", "Signals", "m1") + self.row("module-tile", "Horn", "f1")
        self.assertTrue([m for m in problems("same-job-same-component", "", body) if "different components" in m])

    def test_a_toggle_without_a_data_component_is_flagged(self):
        body = '<span>Horn</span><button role="switch" aria-checked="false" data-control="f1">OFF</button>'
        self.assertTrue([m for m in problems("same-job-same-component", "", body) if "without a data-component" in m])

    def test_a_toggle_that_does_not_flip_is_flagged(self):
        body = '<div data-component="switch-row"><span>Horn</span><button role="switch" aria-checked="false" data-control="f1">OFF</button></div>'
        self.assertTrue([m for m in problems("same-job-same-component", "", body) if "did not flip" in m])


@needs("swipe-scroll")
class SwipeScroll(unittest.TestCase):
    TALL = ".tall {height: 3000px} .panel {height: 700px; background: #eee; %s}"
    PANEL = '<div class="tall"><div class="panel">Panel</div></div>'
    SIDE = "#card {margin: 20px 0; padding: 20px; height: 160px; background: #eee; %s} #strip {overflow-x: auto; width: 100px; white-space: nowrap; height: 60px} #strip div {width: 400px; display: inline-block}"

    def test_a_panel_that_stops_touch_scrolling_is_flagged(self):
        found = problems("swipe-scroll", self.TALL % "touch-action: none", self.PANEL)
        self.assertTrue(found and "touch-action none" in found[0])

    def test_a_panel_left_alone_passes(self):
        self.assertEqual(problems("swipe-scroll", self.TALL % "", self.PANEL), [])

    def test_a_dragged_surface_marked_data_drag_is_not_swiped(self):
        body = '<div class="tall"><div class="panel" data-drag>Map</div></div>'
        self.assertEqual(problems("swipe-scroll", self.TALL % "touch-action: none", body), [])

    def test_pinned_chrome_is_not_a_start_point(self):
        css = (
            self.TALL % ""
            + " .pinned {position: fixed; left: 0; right: 0; bottom: 0; height: 220px; background: #ccc; touch-action: none}"
        )
        body = '<div class="tall"><div class="panel">Panel</div></div><div class="pinned">Bar</div>'
        self.assertEqual(problems("swipe-scroll", css, body), [])

    def test_empty_space_beside_a_sideways_scroller_that_ignores_swipes_is_flagged(self):
        body = '<div id="card" data-card><div id="strip"><div>Wide diagram</div></div></div>'
        found = problems("swipe-scroll", self.SIDE % "touch-action: none", body)
        self.assertTrue([m for m in found if "sideways" in m])

    def test_the_marked_scroll_area_is_what_is_tested_not_the_card_around_it(self):
        css = "#outer {padding: 30px; background: #eee; touch-action: none} #area {height: 100px; width: 150px; overflow-x: auto; white-space: nowrap} #area div {width: 600px; display: inline-block}"
        body = '<div id="outer" data-card><div id="area" data-scroll-area><div>Wide diagram</div></div></div>'
        self.assertEqual([m for m in problems("swipe-scroll", css, body) if "sideways" in m], [])

    def test_a_section_around_a_scroller_without_a_card_is_not_tested(self):
        css = "section {padding: 30px; background: #eee; touch-action: none} #strip {overflow-x: auto; width: 100px; white-space: nowrap} #strip div {width: 400px; display: inline-block}"
        body = '<section><div id="strip"><div>Wide</div></div></section>'
        self.assertEqual([m for m in problems("swipe-scroll", css, body) if "sideways" in m], [])

    def test_a_card_that_is_itself_the_sideways_scroller_passes(self):
        css = "#card {margin: 20px 0; padding: 20px; height: 160px; background: #eee; overflow-x: auto; white-space: nowrap} #card div {width: 800px; display: inline-block}"
        body = '<div id="card" data-card><div>Wide diagram</div></div>'
        self.assertEqual([m for m in problems("swipe-scroll", css, body) if "sideways" in m], [])


class TabOrderInAScrolledList(unittest.TestCase):
    CSS = "#list {height: 160px; overflow-y: auto; width: 200px} #list button {display: block; height: 36px; margin: 2px 0; width: 180px}"

    def test_a_list_that_scrolls_while_tab_moves_down_it_is_not_a_jump_up(self):
        items = "".join(f'<button data-control="f{n}">F{n}</button>' for n in range(1, 13))
        script = (
            "<script>const l = document.getElementById('list');"
            "l.addEventListener('focusin', e => { if (e.target.dataset.control === 'f5') l.scrollTop = e.target.offsetTop; });"
            "</script>"
        )
        body = f'<div id="list">{items}</div>{script}'
        found = problems("keyboard", self.CSS, body, width="320")
        self.assertEqual([m for m in found if "jumps up" in m], [])


class TabOrderDownThePage(unittest.TestCase):
    LINKS = '<nav><a href="#home">Home</a> <a href="#shop">Shop</a></nav>'
    FORM = '<div id="form"><p><input aria-label="Find" data-control="find"></p><p><button data-control="label">Label</button></p></div>'

    def test_tab_can_start_again_at_any_control_after_it_leaves_the_page(self):
        """On this page, Tab goes past the last control.

        In Firefox (https://www.firefox.com/), the next Tab press lands on the search box. That press skips both links.
        """
        self.assertEqual(problems("keyboard", "", self.LINKS + self.FORM), [])

    def test_a_tab_order_that_goes_up_the_page_is_flagged(self):
        found = problems("keyboard", "#form {display: flex; flex-direction: column-reverse}", self.LINKS + self.FORM)
        self.assertTrue([m for m in found if "jumps up from" in m])


class TabStopsOnceInARadioGroup(unittest.TestCase):
    RADIO = '<label><input type="radio" name="%s" data-control="%s"%s>%s</label> '

    def test_radio_buttons_that_the_arrow_keys_reach_pass(self):
        body = self.RADIO % ("unit", "feet", " checked", "Feet") + self.RADIO % ("unit", "inches", "", "Inches")
        self.assertEqual(problems("keyboard", "", f"<button>Before</button>{body}<button>After</button>"), [])

    def test_a_group_that_ignores_the_arrow_keys_is_flagged(self):
        script = "<script>document.addEventListener('keydown', e => e.key.startsWith('Arrow') && e.preventDefault());</script>"
        body = self.RADIO % ("unit", "feet", " checked", "Feet") + self.RADIO % ("unit", "inches", "", "Inches")
        found = problems("keyboard", "", f"<button>Before</button>{body}{script}")
        self.assertIn("Tab never reached", "".join(found))

    def test_a_missed_control_that_a_pick_hides_is_flagged(self):
        """Tab never reaches the text field. If a person picks the second radio button, the page hides the field."""
        script = (
            "<script>const track = document.getElementById('track');"
            "track.addEventListener('focus', () => document.getElementById('after').focus());"
            "document.addEventListener('change', () => { track.hidden = true; });</script>"
        )
        body = self.RADIO % ("unit", "feet", " checked", "Feet") + self.RADIO % ("unit", "inches", "", "Inches")
        field = '<input id="track" aria-label="Track"> <button id="after">After</button>'
        found = problems("keyboard", "", body + field + script)
        self.assertIn("Tab never reached", "".join(found))

    def test_a_group_that_tab_never_reaches_is_flagged(self):
        """The script on this page moves the focus past the second group."""
        script = (
            "<script>document.addEventListener('focusin', e => {"
            "if (e.target.name === 'label') document.getElementById('after').focus(); });</script>"
        )
        body = (
            self.RADIO % ("unit", "feet", " checked", "Feet")
            + self.RADIO % ("label", "give", " checked", "Give it a label")
            + self.RADIO % ("label", "none", "", "No label")
        )
        found = problems("keyboard", "", f'{body}<button id="after">After</button>{script}')
        self.assertIn("Tab never reached", "".join(found))


class OnOffMeansSettingsOnly(unittest.TestCase):
    def test_radio_groups_and_filter_chips_are_choices_not_toggles(self):
        body = (
            '<div role="radiogroup"><button role="radio" aria-checked="true" data-control="r1">Metric</button>'
            '<button role="radio" aria-checked="false" data-control="r2">Imperial</button></div>'
            '<div data-component="filter-chip"><button aria-pressed="false" data-control="c1">Old</button></div>'
        )
        self.assertEqual(problems("same-job-same-component", "", body), [])


class RowTicksAreNotSettings(unittest.TestCase):
    def test_native_and_role_checkboxes_are_exempt(self):
        body = (
            '<ul><li><input type="checkbox" data-control="t1" aria-label="Put back 1"></li>'
            '<li><span role="checkbox" tabindex="0" aria-checked="false" data-control="t2">Put back 2</span></li></ul>'
        )
        self.assertEqual(problems("same-job-same-component", "", body), [])


class ModalDialogIsNotNearItsControl(unittest.TestCase):
    CSS = "#dlg {position: fixed; left: 5%; top: 8%; width: 90%; height: 84%; background: #fff; border: 1px solid #000} #open {position: absolute; bottom: 5px; left: 5px}"
    SCRIPT = "<script>document.getElementById('open').onclick = () => { document.getElementById('dlg').hidden = false }</script>"

    def test_a_modal_filling_the_window_is_not_flagged_for_distance(self):
        body = (
            '<button id="open" data-control="open" aria-haspopup="dialog">Open</button>'
            '<div id="dlg" role="dialog" aria-modal="true" hidden>Dialog</div>' + self.SCRIPT
        )
        found = problems("popup-near", self.CSS + " main {height: 2000px}", body)
        self.assertEqual([m for m in found if "from its control" in m], [])


@needs("layout-shift")
class LayoutShift(unittest.TestCase):
    SCRIPT = "<script>setTimeout(() => { const d = document.createElement('div'); d.style.height = '400px'; d.textContent = 'Late banner'; document.querySelector('main').prepend(d) }, 20)</script>"
    BODY = "<p style='margin: 300px 0 0'>Content that moves</p>"

    def test_content_pushed_down_after_load_is_flagged(self):
        self.assertTrue(problems("layout-shift", "", self.BODY + self.SCRIPT))

    def test_a_still_page_passes(self):
        self.assertEqual(problems("layout-shift", "", self.BODY), [])


@needs("forced-colors")
class ForcedColorsChoices(unittest.TestCase):
    CSS = "[role=radio] {display: inline-block; padding: 8px 12px; margin: 4px; border: 1px solid #888; background: #eee; color: #000; font: 16px sans-serif} [role=radio][aria-checked=true] {%s}"
    BODY = '<div role="radiogroup" aria-label="Units"><span role="radio" aria-checked="true" tabindex="0" data-control="u-ft">ft</span><span role="radio" aria-checked="false" tabindex="-1" data-control="u-cm">cm</span></div>'

    def lines(self, chosen_css):
        found = run_tool(HEAD % (self.CSS % chosen_css, self.BODY), *options_for("forced-colors", "412"))
        return of_check(found, "forced-colors")

    def test_a_chosen_radio_that_differs_only_by_a_background_is_flagged(self):
        self.assertTrue([m for m in self.lines("background: #fc0") if "chosen" in m])

    def test_a_chosen_radio_with_a_thicker_border_passes_even_though_it_is_already_selected(self):
        self.assertEqual(self.lines("border: 3px solid #000; background: #fc0"), [])

    NATIVE = '<label><input type="radio" name="u" checked data-control="u-ft"><span>ft</span></label><label><input type="radio" name="u" data-control="u-cm"><span>cm</span></label>'

    def native_lines(self, css):
        return problems(
            "forced-colors", "input {width: 24px; height: 24px; border: 1px solid #000} " + css, self.NATIVE
        )

    def test_a_picked_radio_button_that_differs_only_by_a_background_is_flagged(self):
        for style in ("", "border-radius: 6px", "border-radius: 50%", "border-radius: 50%; width: 44px; height: 44px"):
            with self.subTest(style):
                css = f"input {{appearance: none; {style}}} input:checked {{background: #06c}}"
                found = self.native_lines(css)
                self.assertTrue([line for line in found if "u-cm looks the same in both states" in line], found)

    def test_a_picked_label_that_differs_only_by_a_background_is_flagged(self):
        pill = (
            "label {padding: 12px 40px; border: 2px solid; border-radius: 30px} label:has(:checked) {background: #06c}"
        )
        self.assertTrue(self.native_lines("input {appearance: none} " + pill))

    # Forced colors removes the background, so nobody sees this mark.
    LABEL_DOT = (
        "input:checked + span::before {content: ''; display: inline-block; width: %s; height: %s; background: #06c}"
    )

    def test_an_empty_mark_that_moves_the_button_is_flagged(self):
        # When a person picks the button for cm, the button for ft loses its mark.
        # Then the button for cm moves by a part of a pixel.
        for size in ("0.5em", "0.6em", "0.75em", "12px"):
            with self.subTest(size):
                css = "input {appearance: none; border-radius: 50%} " + self.LABEL_DOT % (size, size)
                self.assertTrue(self.native_lines(css))

    def test_an_empty_mark_that_moves_the_next_label_is_flagged(self):
        # The labels touch, so the picture of a label can show the border of the
        # label before it.
        css = "input {appearance: none; border-radius: 50%} label {border-right: 5px solid} "
        found = self.native_lines(css + self.LABEL_DOT % ("0.6em", "0.6em"))
        self.assertTrue([line for line in found if "u-cm looks the same in both states" in line], found)

    def test_a_mark_around_the_button_and_its_label_passes(self):
        # The box around the button and its label shows the choice. The box is
        # tight, because the check looks no more than 3 px beyond the label.
        body = "".join(
            f'<div class="option"><input type="radio" name="u" id="{x}" data-control="u-{x}"{picked}>'
            f'<label for="{x}">{x}</label></div>'
            for x, picked in (("cm", ""), ("ft", " checked"))
        )
        css = "input {appearance: none; width: 24px; height: 24px; border: 1px solid} .option {display: inline-flex; border: 1px solid} "
        for mark in (" {border-width: 4px}", " {outline: 3px solid}", "::after {content: '✓'}"):
            with self.subTest(mark):
                self.assertEqual(problems("forced-colors", css + ".option:has(:checked)" + mark, body), [])

    def test_an_empty_mark_that_moves_a_long_label_is_flagged(self):
        # The browser smooths the letters in another way when the text moves by a
        # part of a pixel.
        body = self.NATIVE.replace("<span>cm", "<span>Metric units")
        for size in ("0.6em", "0.7em", "0.8em"):
            with self.subTest(size):
                css = "label {display: block} input {appearance: none; width: 24px; height: 24px; border: 1px solid} "
                self.assertTrue(problems("forced-colors", css + self.LABEL_DOT % (size, size), body))

    def test_a_check_mark_over_the_border_of_a_round_button_passes(self):
        # The mark covers a part of the border, so the amount of ink hardly
        # changes.
        css = "input {appearance: none; border-radius: 50%} input:checked::before {content: '✓'}"
        self.assertEqual(self.native_lines(css), [])

    def test_a_mark_that_forced_colors_removes_is_flagged(self):
        # Forced colors removes backgrounds and shadows, so nobody sees these marks.
        dot = "input {appearance: none; display: grid; place-items: center} input:checked::before {content: ''; display: block; width: 12px; height: 12px; %s}"
        for css in ("background: #06c", "box-shadow: inset 0 0 0 9px #06c"):
            for radius in ("0", "50%"):
                with self.subTest(css, radius=radius):
                    self.assertTrue(self.native_lines(f"input {{border-radius: {radius}}} " + dot % css))

    def test_a_picked_radio_button_that_a_person_can_tell_apart_passes(self):
        dot = "input::before {content: ''; display: block; width: 0; border: 6px solid; transform: scale(%s)} "
        for css in (
            "input:checked::before {content: '✓'}",
            "input:checked {border-width: 3px}",
            "input:checked {border-left-width: 8px}",
            "label:has(:checked) {border: 3px solid #000}",
            "input:checked + span {border: 3px solid #000}",
            "input:checked + span::after {content: ' ✓'}",
            dot % 0 + "input:checked::before {transform: scale(1)}",
        ):
            with self.subTest(css):
                self.assertEqual(self.native_lines("input {appearance: none} " + css), [])

    def test_a_hidden_radio_button_with_the_choice_on_its_label(self):
        clipped = "input {position: absolute; width: 1px; height: 1px; clip-path: inset(50%)} "
        for hidden in ("input {opacity: 0} ", clipped):
            with self.subTest(hidden):
                self.assertEqual(self.native_lines(hidden + "input:checked + span {border: 3px solid #000}"), [])
                self.assertTrue(self.native_lines(hidden + "input:checked + span {background: #fc0}"))

    def test_a_hidden_copy_with_the_same_id_does_not_count(self):
        copy = "<div hidden>" + self.NATIVE.replace('name="u"', 'name="v"') + "</div>"
        css = "input {appearance: none; width: 24px; height: 24px; border: 1px solid} input:checked {border-width: 4px}"
        self.assertEqual(problems("forced-colors", css, copy + self.NATIVE), [])

    def test_radio_buttons_inside_an_element_that_moves_them(self):
        # Inside such an element, `position: fixed` starts at the edge of the element.
        css = "input {appearance: none; width: 24px; height: 24px; border: 1px solid} label {display: block} "
        dialog = "div {position: fixed; left: 50%; top: 50%; transform: translate(-50%, -50%)} "
        body = "<div>" + self.NATIVE.replace("<span>cm", "<span>Metric units") + "</div>"
        for size in ("0.5em", "0.75em"):
            with self.subTest(size):
                self.assertTrue(problems("forced-colors", css + dialog + self.LABEL_DOT % (size, size), body))
        good = css + "input:checked {border-width: 4px} "
        for style in ("transform: translateY(0)", "contain: content", "content-visibility: auto"):
            with self.subTest(style):
                far = f"div {{margin-top: 1500px; {style}}}"
                self.assertEqual(problems("forced-colors", good + far, body), [])

    def test_a_radio_button_with_no_label_below_the_first_screen(self):
        css = (
            "input {appearance: none; width: 24px; height: 24px; border: 1px solid; margin-top: 1500px} input:checked "
        )
        one = '<input type="radio" name="u" aria-label="cm" data-control="u-cm">'
        self.assertEqual(problems("forced-colors", css + "{border-width: 4px}", one), [])
        self.assertTrue(problems("forced-colors", css + "{background: #06c}", one))

    def test_a_radio_button_that_the_browser_draws_passes(self):
        self.assertEqual(self.native_lines(""), [])

    def test_a_page_with_two_states_is_checked_in_a_browser_that_cannot_run_color_blind(self):
        body = '<span data-state="on">Track</span> <span data-state="off">Track</span>'
        self.assertEqual(problems("forced-colors", "", body), [])


class FocusKept(unittest.TestCase):
    BODY = '<div id="w"><input data-control="name" type="text" id="name" oninput="%s"></div>'

    def test_a_field_replaced_while_typing_loses_focus_and_is_flagged(self):
        body = self.BODY % "var w = document.getElementById('w'); w.innerHTML = w.innerHTML"
        found = problems("focus-kept", "", body)
        self.assertTrue(found and "took the focus" in found[0])

    def test_a_field_left_alone_keeps_focus(self):
        self.assertEqual(problems("focus-kept", "", self.BODY % ""), [])


class DeadFilterOption(unittest.TestCase):
    BODY = """<select data-filter id="f"><option value="">All</option><option value="h">Hoppers</option>
<option value="t">Tankers</option></select><span data-result-count id="n">3</span>
<script>document.getElementById('f').addEventListener('change', e => {
  document.getElementById('n').textContent = {'': 3, h: 2, t: 0}[e.target.value]; });</script>"""

    def test_an_option_that_finds_nothing_is_flagged(self):
        found = problems("dead-filter-option", "", self.BODY)
        self.assertEqual(len(found), 1)
        self.assertIn("'t'", found[0])

    def test_a_new_record_entry_is_not_a_filter(self):
        body = self.BODY.replace("data-filter id", "data-filter data-filter-new id")
        self.assertEqual(problems("dead-filter-option", "", body), [])


class PhoneFont(unittest.TestCase):
    CSS = "body {font-family: system-ui, sans-serif} .box {width: 100px; overflow-wrap: break-word; font-size: 18px}"

    def test_a_word_that_splits_only_with_bigger_text_is_flagged_for_that_size(self):
        """'Engineer' in Roboto 18px is about 62px (81px at 130%, 124px at 200%): it fits 100px until 200% text."""
        lines = problems("phone-font", self.CSS, '<div class="box">Engineer</div>')
        self.assertTrue(lines)
        self.assertTrue(all("text at 200%" in line for line in lines))


def problems_for_pages(check, pages, width="412"):
    """The lines the tool prints for one check run on several pages together."""
    files = [(f"p{number}.html", HEAD % page) for number, page in enumerate(pages)]
    return of_check(run_pages(files, *options_for(check, width)), check)


class OwnTitle(unittest.TestCase):
    LINKS = '<a href="#home">Home</a> <a href="#yard">Yard</a>'
    TITLES = "<script>document.title = location.hash === '#yard' ? 'Yard' : 'Home'</script>"

    def test_two_views_with_one_title_are_flagged(self):
        found = problems("own-title", "", self.LINKS)
        self.assertEqual(len(found), 1)
        self.assertIn("#yard", found[0])

    def test_views_that_set_their_own_titles_pass(self):
        """A page opened with no # in its address shows #home, so those two addresses share a title."""
        self.assertEqual(problems("own-title", "", self.LINKS + self.TITLES), [])

    def test_two_pages_with_one_title_are_flagged(self):
        found = problems_for_pages("own-title", [("", "One"), ("", "Two")])
        self.assertEqual(len(found), 1)
        self.assertIn("p1.html", found[0])


class NavConsistencyAcrossPages(unittest.TestCase):
    NAV = '<nav data-nav-level="job"><a href="#a">%s</a><a href="#b">Dispatcher</a></nav>'

    def test_a_job_with_another_label_on_the_second_page_is_flagged(self):
        found = problems_for_pages("nav-consistency", [("", self.NAV % "Engineer"), ("", self.NAV % "Drive")])
        self.assertTrue(found)

    def test_a_job_with_another_icon_is_flagged(self):
        with_icon = (
            '<nav data-nav-level="job"><a href="#a"><svg width="10" height="10"><path d="%s"/></svg>Engineer</a></nav>'
        )
        found = problems_for_pages("nav-consistency", [("", with_icon % "M0 0h10"), ("", with_icon % "M0 5h10")])
        self.assertTrue(any("icon" in line for line in found))

    def test_identical_job_navs_pass(self):
        self.assertEqual(problems_for_pages("nav-consistency", [("", self.NAV % "Engineer")] * 2), [])


class PhoneFontOncePerCause(unittest.TestCase):
    def test_sideways_scroll_on_many_views_is_one_line_per_size(self):
        css = ".wide {width: 700px; height: 20px; background: #ccc}"
        body = '<a href="#v1">One</a> <a href="#v2">Two</a><div class="wide"></div>'
        found = [
            line for line in problems("phone-font", css, body) if "\tsideways\t" in line and "text at 100%" in line
        ]
        self.assertLessEqual(len(found), 2)

    def test_drawn_text_is_not_judged_by_the_text_size_passes(self):
        svg = '<svg width="60" height="30"><text x="30" y="20" font-size="16">Long drawn label</text></svg>'
        found = problems("phone-font", "", svg)
        self.assertTrue(all("text at 100%" in line for line in found))


class BrowserFailure(unittest.TestCase):
    def test_work_that_fails_twice_is_reported_and_does_not_stop_the_run(self):
        """A closed or timed-out browser is tried again once, then reported on a [tool-error] line with no traceback."""

        calls = []

        def failing(run, target, payload):
            calls.append(1)
            raise PlaywrightError("Target page, context or browser has been closed")

        jobs._worker.update(pages=SimpleNamespace(targets=[Target("t.html", "http://x")]), done=0)
        with (
            mock.patch.object(jobs, "ensure_browser"),
            mock.patch.object(jobs, "new_run", side_effect=lambda: Run(None, SimpleNamespace(), Report([], []))),
            mock.patch.dict(jobs.HANDLERS, {"steps": failing}),
        ):
            result = jobs.do_item(("steps", 0, None))
        self.assertEqual(len(calls), jobs.ATTEMPTS)
        self.assertTrue(any(key[4] == "tool-error" for key in result["state"]["rows"]))


if __name__ == "__main__":
    unittest.main()
