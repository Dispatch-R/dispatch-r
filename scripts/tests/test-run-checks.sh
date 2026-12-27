#!/bin/sh
# Tests scripts/run-checks.sh. The test makes a throwaway repository with a few
# made-up hooks and runs the script there. Install pre-commit
# (https://pre-commit.com) first. Then run the test from the repository root:
#
#     sh scripts/tests/test-run-checks.sh

set -u
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR SKIP

root=$(pwd)
repo=$(mktemp -d)
trap 'rm -rf "$repo"' EXIT
failures=0

cd "$repo" || exit 2
git init -q .
cat >.pre-commit-config.yaml <<'END'
repos:
  - repo: local
    hooks:
      - {id: roster, name: roster, language: unsupported, entry: test -e roster.txt, pass_filenames: false, always_run: true, stages: [manual]}
      - {id: horn, name: horn, language: unsupported, entry: missing-horn-tool, pass_filenames: false, always_run: true, stages: [manual]}
      - {id: bell, name: bell, language: unsupported, entry: echo ding, pass_filenames: false, always_run: true, verbose: true, stages: [manual]}
      - {id: printer, alias: comments-only, name: comments-only, language: unsupported, entry: echo all the comments, verbose: true, stages: [manual]}
      - {id: message, name: message, language: unsupported, entry: grep -q Add, stages: [commit-msg]}
      - {id: edit, name: edit, language: unsupported, entry: grep -q loading cars.txt, pass_filenames: false, stages: [commit-msg]}
END
echo 'empty' >cars.txt
git add .
echo 'loading' >cars.txt
echo 'Add the roster' >good.txt
echo 'The roster' >bad.txt

# `expect STATUS TEXT CASE [MESSAGE FILE]` runs the script. The test fails unless
# the script exits with STATUS and prints TEXT.
expect() {
    said=$(sh "$root/scripts/run-checks.sh" ${4:+"$4"} 2>&1)
    status=$?
    if [ "$status" -ne "$1" ] || ! printf '%s\n' "$said" | grep -q "$2"; then
        echo "FAIL: $3. The test expected status $1 and the text \"$2\". The script exited with status $status and printed: $said"
        failures=$((failures + 1))
    fi
}

expect 1 'missing-horn-tool' "a tool that is not installed"
expect 1 'ding' "a check that comes after two failed checks"
expect 1 'message.*Passed' "a good message after failed checks" good.txt

touch roster.txt
export SKIP=horn
expect 0 'roster.*Passed' "every check passes"
expect 0 'horn.*Skipped' "a check that the caller skips"
expect 0 'comments-only.*Skipped' "the hook that only prints comments"
expect 0 'message.*Passed' "a good message" good.txt
expect 0 'edit.*Passed' "a file with an edit that is not staged stays as it is" good.txt
expect 1 'message.*Failed' "a bad message" bad.txt

[ "$failures" -eq 0 ] || exit 1
echo "test-run-checks: ok"
