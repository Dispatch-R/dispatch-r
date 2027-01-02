#!/usr/bin/env python3
"""Tests scripts/check-jobs.py on a small made-up program."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "check-jobs.py"
TESTS = "crates/dispatchrr-server/tests"
JOBS = "scripts/jobs.toml"
SCREEN = "crates/trains/src/screen.rs"
SCREENS = "crates/dispatchrr-web/screens.json"

LIST = f"""[[job]]
job = "Find a car"
uses = ["find", "/api/v0/cars", "trains/add_car", "next-page", "job-{{name}}"]
test = "{TESTS}/find.rs::a_person_finds_a_car"
"""
PROGRAM = {
    SCREEN: """rsx! {
    input { "data-control": "find" }
    a { "data-control": "job-{name}" }
    PageButton { text: next(), id: "next-page" }
    document::Style { id: "look" }
}
#[cfg(test)]
const EXAMPLE: &str = "/api/v0/example";
""",
    "crates/trains/src/deep/server.rs": """const ADDRESS: &str = "/api/v0/cars";
#[serde(rename = "trains/add_car")]
struct Look { name: "friendly" }
""",
    SCREENS: json.dumps({"views": {"#home": ["job-shop", "find"]}}),
    f"{TESTS}/find.rs": """mod server;

#[tokio::test]
async fn a_person_finds_a_car() {}

fn helper() {}
""",
    JOBS: LIST,
}


def run(changes=None):
    """Runs the script on the made-up program. `changes` replaces the text of some files."""
    with tempfile.TemporaryDirectory() as folder:
        for name, text in (PROGRAM | (changes or {})).items():
            file = Path(folder) / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(text, encoding="utf-8")
        done = subprocess.run([sys.executable, SCRIPT], check=False, cwd=folder, capture_output=True, text=True)
    return done.returncode, done.stderr.replace(os.sep, "/")


class Jobs(unittest.TestCase):
    def assert_only_problem(self, changes, *words):
        code, output = run(changes)
        self.assertEqual(code, 1, output)
        self.assertEqual(len(output.splitlines()), 1, output)
        for word in words:
            self.assertIn(word, output)

    def assert_test_is_refused(self, test, problem, changes=None):
        jobs = LIST.replace(f"{TESTS}/find.rs::a_person_finds_a_car", test)
        self.assert_only_problem({JOBS: jobs, **(changes or {})}, 'the job "Find a car" needs a test', problem)

    def test_a_program_with_a_test_for_each_job_passes(self):
        self.assertEqual(run(), (0, ""))

    def test_each_new_way_into_the_program_needs_a_job(self):
        for line, name in (
            ('button { "data-control": "sell" }', "sell"),
            ('button { "data-control": "sell-{id}" }', "sell-{id}"),
            ('PageButton { id: "last-page" }', "last-page"),
            ('TextField { label: "x", name: "road" }', "road"),
            ('route("/api/v0/trains")', "/api/v0/trains"),
            ('#[serde(rename = "trains/sell_car")]', "trains/sell_car"),
        ):
            with self.subTest(name):
                changes = {SCREEN: f"{line}\n{PROGRAM[SCREEN]}"}
                self.assert_only_problem(changes, SCREEN, f'no job in {JOBS} uses "{name}"')

    def test_a_new_control_in_the_list_of_screens_needs_a_job(self):
        screens = json.dumps({"views": {"#home": ["find"], "#shop": ["more-jobs"]}})
        self.assert_only_problem({SCREENS: screens}, SCREENS, 'uses "more-jobs"')

    def test_a_control_that_only_one_look_has_needs_a_job(self):
        screens = json.dumps({"views": {"#home": ["find", {"id": "bell", "looks": ["real"]}]}})
        self.assert_only_problem({SCREENS: screens}, SCREENS, 'uses "bell"')

    def test_an_unused_part_that_the_page_shows_needs_a_job(self):
        screen = f'button {{ "data-control": "{{id}}-more" }}\n{PROGRAM[SCREEN]}'
        jobs = f'{LIST}\n[[unused_part]]\npart = "The button More"\nuses = ["{{id}}-more"]\n'
        self.assertEqual(run({SCREEN: screen, JOBS: jobs}), (0, ""))
        screens = json.dumps({"views": {"#home": ["find", "jobs-more"]}})
        self.assert_only_problem({SCREEN: screen, JOBS: jobs, SCREENS: screens}, SCREENS, 'uses "jobs-more"')

    def test_a_name_made_of_gaps_stands_only_for_itself(self):
        screen = f'button {{ "data-control": "{{group}}-{{name}}" }}\n{PROGRAM[SCREEN]}'
        jobs = LIST.replace('"find"', '"find", "{group}-{name}"')
        self.assertEqual(run({SCREEN: screen, JOBS: jobs}), (0, ""))
        changes = {SCREEN: f'button {{ "data-control": "sell-car" }}\n{screen}', JOBS: jobs}
        self.assert_only_problem(changes, 'uses "sell-car"')

    def test_a_name_from_a_match_needs_a_job(self):
        screen = f'button {{ "data-control": popup.id(), }}\nSelf::MoreJobs => "more-jobs",\n{PROGRAM[SCREEN]}'
        self.assert_only_problem({SCREEN: screen}, SCREEN, f'no job in {JOBS} uses "more-jobs"')

    def test_a_control_whose_name_is_not_in_the_file_is_refused(self):
        screen = f'button {{ "data-control": SELL, }}\n{PROGRAM[SCREEN]}'
        self.assert_only_problem({SCREEN: screen}, SCREEN, "the name of a control is missing")

    def test_a_shared_part_gets_the_name_from_the_screen(self):
        for variable in ("id", "name"):
            screen = f'button {{ "data-control": {variable}, }}\n{PROGRAM[SCREEN]}'
            self.assertEqual(run({SCREEN: screen}), (0, ""))

    def test_a_dot_in_a_name_is_only_a_dot(self):
        screen = f'a {{ "data-control": "v.{{x}}" }}\na {{ "data-control": "vex" }}\n{PROGRAM[SCREEN]}'
        jobs = LIST.replace('"find"', '"find", "v.{x}"')
        self.assert_only_problem({SCREEN: screen, JOBS: jobs}, 'uses "vex"')

    def test_a_part_that_no_screen_uses_needs_no_test(self):
        screen = f'button {{ "data-control": "save" }}\n{PROGRAM[SCREEN]}'
        jobs = f'{LIST}\n[[unused_part]]\npart = "Form"\nuses = ["save"]\n'
        self.assertEqual(run({SCREEN: screen, JOBS: jobs}), (0, ""))
        changes = {SCREEN: f"rsx! {{\n    Form {{ }}\n}}\n{screen}", JOBS: jobs}
        self.assert_only_problem(changes, JOBS, "a screen now uses Form")

    def test_a_name_that_left_the_code_has_to_leave_the_list(self):
        jobs = LIST.replace('"find"', '"find", "sell"')
        self.assert_only_problem({JOBS: jobs}, '"sell" is no longer in the code')

    def test_a_job_without_a_test_is_refused(self):
        jobs = "".join(line for line in LIST.splitlines(keepends=True) if not line.startswith("test"))
        self.assert_only_problem({JOBS: jobs}, "two colons, and the name of a test")
        self.assert_test_is_refused("none", "two colons, and the name of a test")

    def test_a_job_that_uses_nothing_new_still_needs_a_test(self):
        jobs = f'{LIST}\n[[job]]\njob = "Stop Dispatch-R"\n'
        self.assert_only_problem({JOBS: jobs}, 'the job "Stop Dispatch-R" needs a test')

    def test_a_missing_file_or_test_is_refused(self):
        self.assert_test_is_refused(f"{TESTS}/gone.rs::x", f"the file {TESTS}/gone.rs is missing")
        self.assert_test_is_refused(f"{TESTS}/find.rs::x", "has no test named x")
        self.assert_test_is_refused(f"{TESTS}/find.rs::helper", "has no test named helper")

    def test_a_function_with_another_attribute_is_no_test(self):
        file = f"{TESTS}/find.rs"
        text = PROGRAM[file].replace("fn helper", "#[must_use]\nfn helper")
        self.assert_test_is_refused(f"{file}::helper", "has no test named helper", {file: text})

    def test_a_test_that_is_switched_off_is_refused(self):
        file = f"{TESTS}/find.rs"
        for attribute in ("#[ignore]", '#[ignore = "slow"]'):
            text = PROGRAM[file].replace("async fn", f"{attribute}\nasync fn")
            self.assert_only_problem({file: text}, "a_person_finds_a_car is switched off")

    def test_a_test_without_the_server_is_refused(self):
        file = f"{TESTS}/find.rs"
        self.assert_only_problem({file: PROGRAM[file].replace("mod server;", "")}, f"{file} does not start the server")
        elsewhere = "crates/trains/tests/find.rs"
        test = f"{elsewhere}::a_person_finds_a_car"
        self.assert_test_is_refused(test, "does not start the server", {elsewhere: PROGRAM[file]})

    def test_a_script_can_be_the_test(self):
        script = {"scripts/check-page.sh": "expect 'the page opens'"}
        jobs = LIST.replace(f"{TESTS}/find.rs::a_person_finds_a_car", "scripts/check-page.sh::the page opens")
        self.assertEqual(run({JOBS: jobs, **script}), (0, ""))
        self.assert_test_is_refused("scripts/check-page.sh::stops", "does not have stops", script)

    def test_a_python_function_can_be_the_test(self):
        script = {"tools/check.py": "def check_page():\n    look()\n"}
        jobs = LIST.replace(f"{TESTS}/find.rs::a_person_finds_a_car", "tools/check.py::check_page")
        self.assertEqual(run({JOBS: jobs, **script}), (0, ""))
        self.assert_test_is_refused("tools/check.py::look", "has no function named look", script)

    def test_a_document_cannot_be_the_test(self):
        self.assert_test_is_refused("README.md::page", "README.md is not a program", {"README.md": "the page"})


if __name__ == "__main__":
    unittest.main()
