#!/usr/bin/env python3
"""Checks that a test does each job that a person can do with Dispatch-R.

`scripts/jobs.toml` lists the jobs. Each job names the test that does the whole
job with the running server. This script looks in the code for the ways into the
program:

- the name of each button, link, and field on the page (`data-control`);
- each address of the server that starts with `/api/`;
- each type of change that a request can hold, such as `equipment/add_car`.

If no job in the list uses one of these, the script fails. Whoever adds a button
then has to write down the job and its test. The script also fails if a test in
the list is missing, is switched off, or does not start the server. It also fails
if the list has a name that is no longer in the code.

A reviewer looks for three problems that the script misses:

- The test does only a part of the job.
- A new job needs no new button, address, or type of change. An example is a new
  setting.
- A screen gives a shared part its name in a constant, or after a property that
  has braces. The script then finds the control only if screens.json lists it.

Run the script from the repository root:

    pre-commit run check-jobs --all-files

Lists every found problem. If anything is wrong, the script exits with status 1.

`tools/screen-check/grade.py` also names each new control. But it cannot tell
whether a job has a test. It also leaves out the addresses of the server and the
types of change, and it needs a finished program and a browser.

Similar tools: cargo-llvm-cov (https://github.com/taiki-e/cargo-llvm-cov) lists
the lines that no test runs. It cannot tell whether one test does a job from
start to end. Cucumber (https://cucumber.io/) keeps jobs and tests together, but
it cannot find a job that nobody wrote down.
"""

import json
import re
import sys
from pathlib import Path

import tomli

JOBS = Path("scripts/jobs.toml")
SCREENS = Path("crates/dispatchrr-web/screens.json")
SERVER_TESTS = "crates/dispatchrr-server/tests/"
# A test file that starts the real server has this line.
STARTS_SERVER = "mod server;"
WAYS_IN = (
    re.compile(r'"data-control": "([^"]+)"'),
    re.compile(r'"(/api/v\d+/[^"]+)"'),
    re.compile(r'rename = "(\w+/\w+)"'),
)
# A shared part, such as `PageButton`, gets the name of its control from the
# screen that draws the part.
NAME_FOR_A_PART = re.compile(r'(?<![:\w])[A-Z]\w+ \{[^{}]*?\b(?:id|name): "([^"]+)"')
# A shared part writes only `id` or `name` here. Any other code has to get its
# names from a `match` in the same file.
CONTROL_FROM_CODE = re.compile(r'"data-control": (?!"|(?:id|name),)')
NAME_IN_A_MATCH = re.compile(r'=> "([^"]+)"')
GAP = re.compile(r"\{[^{}]*\}")


def source_files():
    return sorted(Path("crates").glob("*/src/**/*.rs"))


def find_ways_in():
    """Maps each way into the program to a file that has it."""
    found = {}
    for file in source_files():
        text = file.read_text(encoding="utf-8").partition("#[cfg(test)]")[0]
        patterns = [*WAYS_IN]
        if "rsx!" in text:
            patterns.append(NAME_FOR_A_PART)
        if CONTROL_FROM_CODE.search(text):
            patterns.append(NAME_IN_A_MATCH)
        for pattern in patterns:
            for name in pattern.findall(text):
                found.setdefault(name, file)

    return found


def controls_on_screens():
    """Returns the controls that the page has now.

    The screen check opens the page and compares its controls with this file.
    """
    views = json.loads(SCREENS.read_text(encoding="utf-8"))["views"]
    controls = [control for view in views.values() for control in view]
    return {control["id"] if isinstance(control, dict) else control for control in controls}


def controls_without_a_name():
    """Returns the files where the script cannot find the name of a control."""
    texts = {file: file.read_text(encoding="utf-8") for file in source_files()}
    return [file for file, text in texts.items() if CONTROL_FROM_CODE.search(text) and not NAME_IN_A_MATCH.search(text)]


def covers(used, name):
    """Returns True if a name in the list stands for this name in the code.

    `job-{name}` also stands for `job-shop`. But `{group}-{name}` stands only for
    itself. Otherwise it would stand for almost every name that has a hyphen.
    """
    parts = GAP.split(used)
    if used == name or not re.search(r"\w", "".join(parts)):
        return used == name
    return re.fullmatch(".+".join(map(re.escape, parts)), name) is not None


def problem_with_test(test):
    """Returns the problem with a test in the list. If there is none, returns `None`."""
    path, _, name = test.partition("::")
    if not name:
        return "write the path of a file, two colons, and the name of a test"
    if not Path(path).is_file():
        return f"the file {path} is missing"
    text = Path(path).read_text(encoding="utf-8")
    if path.endswith(".py"):
        return None if f"def {name}(" in text else f"{path} has no function named {name}"
    if path.endswith(".sh"):
        return None if name in text else f"{path} does not have {name}"
    if not path.endswith(".rs"):
        return f"{path} is not a program"
    header = re.search(rf"((?:^ *#\[.*\]\n)+) *(?:async )?fn {re.escape(name)}\(", text, re.MULTILINE)
    if not header or "test]" not in header[1]:
        return f"{path} has no test named {name}"
    if "#[ignore" in header[1]:
        return f"the test {name} is switched off"
    if not path.startswith(SERVER_TESTS) or STARTS_SERVER not in text:
        return f"{path} does not start the server"
    return None


def main():
    listed = tomli.loads(JOBS.read_text(encoding="utf-8"))
    jobs, unused_parts = listed["job"], listed.get("unused_part", [])
    used = {name for job in jobs for name in job.get("uses", [])}
    unused = {name for entry in unused_parts for name in entry["uses"]}
    found = {name: file for name, file in find_ways_in().items() if name not in unused}
    found |= dict.fromkeys(controls_on_screens(), SCREENS)
    problems = [
        f'{file}: no job in {JOBS} uses "{name}". Write a test that does the job, and add the job to the list.'
        for name, file in found.items()
        if not any(covers(entry, name) for entry in used)
    ]

    problems += [
        f'{file}: the name of a control is missing. Write it in quotation marks after "data-control".'
        for file in controls_without_a_name()
    ]

    code = "".join(file.read_text(encoding="utf-8") for file in source_files())
    problems += [
        f"{JOBS}: a screen now uses {entry['part']}. Delete its entry, and write a test for the job on that screen."
        for entry in unused_parts
        if re.search(rf"^ *{re.escape(entry['part'])} \{{", code, re.MULTILINE)
    ]
    problems += [
        f'{JOBS}: "{name}" is no longer in the code.' for name in sorted(used | unused) if f'"{name}"' not in code
    ]

    for job in jobs:
        problem = problem_with_test(job.get("test", ""))
        if problem:
            problems.append(f'{JOBS}: the job "{job["job"]}" needs a test: {problem}.')

    for problem in problems:
        print(problem, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
