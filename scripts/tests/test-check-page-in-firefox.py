#!/usr/bin/env python3
"""Tests scripts/check-page-in-firefox.py on a throwaway repository with pretend tools.

To run the tests from the repository root:

    python3 scripts/tests/test-check-page-in-firefox.py

The tests run a pretend version of the screen checker and of these programs: curl
(https://curl.se/), Cargo (https://doc.rust-lang.org/cargo/), npm
(https://www.npmjs.com/), dx (https://dioxuslabs.com/), pip (https://pip.pypa.io/), and
Playwright (https://playwright.dev/). The tests in the class `ThisRepository`
read this repository, and they fail if ci.yml or Cargo.lock no longer has the text that the
script looks for.
"""

import contextlib
import hashlib
import importlib.util
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/check-page-in-firefox.py"


def load(path):
    spec = importlib.util.spec_from_file_location(path.stem.replace("-", "_"), path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


firefox = load(SCRIPT)
pick_checks = load(ROOT / "scripts/pick-checks.py")

# Each pretend tool writes its name to the file $LOG.
CURL = """#!/bin/sh
echo "curl $*" >>"$LOG"
while [ "$1" != -o ]; do shift; done
cp "$IMAGE/${3##*:}" "$2"
"""
TOOL = """#!/bin/sh
echo "${0##*/} $* git=${GIT_EDITOR:-unset}" >>"$LOG"
[ "$1" != "$FAIL" ]
"""
FONT = """import os, playwright
def roboto_file():
    if os.environ["FAIL"] == "font":
        raise OSError("no font")
    with open(os.environ["LOG"], "a") as log:
        print("font", file=log)
"""
INSTALL_DX = """cat >"$1/dx" <<'EOF'
#!/bin/sh
echo "dx downloads=$NO_DOWNLOADS telemetry=$TELEMETRY git=${GIT_EDITOR:-unset} $(cat crates/page.txt)" >>"$LOG"
grep -q broken crates/page.txt && echo "the page does not build" >&2 && exit 1
mkdir -p target/dx/dispatchrr-web/release/web/public
cp crates/page.txt target/dx/dispatchrr-web/release/web/public/index.html
EOF
chmod +x "$1/dx"
"""
# The pretend Playwright is there only after the pretend pip has run.
PIP = """import os, shutil, sys
with open(os.environ["LOG"], "a") as log:
    print("pip", *sys.argv[1:], file=log)
target = sys.argv[sys.argv.index("--target") + 1]
shutil.copytree(os.path.join(os.environ["PYTHONPATH"], "../playwright"), target + "/playwright")
"""
PLAYWRIGHT = """import os, sys
with open(os.environ["LOG"], "a") as log:
    print("playwright", *sys.argv[1:], file=log)
"""
# The pretend screen checker reads the page and the two answers of the server. It picks
# its exit status from the text of the page.
CHECKER = """import os, sys, urllib.request
import playwright
assert "firefox-check" in playwright.__file__
def read(path):
    return urllib.request.urlopen(sys.argv[1] + path).read().decode().strip()
page = read("")
print("The checker looks at the page.", flush=True)
browser = os.listdir(os.environ["PLAYWRIGHT_BROWSERS_PATH"])
fonts = os.path.exists(os.environ["FONTCONFIG_FILE"])
lint = os.path.exists("tools/screen-check/lint/node_modules/axe")
with open(os.environ["LOG"], "a") as log:
    print("checker", read("api/v0/equipment/items"), read("api/v0/layout/backup"), file=log)
    print("checker", browser, fonts, lint, os.environ.get("GIT_EDITOR"), file=log)
    print("options", *sys.argv[2:], file=log)
sys.exit(1 if "covered" in page else 2 if "stuck" in page else 0)
"""
PICK = """import os, sys
with open(os.environ["LOG"], "a") as log:
    print("pick", *sys.argv[1:], file=log)
print("skip_speed=true")
print("skip_web_page_build=" + os.environ["SKIP_PAGE"])
"""
# This program starts the script as if the computer had Ubuntu (https://ubuntu.com/).
START = """import os, platform, runpy, sys
platform.freedesktop_os_release = lambda: {{"ID": "ubuntu", "VERSION_ID": "24.04"}}
platform.machine = lambda: "x86_64"
os.geteuid = lambda: {user}
sys.argv = [{script!r}]
runpy.run_path({script!r}, run_name="__main__")
"""
LOCK = 'name = "wasm-bindgen"\nversion = "0.2.1"\n'


def digest_of(data):
    return hashlib.sha256(data).hexdigest()


@unittest.skipUnless(sys.platform == "linux", "the script runs only on Ubuntu (https://ubuntu.com/)")
class CheckPageInFirefox(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = Path(folder.name).resolve()
        self.clone = self.top / "clone"
        self.log = self.top / "log"
        # If PYTHONUNBUFFERED were set, the tests could not catch a message that the
        # script prints after the output of a tool instead of before it.
        left_out = ("GIT_", "PRE_COMMIT_", "PYTHONUNBUFFERED")
        kept = {name: value for name, value in os.environ.items() if not name.startswith(left_out)}
        settings = {
            "PATH": f"{self.top / 'tools'}:{kept['PATH']}",
            "PYTHONPATH": str(self.top / "packages"),
            "LOG": str(self.log),
            "IMAGE": str(self.top / "image"),
            "SKIP_PAGE": "false",
            "FAIL": "nothing",
            "GIT_EDITOR": "set-by-a-hook",
        }
        environment = mock.patch.dict(os.environ, kept | settings, clear=True)
        environment.start()
        self.addCleanup(environment.stop)
        self.addCleanup(os.chdir, Path.cwd())
        self.write("tools/curl", CURL, program=True)
        self.write("tools/cargo", TOOL, program=True)
        self.write("tools/npm", TOOL, program=True)
        # Without __init__.py, Python (https://www.python.org/) would run the real pip and
        # the real Playwright, and the test would install packages on your computer.
        self.write("packages/pip/__init__.py", "")
        self.write("packages/pip/__main__.py", PIP)
        self.write("playwright/__init__.py", "")
        self.write("playwright/__main__.py", PLAYWRIGHT)
        self.make_clone(self.make_image())

    def write(self, name, text, program=False):
        path = self.top / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        if program:
            path.chmod(0o755)

    def make_image(self):
        """Makes a pretend container image and returns its digest."""
        (self.top / "image").mkdir()
        layer = io.BytesIO()
        with tarfile.open(fileobj=layer, mode="w:gz") as archive:
            for browser in ("firefox-7", "webkit-7"):
                archive.addfile(tarfile.TarInfo(f"ms-playwright/{browser}/program"))

        big = self.add_part(layer.getvalue())
        layers = [{"size": 1, "digest": "sha256:0"}, {"size": 9, "digest": big}, {"size": 2, "digest": "sha256:0"}]
        amd64 = self.add_part(json.dumps({"layers": layers}).encode())
        images = [
            {"platform": {"architecture": "arm64"}, "digest": "sha256:0"},
            {"platform": {"architecture": "amd64"}, "digest": amd64},
        ]
        return self.add_part(json.dumps({"manifests": images}).encode())

    def add_part(self, data):
        (self.top / "image" / digest_of(data)).write_bytes(data)
        return f"sha256:{digest_of(data)}"

    def make_clone(self, digest):
        self.git("init", "-q", "-b", "main", str(self.clone), folder=self.top)
        image = f"image: mcr.microsoft.com/playwright/python:v1-noble@{digest}\n"
        self.write("clone/.github/workflows/ci.yml", image)
        self.write("clone/.gitignore", "target/\nnode_modules/\n")
        self.write("clone/Cargo.lock", LOCK)
        self.write("clone/crates/page.txt", "a good page")
        self.write("clone/crates/dispatchrr-inventory/tests/made-up-list.json", "cars")
        self.write("clone/crates/dispatchrr-core/tests/made-up-backup-state.json", "backup")
        self.write("clone/scripts/install-dx.sh", INSTALL_DX)
        self.write("clone/scripts/page-fonts.conf", "")
        self.write("clone/scripts/pick-checks.py", PICK)
        self.write("clone/tools/screen-check/check.py", CHECKER)
        self.write("clone/tools/screen-check/screencheck/phone_font.py", FONT)
        self.write("clone/tools/screen-check/requirements.txt", "playwright==1")
        self.write("clone/tools/screen-check/lint/package.json", "{}")
        self.write("clone/tools/screen-check/lint/node_modules/axe", "")
        self.commit()
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")

    def git(self, *arguments, folder=None):
        who = ("-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "core.hooksPath=/dev/null")
        done = subprocess.run(
            ["git", *who, *arguments], cwd=folder or self.clone, capture_output=True, text=True, check=True
        )
        return done.stdout.strip()

    def commit(self):
        self.git("add", "--all")
        self.git("commit", "-q", "-m", "A change")

    def check(self, *options, right_computer=True):
        """Runs the script. Returns what it printed and what the pretend tools logged."""
        self.log.write_text("", encoding="utf-8")
        os.chdir(self.clone / "crates")
        printed = io.StringIO()
        computer = mock.patch.object(firefox, "refuse_other_computers") if right_computer else contextlib.nullcontext()
        with (
            computer,
            mock.patch.object(sys, "argv", ["check-page-in-firefox.py", *options]),
            contextlib.redirect_stdout(printed),
        ):
            firefox.main()

        return printed.getvalue(), self.log.read_text(encoding="utf-8")

    def test_the_first_run_sets_up_the_tools_and_checks_the_page(self):
        printed, log = self.check()
        self.assertIn("Setting up Firefox", printed)
        self.assertEqual(len(re.findall(r"curl -sSfL --retry 3 -H Accept: \S+oci\S+ ", log)), 3)
        self.assertRegex(log, r"pip install --quiet --target \S+ -r \S+/files/tools/screen-check/requirements\.txt\n")
        self.assertIn("playwright install-deps firefox\n", log)
        self.assertRegex(log, r"npm install --no-audit --no-fund --prefix \S+ esbuild@\S+ binaryen@\S+ ")
        self.assertRegex(log, r"cargo install --locked --root \S+ wasm-bindgen-cli --version 0\.2\.1 git=unset\n")
        self.assertIn(
            "cargo fetch --locked git=unset\nfont\ndx downloads=1 telemetry=false git=unset a good page\n", log
        )
        self.assertIn("checker cars backup\n", log)
        self.assertIn("checker ['firefox-7'] True True None\n", log)
        self.assertRegex(log, r"options --browser firefox .*--widths 320,1280 --themes light\n")
        self.assertFalse(list(self.clone.glob("target/firefox-check/tools/layer.tgz")))

    def test_the_same_files_are_checked_only_once(self):
        self.check()
        self.write("clone/README.md", "This file is not part of the page.")
        self.commit()
        printed, log = self.check()
        self.assertIn("already passed", printed)
        self.assertEqual(log, "")

    def test_a_dry_run_changes_nothing(self):
        printed, log = self.check("--dry-run")
        self.assertIn("would build the web page", printed)
        self.assertEqual(log, "")
        self.assertFalse((self.clone / "target").exists())

    def test_a_changed_page_is_checked_with_the_same_tools(self):
        self.check()
        self.write("clone/crates/page.txt", "a better page")
        self.git("add", "--all")
        printed, log = self.check()
        self.assertNotIn("Setting up Firefox", printed)
        self.assertNotIn("curl", log)
        self.assertIn("a better page", log)

    def test_a_new_version_sets_up_the_tools_again(self):
        self.check()
        changes = (
            ("Cargo.lock", LOCK.replace("0.2.1", "0.2.2"), "--version 0.2.2"),
            ("scripts/install-dx.sh", INSTALL_DX.replace("dx downloads", "new dx downloads"), "new dx downloads"),
            ("tools/screen-check/requirements.txt", "playwright==2", "pip install"),
        )
        for name, text, expected in changes:
            with self.subTest(name):
                self.write(f"clone/{name}", text)
                self.git("add", "--all")
                printed, log = self.check()
                self.assertIn("Setting up Firefox", printed)
                self.assertIn(expected, log)

        self.write("clone/crates/page.txt", "a better page")
        self.git("add", "--all")
        with mock.patch.object(firefox, "NODE_TOOLS", ("esbuild@2",)):
            _, log = self.check()

        self.assertIn(" esbuild@2 ", log)

    def test_the_setup_uses_the_staged_files(self):
        self.write("clone/scripts/install-dx.sh", "exit 1")
        _, log = self.check()
        self.assertIn("a good page", log)

    def test_a_failed_download_is_not_a_problem_on_the_page(self):
        for failure in ("fetch", "font"):
            with self.subTest(failure), mock.patch.dict(os.environ, {"FAIL": failure}):
                done = self.run_script(user=0)
                self.assertEqual(done.returncode, 0)
                self.assertIn("The page was not checked in Firefox", done.stdout)
                self.assertNotIn("The checker looks at the page", done.stdout)

    def test_a_second_run_says_that_it_waits_for_the_first(self):
        place = self.clone / "target/firefox-check"
        place.mkdir(parents=True)
        # The first run holds the lock until the test closes the input of `cat`.
        holder = ["flock", str(place / "lock"), "sh", "-c", "echo; timeout 60 cat"]
        second_run = self.program(user=0)
        with subprocess.Popen(holder, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as first:
            first.stdout.readline()
            with subprocess.Popen(second_run, cwd=self.clone, stdout=subprocess.PIPE, text=True) as second:
                self.assertIn("Another run is checking the page", second.stdout.readline())
                # If the second run did not wait, it would end in less than a second.
                with self.assertRaises(subprocess.TimeoutExpired):
                    second.wait(timeout=2)

                self.assertIsNone(first.poll())
                first.stdin.close()
                self.assertIn("Setting up", second.stdout.read())

        self.assertEqual(second.returncode, 0)

    def test_a_problem_on_the_page_is_reported_each_time(self):
        self.write("clone/crates/page.txt", "a covered button")
        self.git("add", "--all")
        for _ in range(2):
            with self.assertRaisesRegex(firefox.Problem, "found the problems above in Firefox"):
                self.check()

    def test_before_a_push_the_last_commit_is_checked(self):
        self.write("clone/crates/page.txt", "a covered button")
        self.git("add", "--all")
        _, log = self.check("--before-push")
        self.assertIn("a good page", log)
        self.assertIn(f"pick {self.git('rev-parse', 'origin/main')}\n", log)

    def test_before_a_push_of_another_branch_that_branch_is_checked(self):
        self.git("switch", "-q", "-c", "other")
        self.write("clone/crates/page.txt", "a covered button")
        self.commit()
        self.git("switch", "-q", "main")
        pushed = {"PRE_COMMIT_TO_REF": self.git("rev-parse", "other"), "SKIP_PAGE": "true"}
        with mock.patch.dict(os.environ, pushed), self.assertRaises(firefox.Problem):
            self.check("--before-push")

    def test_before_a_push_a_branch_that_cannot_change_the_page_is_not_checked(self):
        with mock.patch.dict(os.environ, {"SKIP_PAGE": "true"}):
            printed, log = self.check("--before-push")
            explained, _ = self.check("--before-push", "--dry-run")

        self.assertEqual(printed, "")
        self.assertIn("would not check it", explained)
        self.assertTrue(log.startswith("pick"))
        self.assertNotIn("dx", log)

    def test_without_a_main_branch_the_page_is_checked(self):
        self.git("update-ref", "-d", "refs/remotes/origin/main")
        _, log = self.check("--before-push")
        self.assertIn("pick \n", log)
        self.assertIn("checker cars backup\n", log)

    def assert_not_passed(self, page, error, reason):
        """Checks the page twice, because the second run would pass if the first run had wrongly saved a record."""
        self.write("clone/crates/page.txt", page)
        self.git("add", "--all")
        for _ in range(2):
            with self.assertRaisesRegex(error, reason):
                self.check()

    def test_a_page_that_does_not_build_leaves_no_record(self):
        self.assert_not_passed("a broken page", firefox.Problem, "dx bundle .*failed:\nthe page does not build")

    def test_a_checker_that_stops_early_leaves_no_record(self):
        self.assert_not_passed("a stuck page", firefox.Problem, "status 2")

    def test_without_the_tools_of_the_checker_the_script_names_the_command(self):
        self.check()
        shutil.rmtree(self.clone / "tools/screen-check/lint/node_modules")
        self.assert_not_passed("a new page", firefox.NotChecked, "npm ci --prefix tools/screen-check/lint")

    def test_a_damaged_download_is_refused(self):
        for part in (self.top / "image").iterdir():
            part.write_bytes(part.read_bytes() + b" ")

        with self.assertRaisesRegex(firefox.NotChecked, "does not have the expected SHA-256"):
            self.check()

    def test_a_missing_tool_is_reported(self):
        with self.assertRaisesRegex(firefox.NotChecked, "no-such-tool"):
            firefox.run("no-such-tool", "--help")

    def test_the_setup_runs_only_on_the_right_computer(self):
        ubuntu = {"ID": "ubuntu", "VERSION_ID": "24.04"}
        cases = (
            (ubuntu, "x86_64", 0, True),
            (ubuntu | {"VERSION_ID": "26.04"}, "x86_64", 0, False),
            ({"ID": "arch"}, "x86_64", 0, False),
            (ubuntu, "aarch64", 0, False),
            (ubuntu, "x86_64", 1000, False),
        )
        for system, machine, user, right in cases:
            with (
                self.subTest(system=system, machine=machine, user=user),
                mock.patch.object(firefox.sys, "platform", "linux"),
                mock.patch.object(firefox.platform, "freedesktop_os_release", return_value=system),
                mock.patch.object(firefox.platform, "machine", return_value=machine),
                mock.patch.object(firefox.os, "geteuid", return_value=user),
            ):
                if right:
                    firefox.refuse_other_computers()
                    continue

                with self.assertRaisesRegex(firefox.NotChecked, r"Ubuntu 24\.04"):
                    self.check(right_computer=False)

    def program(self, user):
        """Returns the command that starts the script on a pretend computer where the user has this user ID."""
        return [sys.executable, "-c", START.format(user=user, script=str(SCRIPT))]

    def run_script(self, user):
        return subprocess.run(self.program(user), cwd=self.clone, capture_output=True, text=True, check=False)

    def test_only_a_problem_on_the_page_stops_the_push(self):
        self.write("clone/crates/page.txt", "a covered button")
        self.git("add", "--all")
        found = self.run_script(user=0)
        self.assertEqual(found.returncode, 1)
        self.assertRegex(found.stdout, r"(?s)^Setting up .*Checking the web page .*The checker looks at the page")
        self.assertIn("found the problems above in Firefox", found.stderr)
        not_checked = self.run_script(user=1000)
        self.assertEqual(not_checked.returncode, 0)
        self.assertIn("The page was not checked in Firefox, because the setup works only for", not_checked.stdout)


class ThisRepository(unittest.TestCase):
    def test_a_change_to_any_file_of_the_page_starts_the_check_again(self):
        # The job web-page-build also runs these two scripts, but they cannot change the page.
        not_on_the_page = {"scripts/check-opened-files.py", "scripts/pick-checks.py"}
        for patterns, checks in pick_checks.READERS:
            for pattern in set(patterns) - not_on_the_page if "web-page-build" in checks else ():
                path = Path(pattern.removesuffix("/*"))
                with self.subTest(pattern):
                    self.assertTrue(any(path.is_relative_to(listed) for listed in firefox.PAGE_FILES))

    def test_the_script_checks_the_page_as_ci_yml_does(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        command = re.search(r"check\.py http://127\.0\.0\.1:8080/ (.+)", workflow)[1]
        on_github = command.replace('"$BROWSER"', "firefox").split()
        # The script leaves out the limit on the loading time, because only Chromium
        # (https://www.chromium.org/) can measure that time.
        limit = on_github.index("--load-budget")
        del on_github[limit : limit + 2]
        fewer = firefox.CHECK_OPTIONS.index("--widths")
        self.assertEqual(sorted(firefox.CHECK_OPTIONS[:fewer]), sorted(on_github))
        for address, answer in firefox.ANSWERS.items():
            self.assertIn(f"install -D {answer} web-page/{address}\n", workflow)

    def test_the_versions_are_found(self):
        self.assertTrue(firefox.IMAGE.search((ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")))
        self.assertTrue(firefox.WASM_BINDGEN.search((ROOT / "Cargo.lock").read_text(encoding="utf-8")))


if __name__ == "__main__":
    unittest.main()
