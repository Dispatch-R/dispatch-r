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
#
# If you have staged all your changes and every check passes, the script saves
# an empty file in the folder review-records/passed-checks, inside the .git
# folder. If Claude Code (https://claude.com/product/claude-code) runs on your
# own computer, its hooks refuse any other command that writes there. The checks
# also read edits that are not staged, but git would leave those edits out of
# the commit. The name of the file is the hash that `git write-tree` prints for
# the staged files. If you stage an edit later, the hash changes, so run the
# script again.
#
# git-test (https://github.com/mhagger/git-test) also records which files
# passed. But it saves no result while you have changes that are not committed,
# and this project reviews a change before the commit.
#
# To ask whether every check passed on some files, give the script the hash that
# `git write-tree` printed for the files:
#
#     sh scripts/run-checks.sh --has-passed HASH
#
# If every check passed, the script prints nothing and exits with status 0. If
# not, the script prints what to do and exits with status 1. Any other status
# means that the script could not find out. scripts/write-review-brief.py asks
# before it writes a brief.
#
# If the first option is --dry-run, the script runs the checks and shows which
# file it would save:
#
#     sh scripts/run-checks.sh --dry-run

set -u

saved_results=$(git rev-parse --path-format=absolute --git-common-dir)/review-records/passed-checks || exit
if [ "${1:-}" = --has-passed ]; then
    tree=${2:-}
    if [ -z "$tree" ]; then
        echo "Give the hash that \`git write-tree\` prints after --has-passed."
        exit 2
    fi

    if [ -f "$saved_results/$tree" ]; then
        exit 0
    fi

    echo "The checks have not passed on the staged files (tree $tree)."
    echo "Stage all your changes, and run \`sh scripts/run-checks.sh\`. If a check fails, the script names it."
    echo "If you staged your changes in another index file, docs/process/review.md gives the commands."
    exit 1
fi

status=0
dry_run=no
if [ "${1:-}" = --dry-run ]; then
    dry_run=yes
    shift
fi

folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT

# Runs pre-commit, shows its output, and saves a copy of the output.
run() {
    {
        pre-commit run --color never --all-files "$@" 2>&1
        echo $? >"$folder/status.txt"
    } | tee -a "$folder/output.txt"
    [ "$(cat "$folder/status.txt")" -eq 0 ] || status=1
}

# Lists the new files and the edited files that are not staged.
unstaged_files() {
    git diff --name-only
    git ls-files --others --exclude-standard
}

tree=$(git write-tree) || exit 1
skipped=${SKIP:-}

# The script skips the comments-only hook, because that hook only prints comments
# for a reviewer to read.
SKIP="comments-only,$skipped" run --hook-stage manual
if [ $# -gt 0 ]; then
    # Without --all-files, pre-commit moves your unstaged changes out of the way
    # until the run ends.
    run --hook-stage commit-msg --commit-msg-filename "$1"
fi

echo
failed=$(sed -n 's/\.\.\.*Failed$//p' "$folder/output.txt")
if [ "$status" -ne 0 ] && [ -z "$failed" ]; then
    echo "pre-commit could not run the checks. The output above gives the reason."
    exit 1
fi

if [ "$status" -ne 0 ]; then
    echo "These checks failed:"
    echo "$failed" | sed 's/^/  /'
    echo "The output above gives the reason for each one. After you fix them, run this script again."
    exit 1
fi

if ! grep -q 'Passed$' "$folder/output.txt"; then
    echo "No check ran. This script runs the hooks with the stage \"manual\" in .pre-commit-config.yaml."
    exit 1
fi

if [ -n "$skipped" ]; then
    echo "SKIP is set, so these checks did not run: $skipped"
fi

# If SKIP names only check-branch-size, the script still saves the result. The
# reviewer also measures the size of the change. See docs/process/checks.md for
# when to skip that check.
if [ -n "$skipped" ] && [ "$skipped" != check-branch-size ]; then
    echo "The other checks passed. The result is not saved. Run this script again without SKIP."
    exit 0
fi

unstaged=$(unstaged_files)
if [ -n "$unstaged" ]; then
    echo "Every check passed, but the script did not save the result. These files have changes that are not staged:"
    echo "$unstaged" | sed 's/^/  /'
    exit 0
fi

if [ "$(git write-tree)" != "$tree" ]; then
    echo "You staged a change while the checks ran. Run this script again."
    exit 1
fi

if [ "$dry_run" = yes ]; then
    echo "The checks passed on the staged files. Without --dry-run, the script would save the file $saved_results/$tree."
    exit 0
fi

mkdir -p "$saved_results" && : >"$saved_results/$tree" || exit 1
echo "The checks passed on the staged files. The result is saved."
