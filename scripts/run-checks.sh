#!/bin/sh
# Builds the code, runs the tests, and runs most of the project's other checks.
# docs/process/checks.md names the checks that the script leaves out. Run the
# script from the repository root:
#
#     sh scripts/run-checks.sh
#
# To check a commit message too, save the message in a file and give the script
# the name of the file:
#
#     sh scripts/run-checks.sh message.txt
#
# pre-commit (https://pre-commit.com) runs the checks that
# .pre-commit-config.yaml lists. If a check fails, pre-commit still runs the
# other checks. If you have not installed the tool for a check, the check fails.
# The output then names the tool. Do not edit files during the run. If a file
# changes while a check runs, pre-commit reports that the check failed.
#
# pre-commit checks a commit message in a run of its own, so this script starts
# pre-commit twice. A Makefile or just (https://just.systems/) could do that too,
# but then you would have to install one more tool.

set -u
status=0

# The script skips the comments-only hook, because that hook only prints comments
# for a reviewer to read.
SKIP="comments-only,${SKIP:-}" pre-commit run --all-files --hook-stage manual || status=1
if [ $# -gt 0 ]; then
    # Without --all-files, pre-commit moves your unstaged changes out of the way
    # until the run ends.
    pre-commit run --all-files --hook-stage commit-msg --commit-msg-filename "$1" || status=1
fi

exit "$status"
