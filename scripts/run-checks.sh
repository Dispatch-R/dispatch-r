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
# If you also give the script an option, put the option before the file.
#
# pre-commit (https://pre-commit.com) runs the checks that
# .pre-commit-config.yaml lists. The quick checks run first. They look at
# wording, comments, and paths, among other things. If a quick check fails, the
# script stops at once. The slow checks run after every quick check has passed. If
# a slow check fails, the other slow checks still run. If you have not installed
# the tool for a check, the check fails. The output then names the tool. Do not
# edit files during the run. If a file changes while a check runs, pre-commit
# reports that the check failed.
#
# This script starts pre-commit several times. A Makefile or just
# (https://just.systems/) could do that too. But then you would have to install
# one more tool.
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
# A later run can skip the slowest tests. They have the alias `program-tests` or
# `mutation-tests` in .pre-commit-config.yaml. The script skips them if only
# comments and documents changed since the last run in which every check passed.
# scripts/compare-without-comments.py finds out whether anything else changed. If
# that script cannot find out, every check runs. If the slowest tests were
# skipped, the script saves its empty file in the folder
# review-records/passed-without-slow-tests. You can then ask for a review. Before
# you push, run every check on the files that you are going to push:
#
#     sh scripts/run-checks.sh --full
#
# git-test (https://github.com/mhagger/git-test) also records which files
# passed. But it saves no result while you have changes that are not committed,
# and this project reviews a change before the commit.
#
# To ask whether the checks passed on some files, give the script the hash that
# `git write-tree` printed for the files:
#
#     sh scripts/run-checks.sh --has-passed HASH
#
# If the checks passed, the script prints nothing and exits with status 0. It does
# the same if that run skipped the slowest tests. If the checks have not passed,
# the script prints what to do and exits with status 1. Any other status means that
# the script could not find out. Before scripts/write-review-brief.py writes a
# brief, it asks this question.
#
# If an LLM agent pushes, pre-commit first runs this script with the option
# --check-push. If the slowest tests were skipped on the pushed files, the script
# refuses the push.
#
# If the first option is --dry-run, the script runs the checks and shows which
# file it would save:
#
#     sh scripts/run-checks.sh --dry-run
#
# The script measures the size of your change. It also looks for changed lines of
# Python (https://www.python.org/) and Rust (https://www.rust-lang.org/) that no
# test checks. For these jobs, the script looks at every line that your branch
# changed. If your branch builds on the branch of another pull request, give the
# script the name of that branch:
#
#     sh scripts/run-checks.sh --base BRANCH
#
# The script then looks only at the lines that you changed on top of BRANCH.

set -u

records=$(git rev-parse --path-format=absolute --git-common-dir)/review-records || exit
full_runs=$records/passed-checks
short_runs=$records/passed-without-slow-tests
if [ "${1:-}" = --has-passed ]; then
    tree=${2:-}
    if [ -z "$tree" ]; then
        echo "Give the hash that \`git write-tree\` prints after --has-passed."
        exit 2
    fi

    if [ -f "$full_runs/$tree" ] || [ -f "$short_runs/$tree" ]; then
        exit 0
    fi

    echo "The checks have not passed on the staged files (tree $tree)."
    echo "Stage all your changes, and run \`sh scripts/run-checks.sh\`. If a check fails, the script names it."
    echo "If you staged your changes in another index file, docs/process/review.md gives the commands."
    exit 1
fi

if [ "${1:-}" = --check-push ]; then
    # pre-commit puts the pushed commit in PRE_COMMIT_TO_REF. If you run the
    # command by hand, the script looks at your last commit.
    tree=$(git rev-parse --verify --quiet "${PRE_COMMIT_TO_REF:-HEAD}^{tree}") || exit
    if [ -f "$short_runs/$tree" ] && [ ! -f "$full_runs/$tree" ]; then
        echo "The slowest tests have not run on the files that you want to push."
        echo "Run \`sh scripts/run-checks.sh --full\`. Then push again."
        exit 1
    fi

    exit 0
fi

status=0
dry_run=no
full=no
# The hooks check-untested-lines, check-branch-size, and mutants read CHANGE_BASE.
# If CHANGE_BASE is not set, the hooks look at every line that your branch changed.
unset CHANGE_BASE
while :; do
    case ${1:-} in
        --dry-run) dry_run=yes ;;
        --full) full=yes ;;
        --base)
            branch=${2:-}
            if [ -n "$branch" ] && [ "$branch" = "$(git branch --show-current)" ]; then
                echo "You are on the branch \"$branch\". Give --base the branch that yours builds on."
                exit 2
            fi

            if ! CHANGE_BASE=$(git merge-base "refs/remotes/origin/$branch" HEAD 2>/dev/null); then
                echo "The script could not find where your branch left the branch \"$branch\" of origin."
                echo "Run \`git fetch origin BRANCH\`. Then run \`sh scripts/run-checks.sh --base BRANCH\`."
                exit 2
            fi

            # You can stage a change on the last commit of the other branch and
            # commit nothing yet. If the other branch has more commits than that,
            # the script would leave out the lines of your own commits.
            head=$(git rev-parse HEAD)
            if [ "$CHANGE_BASE" = "$head" ] && [ "$(git rev-parse "refs/remotes/origin/$branch")" != "$head" ]; then
                echo "The branch \"$branch\" has all your commits and more. Give --base the branch that yours builds on."
                echo "If \"$branch\" is that branch, move your change onto its newest commit first."
                exit 2
            fi

            export CHANGE_BASE
            shift
            ;;
        -*)
            echo "The script does not have the option \"$1\"."
            exit 2
            ;;
        *) break ;;
    esac
    shift
done

if [ $# -gt 1 ]; then
    echo "The script does not use \"$2\". Put the options first and the message file last."
    exit 2
fi

folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT

# Runs pre-commit, shows its output, and saves a copy of the output.
run() {
    {
        pre-commit run --color never "$@" 2>&1
        echo $? >"$folder/status.txt"
    } | tee -a "$folder/output.txt"
    [ "$(cat "$folder/status.txt")" -eq 0 ] || status=1
}

# Lists the new files and the edited files that are not staged.
unstaged_files() {
    git diff --name-only
    git ls-files --others --exclude-standard
}

# If a check failed, names the failed checks and stops.
stop_after_a_failure() {
    [ "$status" -ne 0 ] || return 0
    failed=$(sed -n 's/\.\.\.*Failed$//p' "$folder/output.txt")
    echo
    if [ -z "$failed" ]; then
        echo "pre-commit could not run the checks. The output above gives the reason."
        exit 1
    fi

    echo "These checks failed:"
    echo "$failed" | sed 's/^/  /'
    [ -z "$1" ] || echo "$1"
    echo "The output above gives the reason for each one. After you fix them, run this script again."
    exit 1
}

# If only comments and documents changed since the last run in which every check
# ran and passed, the function succeeds.
only_comments_changed() {
    # Reading the names from `ls` is safe here, because each name is a hash.
    # shellcheck disable=SC2012
    last=$(ls -t "$full_runs" 2>/dev/null | head -n 1)
    [ -n "$last" ] || return 1
    python3 scripts/compare-without-comments.py "$last" "$tree"
}

tree=$(git write-tree) || exit 1
skipped=${SKIP:-}

echo "The quick checks run first."
if [ $# -gt 0 ]; then
    # Without --all-files, pre-commit moves your unstaged changes out of the way
    # until the run ends.
    run --all-files --fail-fast --hook-stage commit-msg --commit-msg-filename "$1"
    stop_after_a_failure "The other checks did not run."
fi

# The script skips the comments-only hook, because that hook only prints comments
# for a reviewer to read.
export SKIP="comments-only,slow,program-tests,mutation-tests,$skipped"
run --all-files --fail-fast --hook-stage manual
export SKIP="$skipped"
stop_after_a_failure "The other checks did not run."

if ! grep -q 'Passed$' "$folder/output.txt"; then
    echo "No check ran. This script runs the hooks with the stage \"manual\" in .pre-commit-config.yaml."
    exit 1
fi

echo
echo "The quick checks passed. Now the slow checks run."
run slow --all-files --hook-stage manual
short=no
if [ "$full" = no ] && [ -z "$(unstaged_files)" ] && only_comments_changed; then
    short=yes
else
    # The mutation tests can take longer than all the other checks. The other tests
    # can run beside them, because the mutation tests work on a copy of the files.
    pre-commit run --color never mutation-tests --all-files --hook-stage manual >"$folder/mutation-tests.txt" 2>&1 &
    mutation_tests=$!
    run program-tests --all-files --hook-stage manual
    echo "The script now waits for the mutation tests of your Rust code."
    wait "$mutation_tests" || status=1
    tee -a "$folder/output.txt" <"$folder/mutation-tests.txt"
fi

stop_after_a_failure ""
echo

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

results=$full_runs
if [ "$short" = yes ]; then
    results=$short_runs
    echo "The slowest tests did not run, because only comments or documents changed since the last run in which every check passed."
    echo "You can ask for a review now. Before you push, run \`sh scripts/run-checks.sh --full\`."
fi

if [ "$dry_run" = yes ]; then
    echo "The checks passed on the staged files. Without --dry-run, the script would save the file $results/$tree."
    exit 0
fi

mkdir -p "$results" && : >"$results/$tree" || exit 1
echo "The checks passed on the staged files. The result is saved."
