#!/usr/bin/env python3
"""Checks that your computer is ready for scripts/run-checks.sh.

The script looks for every tool that you have to install yourself, and it
checks how much disk space is free. scripts/run-checks.sh starts this script
first, so that you learn about a missing tool before a slow check starts.
To run the script by hand, use this command in the repository root:

    python3 scripts/check-tools.py

If a tool is missing or too little disk space is free, the script prints what to
do and exits with status 1. If you cannot install a tool, you can still run the
checks that do not need it. To do that, set the variable SKIP to check-tools and
the names of the checks that need the tool. For example, if you do not have
lychee (https://lychee.cli.rs/), run this command:

    SKIP=check-tools,lychee sh scripts/run-checks.sh

We do not use mise (https://mise.jdx.dev/) or Nix (https://nixos.org/) to install
the tools, because you would first have to install one of those two.

"""

import importlib.metadata
import os
import shutil
import sys
from pathlib import Path

# The checks run these tools. Beside each tool is the command that installs it or
# the page that explains how to install it. pre-commit installs the other tools
# when it first needs them.
COMMANDS = {
    "cargo": "https://rustup.rs/",
    "cargo-deny": "cargo install --locked cargo-deny",
    "cargo-hack": "cargo install --locked cargo-hack",
    "cargo-machete": "cargo install --locked cargo-machete",
    "cargo-mutants": "cargo install --locked cargo-mutants",
    "cargo-nextest": "cargo install --locked cargo-nextest",
    "rustloc": "cargo install rustloc@0.29.0 --locked",
    "zizmor": "cargo install --locked zizmor",
    "lychee": "cargo install --locked lychee",
    "actionlint": "https://github.com/rhysd/actionlint/blob/main/docs/install.md",
    "gitleaks": "https://github.com/gitleaks/gitleaks",
    "npx": "https://nodejs.org/",
    "vulture": "pip install -r tools/requirements-dev.txt",
}
PACKAGES = Path("tools/requirements-dev.txt")
NODE_FOLDER = Path("tools/screen-check/lint")

# The first full run fills the build folder with about 14 GB. A later run adds
# much less to that folder. But the mutation tests still need room to build their
# own copy of the code. We guessed that 5 GB is enough for a later run.
FIRST_RUN_GB = 15
LATER_RUN_GB = 5


def missing_commands():
    return [
        f"The command {name} is missing. Here is how to install it: {how}"
        for name, how in COMMANDS.items()
        if not shutil.which(name)
    ]


def missing_packages():
    missing = []
    for line in PACKAGES.read_text(encoding="utf-8").split():
        name = line.partition("==")[0]
        # pipx (https://pipx.pypa.io/) installs a program such as pre-commit in a
        # folder where this script cannot see the package. The checks need only
        # the command.
        if shutil.which(name):
            continue

        try:
            importlib.metadata.version(name)
        except importlib.metadata.PackageNotFoundError:
            missing.append(name)

    if not missing:
        return []

    return [f"These Python packages are missing: {', '.join(missing)}. To install them, run: pip install -r {PACKAGES}"]


def missing_node_packages():
    # npm writes this file at the end of an installation.
    if (NODE_FOLDER / "node_modules/.package-lock.json").is_file():
        return []

    return [f"The Node packages are missing. To install them, run: npm ci --prefix {NODE_FOLDER}"]


def missing_space():
    build_folder = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    needed = LATER_RUN_GB if (build_folder / "debug").is_dir() else FIRST_RUN_GB
    free = shutil.disk_usage(build_folder if build_folder.is_dir() else ".").free / 1e9
    if free >= needed:
        return []

    problem = f"Only {free:.1f} GB of disk space is free, and the checks can need {needed} GB."
    return [
        f"{problem} Delete files that you do not need. For example, `cargo clean` deletes the build folder of this clone."
    ]


def main():
    problems = missing_commands() + missing_packages() + missing_node_packages() + missing_space()
    for problem in problems:
        print(problem)

    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
