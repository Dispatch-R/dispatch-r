#!/bin/sh
# Runs every shell test in `scripts/tests`, several at a time. The script does
# not run the tests in the subfolders. If a test fails, the script exits with
# status 1. Run the script from the repository root:
#
#     sh scripts/tests/run-shell-tests.sh
#
# If you give the script a folder, it runs the tests in that folder instead. The
# test of scripts/run-checks.sh is the slowest shell test, so it is in the
# folder scripts/tests/slow:
#
#     sh scripts/tests/run-shell-tests.sh scripts/tests/slow
#
# The script starts the tests with xargs, because xargs comes with Linux, macOS,
# and Git for Windows. A test tool would be one more program to install.
#
# The script also finds a test that keeps the variable GIT_INDEX_FILE. When you
# run `git commit -a` or `git commit <paths>`, git puts the path of the list of
# staged files in that variable for each hook. If a hook ran a test that did not
# unset the variable, the test would write the files of its throwaway repository
# into your real list. To find such a test, the script makes a small repository.
# For each test, the script copies that repository's list of staged files and
# puts the path of the copy in GIT_INDEX_FILE. If the copy changes while the
# test runs, the test fails.

set -u
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR

# To run several tests in parallel, the script starts a copy of itself for each
# test and passes the option --one to that copy. After the test ends, the copy
# prints the output of the test.
if [ "${1:-}" = --one ]; then
    test=$2
    work=$3
    name=$(basename "$test")
    index=$work/$name.index
    output=$work/$name.output
    status=0
    before=$(git -C "$work/repository" ls-files) || exit 1
    cp "$work/repository/.git/index" "$index" || exit 1
    GIT_INDEX_FILE=$index sh "$test" >"$output" 2>&1 || status=1
    after=$(GIT_INDEX_FILE=$index git -C "$work/repository" ls-files) || status=1
    if [ "$after" != "$before" ]; then
        status=1
        echo "The test edited the list of staged files. The list now has these files:" >>"$output"
        echo "$after" >>"$output"
    fi

    [ "$status" -eq 0 ] || echo "FAIL: $name" >>"$output"
    cat "$output"
    exit "$status"
fi

folder=${1:-scripts/tests}
set -- "$folder"/test-*.sh
if [ ! -e "$1" ]; then
    echo "The folder $folder has no shell tests."
    exit 1
fi

work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT
git init -q "$work/repository" || exit 1
touch "$work/repository/one.txt" "$work/repository/two.txt"
git -C "$work/repository" add . || exit 1

processors=$(getconf _NPROCESSORS_ONLN 2>/dev/null) || processors=2
printf '%s\0' "$@" | xargs -0 -P "$processors" -I TEST sh "$0" --one TEST "$work" || exit 1
