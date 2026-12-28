#!/usr/bin/env python3
"""Tests check-rust-versions-needed.py on throwaway workspaces.

The test needs cargo-msrv (https://github.com/foresterre/cargo-msrv). The test
installs old versions of Rust (https://www.rust-lang.org/) with rustup
(https://rustup.rs/).
Run it from the repository root:

    python3 scripts/tests/test-check-rust-versions-needed.py
"""

import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

CHECK = Path(__file__).resolve().parents[1] / "check-rust-versions-needed.py"

# Rust 1.88 was the first Rust to allow a `let` in a chain of conditions. Such a
# chain needs the 2024 edition.
NEEDS_1_88 = "pub fn f(a: Option<u8>) { if let Some(b) = a && b > 0 {} }\n"
NEEDS_NOTHING = "pub fn f() {}\n"

# The check runs this program in place of cargo. The program counts the
# searches. `FAILURES` is the number of searches that fail. Every later search
# works. `REASON` is the reason that each failed search prints. The program
# passes every other command to the real cargo.
STAND_IN = """#!/bin/sh
if [ "$1" = msrv ]; then
    echo search >> "$SEARCHES"
    if [ "$(wc -l < "$SEARCHES")" -le "$FAILURES" ]; then
        printf '{"type":"terminate_with_failure","reason":{"description":"%s"}}\\n' "$REASON" >&2
        exit 1
    fi
fi
exec "$REAL_CARGO" "$@"
"""


def write_crate(root, name, code, depends_on=""):
    crate = root / "crates" / name
    (crate / "src").mkdir(parents=True)
    dependency = f'{depends_on} = {{ path = "../{depends_on}" }}\n' if depends_on else ""
    manifest = f'[package]\nname = "{name}"\nedition = "2024"\nrust-version = "1.88"\n\n[dependencies]\n{dependency}'
    (crate / "Cargo.toml").write_text(manifest, encoding="utf-8")
    (crate / "src" / "lib.rs").write_text(code, encoding="utf-8")


class CheckRustVersionsNeeded(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "Cargo.toml").write_text('[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n', encoding="utf-8")

    def check(self, *options, environment=()):
        subprocess.run(["cargo", "generate-lockfile"], cwd=self.root, check=True, capture_output=True)
        return subprocess.run(
            [sys.executable, CHECK, *options],
            cwd=self.root,
            env={**os.environ, **dict(environment)},
            capture_output=True,
            text=True,
            check=False,
        )

    def test_a_number_that_can_be_lower_is_reported_with_the_lowest_that_works(self):
        write_crate(self.root, "roster", NEEDS_NOTHING)
        manifest = self.root / "crates" / "roster" / "Cargo.toml"
        before = manifest.read_text(encoding="utf-8")

        said = self.check()

        self.assertEqual(said.returncode, 1, said.stderr)
        self.assertIn(
            'crates/roster/Cargo.toml: `rust-version` is "1.88". The crate builds with Rust 1.85. Set `rust-version` to "1.85".',
            said.stdout,
        )
        self.assertEqual(manifest.read_text(encoding="utf-8"), before)

    def test_a_dry_run_lists_the_searches(self):
        write_crate(self.root, "roster", NEEDS_NOTHING)

        said = self.check("--dry-run")

        self.assertEqual(said.returncode, 0, said.stderr)
        self.assertEqual(said.stdout, "roster: would search from 1.85 to 1.88\n")

    def test_a_number_that_the_code_needs_is_accepted(self):
        write_crate(self.root, "roster", NEEDS_1_88)

        said = self.check()

        self.assertEqual(said.returncode, 0, said.stdout + said.stderr)

    def test_a_number_that_only_the_windows_code_needs_is_accepted(self):
        write_crate(self.root, "roster", f"#[cfg(windows)]\n{NEEDS_1_88}")

        said = self.check()

        self.assertEqual(said.returncode, 0, said.stdout + said.stderr)

    def test_a_number_that_a_dependency_needs_is_accepted(self):
        write_crate(self.root, "cars", NEEDS_1_88)
        write_crate(self.root, "roster", NEEDS_NOTHING, depends_on="cars")

        said = self.check()

        self.assertEqual(said.returncode, 0, said.stdout + said.stderr)

    # GitHub (https://github.com/) runs the check with this setting.
    def test_a_warning_does_not_count_as_needing_a_newer_rust(self):
        write_crate(self.root, "roster", "pub fn f() { let unused = 1; }\n")

        said = self.check(environment={"RUSTFLAGS": "-D warnings"})

        self.assertEqual(said.returncode, 1, said.stdout + said.stderr)

    def test_a_crate_that_does_not_build_at_all_stops_the_check(self):
        write_crate(self.root, "roster", "pub fn f() -> u8 { true }\n")

        said = self.check()

        self.assertEqual(said.returncode, 2, said.stdout + said.stderr)
        self.assertIn("mismatched types", said.stderr)
        self.assertIn("Unable to find a Minimum Supported Rust Version", said.stderr)

    # cargo-msrv downloads the list of Rust releases and keeps a copy in a cache
    # folder. The variable `XDG_CACHE_HOME` moves that folder only on Linux.
    @unittest.skipUnless(sys.platform == "linux", "this test can use an empty cache folder only on Linux")
    def test_a_failed_download_is_reported_with_its_reason(self):
        write_crate(self.root, "roster", NEEDS_NOTHING)
        # To make the download fail, the test sends it to port 9, where nothing
        # listens.
        offline = {"XDG_CACHE_HOME": str(self.root / "cache"), "ALL_PROXY": "http://127.0.0.1:9"}

        said = self.check("--first-wait", "0", environment=offline)

        self.assertEqual(said.returncode, 2, said.stdout + said.stderr)
        self.assertIn("the script cannot tell", said.stderr)
        self.assertIn("Connection refused", said.stderr)
        self.assertEqual(said.stderr.count("Seconds until the next try"), 3, said.stderr)

    def check_with_failed_searches(self, failures, reason, first_wait="1"):
        """Runs the check and makes its first searches fail. Returns its result and the number of searches."""
        write_crate(self.root, "roster", NEEDS_NOTHING)
        programs = self.root / "programs"
        programs.mkdir()
        stand_in = programs / "cargo"
        stand_in.write_text(STAND_IN, encoding="utf-8")
        stand_in.chmod(0o755)
        searches = self.root / "searches"

        said = self.check(
            "--first-wait",
            first_wait,
            environment={
                "PATH": f"{programs}{os.pathsep}{os.environ['PATH']}",
                "REAL_CARGO": shutil.which("cargo"),
                "SEARCHES": str(searches),
                "FAILURES": str(failures),
                "REASON": reason,
            },
        )
        return said, len(searches.read_text(encoding="utf-8").splitlines())

    @unittest.skipIf(sys.platform == "win32", "Windows cannot run the shell script that takes the place of cargo")
    def test_after_two_failed_downloads_the_check_still_finds_the_answer(self):
        started = time.monotonic()

        said, searches = self.check_with_failed_searches(2, "HTTP error: http status: 503")

        # The script waits one second after the first failed search and three
        # seconds after the second failed search.
        self.assertGreaterEqual(time.monotonic() - started, 4)

        self.assertEqual(said.returncode, 1, said.stdout + said.stderr)
        self.assertIn("The crate builds with Rust 1.85.", said.stdout)
        self.assertIn("HTTP error: http status: 503", said.stderr)
        self.assertIn("Seconds until the next try: 1\n", said.stderr)
        self.assertIn("Seconds until the next try: 3\n", said.stderr)
        # The first and second search fail. The third search is for Linux, and
        # the last search is for Windows.
        self.assertEqual(searches, 4)

    @unittest.skipIf(sys.platform == "win32", "Windows cannot run the shell script that takes the place of cargo")
    def test_after_four_failed_downloads_the_check_fails(self):
        said, searches = self.check_with_failed_searches(4, "HTTP error: http status: 503", first_wait="0")

        self.assertEqual(said.returncode, 2, said.stdout + said.stderr)
        self.assertIn("the script cannot tell", said.stderr)
        self.assertEqual(said.stderr.count("Seconds until the next try"), 3, said.stderr)
        self.assertEqual(searches, 4)

    @unittest.skipIf(sys.platform == "win32", "Windows cannot run the shell script that takes the place of cargo")
    def test_any_other_failure_stops_the_check_at_once(self):
        said, searches = self.check_with_failed_searches(1, "Unable to read a file about an HTTP error: gone")

        self.assertEqual(said.returncode, 2, said.stdout + said.stderr)
        self.assertIn("Unable to read a file", said.stderr)
        self.assertNotIn("Seconds until the next try", said.stderr)
        self.assertEqual(searches, 1)

    def test_a_number_that_only_the_browser_code_needs_is_accepted(self):
        write_crate(self.root, "cars", f'#[cfg(target_arch = "wasm32")]\n{NEEDS_1_88}')
        write_crate(self.root, "dispatchrr-web", NEEDS_NOTHING, depends_on="cars")

        said = self.check()

        self.assertEqual(said.returncode, 0, said.stdout + said.stderr)

    def test_one_run_reports_a_crate_and_the_crate_that_depends_on_it(self):
        write_crate(self.root, "cars", NEEDS_NOTHING)
        write_crate(self.root, "roster", NEEDS_NOTHING, depends_on="cars")

        said = self.check()

        self.assertIn("crates/cars/Cargo.toml", said.stdout, said.stderr)
        self.assertIn("crates/roster/Cargo.toml", said.stdout, said.stderr)

    # Cargo refuses a crate whose `rust-version` is lower than the number of a
    # crate that it depends on. The tests of `cars` need 1.88.
    def test_a_crate_is_not_told_to_go_below_a_crate_that_it_depends_on(self):
        write_crate(self.root, "cars", NEEDS_NOTHING)
        tests = self.root / "crates" / "cars" / "tests"
        tests.mkdir()
        (tests / "chain.rs").write_text(NEEDS_1_88, encoding="utf-8")
        write_crate(self.root, "roster", NEEDS_NOTHING, depends_on="cars")

        said = self.check()

        self.assertEqual(said.returncode, 0, said.stdout + said.stderr)


if __name__ == "__main__":
    unittest.main()
