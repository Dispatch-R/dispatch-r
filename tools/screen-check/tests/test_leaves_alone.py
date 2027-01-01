"""These tests check that the tool presses no control that the page marks with `data-check-skip` or `data-estop`.

    python -m unittest discover tools/screen-check/tests

On a real layout, such a control could move a train or stop every train. One check, `slow`, presses the emergency stop on
purpose. The tests start a browser. Install the tool's
requirements first.
"""

import re
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote

from run_tool import BROWSER, needs, run_tool
from screencheck.checklist import CANNOT_RUN, CHECKS

# The page has each control three times: with `data-check-skip`, with `data-estop`, and with no mark. In the
# HTML below, {mark} stands for the mark, and {id} stands for the start of the control's name.
CONTROLS = (
    # The check `home` clicks only a control that is on the screen before the page scrolls, so this one comes first.
    (
        '<a href="#home" data-home data-control="{id}home-2" style="display: grid; place-items: center">'
        "<span {mark}>Start {id}</span></a>"
    ),
    '<a href="#yard" data-control="{id}link" {mark}>Yard {id}</a>',
    '<button data-control="{id}button" {mark}>Button {id}</button>',
    '<button data-control="{id}toggle" aria-pressed="false" {mark}>Lamp {id}</button>',
    '<button data-control="{id}switch" role="switch" aria-checked="false" {mark}>Fan {id}</button>',
    '<button data-control="{id}opener" aria-haspopup="dialog" aria-expanded="false" {mark}>More {id}</button>',
    '<button data-control="{id}submit" data-submits {mark}>Save {id}</button>',
    '<button data-control="{id}announcer" data-announces {mark}>Call {id}</button>',
    '<button data-control="{id}setting" data-setting="size=large{id}" {mark}>Large {id}</button>',
    '<button data-control="{id}setting-2" data-setting="size=small{id}" {mark}>Small {id}</button>',
    '<a href="#home" data-home data-control="{id}home" {mark}>Home {id}</a>',
    '<button role="tab" data-control="{id}tab" {mark}>Tab {id}</button>',
    '<button role="menuitem" data-control="{id}item" {mark}>Item {id}</button>',
    (
        '<div {mark}><label><input type="radio" name="{id}road" data-control="{id}radio" checked>Main</label>'
        '<label><input type="radio" name="{id}road" data-control="{id}radio-2">Siding</label></div>'
    ),
    '<label><input type="checkbox" data-control="{id}checkbox" {mark}>Lights {id}</label>',
    '<label>Speed {id}<input type="range" data-control="{id}slider" {mark}></label>',
    '<label>Name {id}<input data-control="{id}text" {mark}></label>',
    (
        '<label>Kind {id}<select data-filter data-control="{id}select" {mark}><option>All</option><option>Tank</option>'
        "</select></label>"
    ),
    (
        '<div data-filter data-filter-value="" {mark}><button data-filter-option data-control="{id}option">All</button>'
        '<button data-filter-option data-control="{id}option-2">Tank</button></div>'
    ),
    '<label data-control="{id}label"><input type="checkbox" {mark}>Horn {id}</label>',
    '<label data-setting="bell=on{id}"><input type="radio" data-control="{id}bell" {mark}>Bell {id}</label>',
    # The first press covers this button with a marked one, so a second press at the same place would press that one.
    (
        '<div style="position: relative; width: 120px"><button data-submits data-control="{id}cover" onclick="'
        'this.nextElementSibling.hidden = false">Cover {id}</button><button data-control="{id}covered" hidden {mark} '
        'style="position: absolute; inset: 0">Covered {id}</button></div>'
    ),
    # In a form, the Enter key can press the button that submits the form.
    (
        '<form onsubmit="return false"><label>Track {id}<input role="combobox" aria-haspopup="listbox" '
        'aria-expanded="false" data-control="{id}track"></label><button data-control="{id}throw" {mark}>Throw {id}</button>'
        "</form>"
    ),
    # These buttons share one name.
    '<button data-control="shared" data-check="{id}" aria-haspopup="listbox" {mark}>Shared {id}</button>',
    '<ul data-list><li data-control="{id}row" {mark}>Row {id}</li></ul>',
    (
        '<div role="button" tabindex="0" data-control="{id}outer" style="display: grid; place-items: center">'
        "<span {mark}>Inside {id}</span></div>"
    ),
    '<div data-card data-opens="#yard" style="padding: 20px"><button data-control="{id}card" {mark}>Card {id}</button></div>',
)
# The page sends one message to the test for each event that a press can cause. Tab only moves the focus, so the page
# leaves it out.
PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title><style>
body {{margin: 0; font: 16px sans-serif}} main > * {{display: block; margin: 12px; min-height: 44px}}
input[data-control$=radio-2] {{appearance: none; width: 24px; height: 24px; border: 1px solid}}
#corner {{position: fixed; top: 0; left: 0; width: 8px; height: 8px}}
</style></head><body><button id="corner" data-control="corner" data-estop aria-label="Stop"></button><main><h1>T</h1>{controls}<p data-result-count>2</p><p data-announce role="status">Ready</p>
<div id="types" role="listbox" aria-label="Types" hidden><button data-control="choice">Boxcar</button></div></main><script>
const report = (event) => {{
  if (!event.target.closest || ['Tab', 'Shift', 'Alt'].includes(event.key)) return;
  const control = event.target.closest('[data-control], [data-filter], label, [data-card]');
  if (!control) return;
  const marked = event.target.closest('[data-check-skip], [data-estop]') ? 'marked' : 'free';
  const name = control.dataset.control || control.querySelector('[data-control]').dataset.control;
  fetch('{address}/' + [marked, event.type, name].join(' '), {{mode: 'no-cors', keepalive: true}});
}};
for (const type of ['pointerdown', 'mousedown', 'touchstart', 'click', 'keydown', 'input', 'change'])
  window.addEventListener(type, report, true);
window.addEventListener('click', (event) => {{
  const control = event.target.closest('button');
  if (!control) return;
  for (const state of ['aria-pressed', 'aria-checked'])
    if (control.hasAttribute(state)) control.setAttribute(state, control.getAttribute(state) !== 'true');
  if (control.hasAttribute('aria-haspopup')) types.hidden = false;
  if (control.dataset.setting) localStorage.setItem(...control.dataset.setting.split('='));
  document.querySelector('[data-announce]').textContent += '.';
}});
</script></body></html>"""


class Listener(ThreadingHTTPServer):
    """Writes down each message from the page."""

    def __init__(self):
        self.messages = set()
        super().__init__(("127.0.0.1", 0), Answer)


class Answer(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.messages.add(unquote(self.path[1:]))
        self.send_response(204)
        self.end_headers()

    def log_message(self, *_args):
        """Keeps the test server from printing a line for each message."""


# The checks that each test runs.
CLICKS = {
    "dead-control",
    "double-tap",
    "announce",
    "whole-card",
    "same-job-same-component",
    "focus-kept",
    "keyboard",
    "home",
}
SETTINGS = {"settings-persist", "setting-shows", "look-persists", "dead-filter-option"}
LOOKS = {"forced-colors", "color-blind", "focus-not-obscured", "reading-settings", "states", "text-spacing", "reflow"}

MARKS = (("skip-", "data-check-skip"), ("estop-", "data-estop"), ("", ""))


def pressed(checks):
    """Runs on the page each check in `checks` that the browser can run.

    Returns one message from the page for each type of event on each control.
    """
    checks = checks - CANNOT_RUN[BROWSER]
    controls = "".join(control.format(id=name, mark=mark) for control in CONTROLS for name, mark in MARKS)
    with Listener() as listener:
        threading.Thread(target=listener.serve_forever, daemon=True).start()
        page = PAGE.format(controls=controls, address=f"http://127.0.0.1:{listener.server_port}")
        # The tool lets a page send messages to another server only with --simulated.
        options = ("--simulated", "--widths", "412", "--deep-widths", "412", "--looks", "a", "--themes", "light")
        run_tool(page, *options, "--checks", ",".join(sorted(checks)))
        listener.shutdown()
        return listener.messages


class LeavesMarkedControlsAlone(unittest.TestCase):
    """Most tests also name controls that have no mark. The tool has to press them, so a test fails if the tool does nothing."""

    def assert_only_free(self, found, *names):
        self.assertEqual(sorted(line for line in found if line.startswith("marked")), [])
        self.assertEqual([name for name in names if f"free click {name}" not in found], [])

    def test_the_click_pass(self):
        found = pressed(CLICKS)
        names = ("link", "button", "toggle", "switch", "opener", "submit", "announcer", "tab", "item", "radio-2")
        self.assert_only_free(found, *names, "checkbox", "slider", "text", "row", "outer", "card")
        self.assertIn("free keydown radio", found)
        self.assertIn("free input text", found)

    def test_the_settings_and_the_filters(self):
        found = pressed(SETTINGS)
        self.assert_only_free(found, "setting", "setting-2", "option", "option-2", "row")
        self.assertIn("free change select", found)

    def test_the_checks_that_change_the_text_or_the_colors(self):
        found = pressed(LOOKS)
        self.assert_only_free(found, "toggle", "switch", "opener", "radio-2")

    def test_every_other_check(self):
        # A new check runs in this test until a list above names it.
        self.assert_only_free(pressed(set(CHECKS) - CLICKS - SETTINGS - LOOKS - {"slow"}))

    def test_every_click_goes_through_one_function(self):
        # `click` in session.py looks at the point before it clicks.
        # These programs are not part of the page check. They do the job of a person on a page, so they tap by themselves.
        others = {"phone.py", "tries.py"}
        files = [
            file for file in (Path(__file__).parent.parent / "screencheck").glob("*.py") if file.name not in others
        ]
        found = [
            file.name for file in files for _ in re.findall(r"\.(?:click|tap)\(", file.read_text(encoding="utf-8"))
        ]
        self.assertEqual(found, ["session.py"])

    @needs("slow")
    def test_the_speed_check_presses_no_control_with_data_check_skip(self):
        # This check presses the emergency stop on purpose, to measure how fast the page answers.
        found = pressed({"slow"})
        self.assertEqual([line for line in found if "skip-" in line], [])
        self.assertIn("free click button", found)


if __name__ == "__main__":
    unittest.main()
