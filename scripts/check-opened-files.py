#!/usr/bin/env python3
"""Finds files that a job reads, although a change to them would not start the job.

    python3 scripts/check-opened-files.py start [--dry-run]
    python3 scripts/check-opened-files.py compare CHECK [--without-crates]
    python3 scripts/check-opened-files.py compare-paths WORKFLOW [--tested-elsewhere FILE]

On GitHub (https://github.com/), a pull request skips each job that it cannot affect.
The tables in scripts/pick-checks.py name the checks that read each file, and some
workflows list their files under `paths:`. If a job reads a file that is missing
there, a change to that file can break the main branch.

A job runs this script twice. The command `start` marks every file of the repository
as unread. Then the job does its work. At the end, one of the other two commands looks
up which files the job has read since then:

- `compare` looks for these files in the tables. CHECK is a name from the tables, such
  as `tools-lint`. To find out which crates a job builds, the command asks Cargo
  (https://doc.rust-lang.org/cargo/). In a job that has no Cargo, add
  `--without-crates`, and the command leaves out every file in crates/.
- `compare-paths` looks for these files under `paths:`. WORKFLOW is the path of the
  workflow file. If another check already tests a file whenever it changes, name the
  file after `--tested-elsewhere`.

If a file is missing, the script names it and exits with status 1.

Linux saves the time when a program last read a file. `start` sets that time to a day
in 1970, and the next program that reads the file changes the time. The job
does not get slower. strace (https://strace.io/) and fatrace
(https://github.com/martinpitt/fatrace) also list the files that a program opens.
strace has to start every command of the job itself, and fatrace needs administrator
rights. The script does not work on a disk that is mounted with the option `noatime`,
because Linux then does not save the time. On such a disk, `start` fails.

`start` also sets git's setting `core.trustctime` to false in this clone. If you try the
script on your own computer, `git config --unset core.trustctime` undoes that. With
`--dry-run`, `start` only prints what it would change.

The script cannot see the files that a job reads from a copy. For example, the job
`container` copies our files into a container image and builds the program there. The
job `rust-version-not-too-high` copies the whole repository, so every file counts as
read.

The script finds `paths:` with a pattern, because PyYAML (https://pyyaml.org/) is not
installed in the containers that some jobs run in.
"""

import argparse
import importlib.util
import os
import re
import subprocess
import sys
import time
from fnmatch import fnmatchcase
from pathlib import Path

UNREAD = 24 * 60 * 60  # nomut - any time long ago works

# Many programs read these files, and a change to one of them rarely changes the result
# of a check. Programs that walk through a folder read .gitignore and .ignore to find out
# which files to leave out. git reads .gitmodules. Cargo reads the Cargo.toml of every
# crate, even if it builds only one of them.
READ_BY_MANY_PROGRAMS = (".gitignore", ".gitmodules", "*/.gitignore", "*/.ignore", "crates/*/Cargo.toml")


def load_pick_checks():
    spec = importlib.util.spec_from_file_location("pick_checks", Path(__file__).with_name("pick-checks.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def tracked_files():
    """Returns the files that git tracks. It skips links and submodules."""
    listed = subprocess.run(["git", "ls-files", "-z"], capture_output=True, encoding="utf-8", check=True)
    return [file for file in listed.stdout.split("\0")[:-1] if os.path.isfile(file) and not os.path.islink(file)]


def mark_as_unread(files):
    for file in files:
        # If the time of the last edit were rounded, the file would look new to git.
        os.utime(file, ns=(UNREAD * 10**9, os.stat(file).st_mtime_ns))


def read_since_mark(files):
    """Returns the files that a program has read. It leaves out the files in READ_BY_MANY_PROGRAMS."""
    read = [file for file in files if os.stat(file).st_atime != UNREAD]
    return [file for file in read if not any(fnmatchcase(file, pattern) for pattern in READ_BY_MANY_PROGRAMS)]


def files_read():
    """Returns the files that a program has read since the command `start`."""
    files = tracked_files()
    if all(os.stat(file).st_atime != UNREAD for file in files):
        sys.exit("Every file counts as read. Run `python3 scripts/check-opened-files.py start` before the job's work.")

    return read_since_mark(files)


def start(dry_run=False):
    files = tracked_files()
    if dry_run:
        print(f"This would mark {len(files)} files as unread, and set git's setting core.trustctime to false.")
        return

    # A command such as `git status` reads a file again if the file may have changed since
    # git last wrote its list of files. With the setting `core.trustctime`, git does not
    # look at the time that `mark_as_unread` changes. git also reads a file again if it
    # was saved in the same second as the list. This loop writes the list again in the
    # next second, and then checks that git reads no file. If git still reads one, the
    # loop starts over.
    subprocess.run(["git", "config", "core.trustctime", "false"], check=True)  # nomut - saving a setting works
    # With `-q`, the command also works if someone has edited a file.
    write_list = ["git", "update-index", "--force-write-index", "-q", "--refresh"]
    for _ in range(5):
        time.sleep(1 - time.time() % 1)  # nomut - only the wait gets longer
        subprocess.run(write_list, check=True)  # nomut - git writes the list without a problem
        mark_as_unread(files)
        # This command compares every file with the list. It does not read an edited file.
        subprocess.run(["git", "diff-files"], stdout=subprocess.DEVNULL, check=True)  # nomut - git has the list
        read = read_since_mark(files)
        if not read:
            break
    else:
        sys.exit(f"git reads files that nobody has edited, so this check cannot work here: {', '.join(read[:5])}")

    Path(files[0]).read_bytes()
    if os.stat(files[0]).st_atime == UNREAD:
        sys.exit("This disk does not save when a program reads a file, so this check cannot work here.")

    mark_as_unread(files[:1])


def paths_of(workflow):
    """Returns the lines below the first `paths:` of a workflow file."""
    text = Path(workflow).read_text(encoding="utf-8")
    block = re.search(r"^ *paths:(?: &\S+)?\n((?: *- .*\n)+)", text, re.MULTILINE)
    if block is None:
        sys.exit(f"{workflow} has no `paths:`.")

    return [line.strip().removeprefix("- ").strip("\"'") for line in block[1].splitlines()]


def starts_workflow(file, paths):
    """Finds out whether a change to the file starts a workflow with these `paths:`.

    The last pattern that matches the file decides. A `*` matches names in one folder,
    and `**` also matches names in its subfolders.
    """
    starts = False
    for path in paths:
        if re.search(r"[?+\[]", path):
            sys.exit(f"This script cannot read `{path}`, because of a special character other than `*` and `!`.")

        parts = re.split(r"(\*\*/|\*+)", path.removeprefix("!"))
        special = {"*": "[^/]*", "**": ".*", "**/": "(?:.*/)?"}
        pattern = "".join(special.get(part) or re.escape(part) for part in parts)
        if re.fullmatch(pattern, file):
            starts = not path.startswith("!")

    return starts


def report(missing, repair):
    for file in missing:
        print(f"{file}: this job read the file, but a change to the file does not start the job.")

    if missing:
        print(repair)

    return 1 if missing else 0


def compare(check, without_crates):
    read = files_read()
    if without_crates:
        read = [file for file in read if not file.startswith("crates/")]

    pick_checks = load_pick_checks()
    if check not in pick_checks.CHECKS:
        sys.exit(f"scripts/pick-checks.py has no check with the name {check}.")

    crates = any(file.startswith("crates/") for file in read) and pick_checks.read_crates()
    if crates is None:
        sys.exit("Cargo did not list the crates, so this script cannot check the files in crates/.")

    missing = [file for file in read if check not in pick_checks.checks_for(file, crates)]
    return report(missing, f"Add `{check}` to the row of each file in scripts/pick-checks.py.")


def compare_paths(workflow, tested_elsewhere):
    read = [file for file in files_read() if file not in tested_elsewhere]
    paths = paths_of(workflow)
    missing = [file for file in read if not starts_workflow(file, paths)]
    return report(missing, f"Add each file to every `paths:` in {workflow}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    start_command = commands.add_parser("start", help="mark every file as unread")
    start_command.add_argument("--dry-run", action="store_true", help="only print what would change")
    tables = commands.add_parser("compare", help="look in the tables of pick-checks.py")
    tables.add_argument("check")
    tables.add_argument("--without-crates", action="store_true", help="leave out every file in crates/")
    paths = commands.add_parser("compare-paths", help="look under `paths:`")
    paths.add_argument("workflow")
    paths.add_argument("--tested-elsewhere", action="append", default=[], metavar="FILE", help="leave out this file")
    args = parser.parse_args()
    if args.command == "start":
        return start(args.dry_run)

    if args.command == "compare":
        return compare(args.check, args.without_crates)

    return compare_paths(args.workflow, args.tested_elsewhere)


if __name__ == "__main__":
    sys.exit(main())
