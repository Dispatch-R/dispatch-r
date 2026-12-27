#!/usr/bin/env python3
"""Finds changed lines of our Python (https://www.python.org/) scripts that no test checks.

    python3 scripts/check-untested-lines.py [BASE]

The script compares your files with BASE. Without BASE, it uses the commit where
your branch left the main branch of `origin`. The script copies the repository.
In the copy, it breaks the changed lines of a script one by one. After each edit,
it runs that script's tests. If every test still passes, the check reports the
line.

The check does not break these parts of a line, so they can go untested:

- a number, and a lookup such as `cars[0]`
- a returned value that is always the same, such as `return 0`
- a string, unless the string is an option of a command
- the exact limit of a comparison, such as `<` in place of `<=`

If no test can check a line, end the line with a comment that gives the reason:

    # nomut - only a real web site can test this line

To make the check skip several lines, put a comment above them and another one
below:

    # nomut: start - only a real web site can test these lines
    # nomut: end

We compared three tools that break code on purpose:

- poodle (https://github.com/WiredNerd/poodle) runs any test command. It
  breaks each line in a new copy of the repository. It can remove a function
  call. It can also change an option in a command that the code runs. This script
  uses poodle.
- cosmic-ray (https://github.com/sixty-north/cosmic-ray) runs any test command
  too. Version 8.9.0 cannot remove a function call or change a string. Cosmic-ray
  edits your files in place.
- mutmut (https://github.com/boxed/mutmut) needs pytest and changes only code
  inside functions. Some of our tests are shell scripts, and pytest
  (https://pytest.org/) cannot run them.
"""

import contextlib
import json
import os
import re
import shlex
import signal
import subprocess
import sys
import tempfile
import tokenize
from pathlib import Path

SETTINGS = Path(__file__).resolve().parent / "untested-lines"
# TODO: check tools/screen-check too. Testing one edit there takes minutes
# because the tests open a browser.
LEFT_OUT = ("tools/screen-check/",)
# For these scripts, the name of the test file does not match the name of the
# script.
OTHER_TESTS = {
    "scripts/check-commit-form.py": "scripts/tests/test-commit-message.sh",
    "scripts/untested-lines/poodle_config.py": "scripts/tests/test-check-untested-lines.py",
}
# `git diff -U0` puts the place of each change on a line such as "@@ -3,0 +4,2 @@".
CHANGE = re.compile(r"^@@ -\S+ \+(\d+)(?:,(\d+))? @@", re.MULTILINE)
# Poodle leaves out a line with either of these two marks.
MARK_WITHOUT_REASON = re.compile(r"#\s*(pragma:\s*no mutate|nomut(?!: end)(?!(: start)? - \S+ \S+ \S+))")
# If a script has no tests, this command takes their place. The check then reports
# each line that a test could check.
ALWAYS_PASSES = "true"
MAIN_BRANCH = "refs/remotes/origin/main"
NOTHING_TO_BREAK = 5
PYTHON = shlex.quote(sys.executable)


class CheckError(Exception):
    """The check could not run."""


def git(*arguments):
    done = subprocess.run(["git", *arguments], capture_output=True, text=True, check=False)
    if done.returncode != 0:
        raise CheckError(f"git {' '.join(arguments)}: {done.stderr.strip()}")

    return done.stdout


def new_scripts():
    """Lists the scripts that git does not track yet."""
    return git("ls-files", "--others", "--exclude-standard", "--", "*.py").splitlines()


def changed_scripts(base):
    names = git("diff", "--name-only", "--diff-filter=d", base, "--", "*.py").splitlines() + new_scripts()
    return [name for name in names if "/tests/" not in name and not name.startswith(LEFT_OUT)]


def changed_lines(base, script):
    if script in new_scripts():
        return list(range(1, len(Path(script).read_bytes().splitlines()) + 1))

    lines = []
    for start, count in CHANGE.findall(git("diff", "--no-ext-diff", "-U0", base, "--", script)):
        lines += range(int(start), int(start) + int(count or 1))
    return lines


def test_command(script):
    """Returns the command that runs a script's tests. If the script has no tests, the function returns `None`."""
    stem = Path(script).stem
    names = [OTHER_TESTS.get(script), f"scripts/tests/test-{stem}.py", f"scripts/tests/test-{stem}.sh"]
    for name in names:
        if name and Path(name).is_file():
            return f"{PYTHON} {shlex.quote(name)} -f" if name.endswith(".py") else f"sh {shlex.quote(name)}"

    folder = Path(script).parent / "tests"
    return f"{PYTHON} -m unittest discover -f {shlex.quote(str(folder))}" if any(folder.glob("test_*.py")) else None


def run_and_clean_up(command, environment):
    """Runs a command, and then stops every program that the command left running."""
    # An edit can make a script run forever. If a test takes too long, poodle stops
    # the test. A script that the test started keeps running.
    options = {"stdout": subprocess.PIPE, "stderr": subprocess.STDOUT, "text": True, "start_new_session": True}
    with subprocess.Popen(command, env=environment, **options) as process:
        try:
            output, _ = process.communicate()
        finally:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(process.pid, signal.SIGKILL)

    return subprocess.CompletedProcess(command, process.returncode, output)


def break_lines(script, lines, tests):
    """Runs poodle and returns the edits that no test noticed."""
    with tempfile.TemporaryDirectory() as folder:
        report = Path(folder, "report.json")
        output = Path(folder, "output.txt")
        # The copy needs a git repository of its own, because some of our scripts ask
        # git for the list of files.
        run_tests = f"git init -q . && git add . && exec {tests} > {output} 2>&1"
        settings = {
            "PYTHONPATH": str(SETTINGS),
            "UNTESTED_FOLDER": str(Path(folder, "copies")),
            "UNTESTED_LINES": json.dumps(lines),
            "UNTESTED_REPORT": str(report),
            "UNTESTED_SCRIPT": script,
            "UNTESTED_TESTS": f"sh -c {shlex.quote(run_tests)}",
        }
        # A git hook sets variables that would point the copy at the real
        # repository.
        environment = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
        done = run_and_clean_up([sys.executable, "-m", "poodle.cli"], environment | settings)
        if done.returncode == NOTHING_TO_BREAK:
            return []

        if done.returncode != 0:
            printed = output.read_text(encoding="utf-8") if output.is_file() else ""
            raise CheckError(
                f"{script}: poodle stopped. The command for the tests is `{tests}`.\n{done.stdout}\n{printed}"
            )

        return json.loads(report.read_text(encoding="utf-8"))["mutant_trials"]


def marks_without_reason(script, lines):
    with open(script, "rb") as file:
        comments = [token for token in tokenize.tokenize(file.readline) if token.type == tokenize.COMMENT]

    marked = [comment.start[0] for comment in comments if MARK_WITHOUT_REASON.search(comment.string)]
    return [line for line in marked if line in lines]


def problems_in(script, base):
    """Lists one problem for each changed line that no test checks."""
    lines = changed_lines(base, script)
    tests = test_command(script)
    advice = "this comment needs a reason. Write `# nomut - ` and then at least three words"
    problems = dict.fromkeys(marks_without_reason(script, lines), advice)
    for trial in break_lines(script, lines, tests or ALWAYS_PASSES):
        edit = trial["mutant"]
        if "Timeout" not in trial["result"]["reason_code"]:
            problems.setdefault(
                edit["lineno"], f"every test still passes after part of the line changes to `{edit['text']}`"
            )

    reports = [f"{script}:{line}: {problems[line]}" for line in sorted(problems)]
    if reports and not tests:
        reports.append(f"{script}: this script has no tests. Add scripts/tests/test-{Path(script).stem}.py.")

    return reports


def main():
    base = sys.argv[1] if len(sys.argv) > 1 else git("merge-base", MAIN_BRANCH, "HEAD").strip()
    scripts = changed_scripts(base)
    problems = [problem for script in scripts for problem in problems_in(script, base)]
    for problem in problems:
        print(problem)

    if problems:
        print(
            "For each line, add a test that fails when the line changes as shown. If you cannot, see the top of scripts/check-untested-lines.py."
        )
        return 1

    print(f"Python scripts checked: {len(scripts)}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except CheckError as error:
        sys.exit(f"check-untested-lines: {error}")
