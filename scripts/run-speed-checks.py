#!/usr/bin/env python3
"""Runs the speed benchmarks. With a commit, it also compares instruction counts.

    python3 scripts/run-speed-checks.py          check each benchmark's limit
    python3 scripts/run-speed-checks.py HEAD^    check limits, compare with HEAD^

Each benchmark fails if it takes more processor instructions than its limit. If
you give a commit, the script first makes a temporary copy of the repository. It
runs the benchmarks there on that commit's code. Each benchmark also sets a
second limit, which fails it if your code needs over 3% more instructions than
the commit's code. A benchmark that the commit does not have is only held to its
fixed limit. If the commit uses another version of Gungraun than your code, the
script compares nothing, because one Gungraun program cannot run both.

Each run saves its counts in a new folder inside the build folder. A run never
compares with the counts of an earlier run.

Gungraun (https://github.com/gungraun/gungraun) counts the instructions. A slow
computer gets the same count as a fast one.

Bencher (https://bencher.dev/) and CodSpeed (https://codspeed.io/) also compare
the results of benchmarks. Both keep the results on a server. This script needs
no server and no account.

If a benchmark fails, the script exits with status 1. If each benchmark keeps its fixed
limit, but one needs over 3% more instructions than on the commit, the status is 3.

TODO: also compare with a fixed starting point. Several changes that each add
less than 3% can add up to a large slowdown, and this script passes them all.
"""

import os
import re
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path

BENCHMARKS = (
    ("jmri-records", "mega"),
    ("alias-search", "search"),
    ("dispatchrr-inventory", "item_search"),
    ("dispatchrr-equipment", "locomotive_link"),
)
SLOWER = 3
BUILD_FOLDER = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve()


def bench(folder, build_folder, counts_folder, package, name, *options):
    """Runs one benchmark on the code in `folder`. Returns whether it passed."""
    command = ["cargo", "bench", "-p", package, "--bench", name, "--locked", "--", *options]
    # If two copies of the repository share a build folder, Cargo can run the
    # program it built from the other copy's code. To prevent that, each copy has
    # its own build folder. Gungraun saves the counts in GUNGRAUN_HOME. Both runs
    # use one GUNGRAUN_HOME folder, so the second run finds the counts of the
    # first run.
    environment = {
        **os.environ,
        "CARGO_TARGET_DIR": str(build_folder),
        "GUNGRAUN_HOME": str(counts_folder),
    }

    # The benchmarks add the 3% limit only when this variable is set.
    if "--baseline=main" in options:
        environment["COMPARE_SPEED"] = "yes"

    return subprocess.run(command, cwd=folder, env=environment, check=False).returncode == 0


@contextmanager
def copy_of(commit):
    """Makes a temporary copy of the repository with the code of `commit`."""
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run(["git", "worktree", "add", "--quiet", "--detach", folder, commit], check=True)

        try:
            yield folder
        finally:
            subprocess.run(["git", "worktree", "remove", "--force", folder], check=True)


def gungraun_versions(folder):
    lock = Path(folder, "Cargo.lock")

    if not lock.is_file():
        return []

    # Ruff (https://docs.astral.sh/ruff/) checks this file for Python
    # (https://www.python.org/) 3.10, and that version cannot read TOML
    # (https://toml.io/) files by itself.
    return re.findall(r'^name = "gungraun"\nversion = "(.*)"$', lock.read_text(encoding="utf-8"), re.MULTILINE)


def count_on(commit, counts_folder):
    """Runs the benchmarks on the code of `commit`. Returns the benchmarks that `commit` has."""
    with copy_of(commit) as folder:
        if gungraun_versions(folder) != gungraun_versions("."):
            print(f"Nothing is compared, because {commit} uses another version of Gungraun.", flush=True)
            return []

        has = [
            (package, name)
            for package, name in BENCHMARKS
            if Path(folder, "crates", package, "benches", f"{name}.rs").is_file()
        ]

        for package, name in has:
            if not bench(folder, Path(folder, "target"), counts_folder, package, name, "--save-baseline=main"):
                sys.exit(
                    f"There is nothing to compare with, because the benchmark {package} {name} failed on {commit}."
                )

    return has


def main():
    BUILD_FOLDER.mkdir(parents=True, exist_ok=True)
    counts_folder = tempfile.mkdtemp(prefix="speed-counts-", dir=BUILD_FOLDER)
    counted = count_on(sys.argv[1], counts_folder) if len(sys.argv) > 1 else []
    failed, slower = [], []

    for package, name in BENCHMARKS:
        compare = (package, name) in counted

        if compare and bench(".", BUILD_FOLDER, counts_folder, package, name, "--baseline=main"):
            continue

        # After a failed comparison, a run without the comparison shows whether the benchmark
        # keeps its fixed limit.
        if not bench(".", BUILD_FOLDER, counts_folder, package, name):
            failed.append(f"{package} {name}")
        elif compare:
            slower.append(f"{package} {name}")

    if slower:
        print(f"These benchmarks need over 3% more instructions than before: {', '.join(slower)}", file=sys.stderr)

    if failed:
        print(f"These benchmarks ran too many instructions or did not run: {', '.join(failed)}", file=sys.stderr)
        return 1

    return SLOWER if slower else 0


if __name__ == "__main__":
    sys.exit(main())
