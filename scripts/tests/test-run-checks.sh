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
trap 'rm -rf "$repo" "$repo-copy"' EXIT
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

fail() {
    echo "FAIL: $1"
    failures=$((failures + 1))
}

# `expect STATUS TEXT CASE [ARGUMENT]` runs the script. The test fails unless
# the script exits with STATUS and prints TEXT.
expect() {
    said=$(sh "$root/scripts/run-checks.sh" ${4:+"$4"} 2>&1)
    status=$?
    if [ "$status" -ne "$1" ] || ! printf '%s\n' "$said" | grep -q "$2"; then
        fail "$3. The test expected status $1 and the text \"$2\". The script exited with status $status and printed: $said"
    fi
}

expect 1 'missing-horn-tool' "a tool that is not installed"
expect 1 'ding' "a check that comes after two failed checks"
expect 1 'message.*Passed' "a good message after failed checks" good.txt

touch roster.txt
export SKIP=horn
expect 0 'roster.*Passed' "every check passes"
export PRE_COMMIT_COLOR=always
expect 0 'roster.*Passed$' "the settings ask pre-commit for colors"
unset PRE_COMMIT_COLOR
expect 0 'horn.*Skipped' "a check that the caller skips"
expect 0 'comments-only.*Skipped' "the hook that only prints comments"
expect 0 'message.*Passed' "a good message" good.txt
expect 0 'edit.*Passed' "a file with an edit that is not staged stays as it is" good.txt
expect 1 'message.*Failed' "a bad message" bad.txt

expect 1 'These checks failed:.*' "a list of the failed checks" bad.txt
expect 1 '^  message$' "the name of a failed check" bad.txt

# `saved` and `not_saved` look for the saved result of the files that are staged
# now.
result() { echo ".git/review-records/passed-checks/$(git write-tree)"; }
saved() { [ -f "$(result)" ] || fail "$1: the script did not save the result"; }
not_saved() { [ ! -e "$(result)" ] || fail "$1: the script saved the result"; }

git add .
expect 0 'did not run: horn' "a check that SKIP leaves out"
not_saved "a check that SKIP leaves out"

export SKIP=
expect 1 '^  horn$' "every file is staged and a tool is not installed"
not_saved "a failed check"

sed -i.old '/id: horn/d' .pre-commit-config.yaml && rm .pre-commit-config.yaml.old
git add .
echo 'unloading' >>cars.txt
expect 0 'cars.txt' "an edit that is not staged"
not_saved "an edit that is not staged"

git add .
echo 'new' >new.txt
expect 0 'new.txt' "a new file that is not staged"
not_saved "a new file that is not staged"

rm new.txt
expect 0 'would save the file' "a dry run" --dry-run
not_saved "a dry run"
expect 0 'saved' "every file is staged"
saved "every file is staged"

echo 'unloading again' >>cars.txt
git add .
not_saved "an edit after the checks"

export SKIP=check-branch-size
expect 0 'did not run: check-branch-size' "SKIP names only check-branch-size"
saved "SKIP names only check-branch-size"
export SKIP=

# All worktrees of a repository share the saved results.
git -c user.name=test -c user.email=test@example.invalid commit -q -m base
rm -r .git/review-records/passed-checks
git worktree add -q "$repo-copy" 2>/dev/null
cd "$repo-copy" || exit 2
expect 0 'saved' "a second worktree"
cd "$repo" || exit 2
saved "a second worktree"

sed -i.old 's/stages: \[manual\]/stages: [pre-push]/' .pre-commit-config.yaml && rm .pre-commit-config.yaml.old
git add .
expect 1 'No check ran' "no check runs"
not_saved "no check runs"

# `answer STATUS TEXT CASE TREE` asks whether the checks passed on TREE. Here the
# shell reads the script from standard input.
answer() {
    said=$(sh -s -- --has-passed "$4" <"$root/scripts/run-checks.sh" 2>&1)
    status=$?
    if [ "$status" -ne "$1" ] || ! printf '%s\n' "$said" | grep -q "$2"; then
        fail "$3. The test expected status $1 and the text \"$2\". The script exited with status $status and printed: $said"
    fi
}

passed=$(git rev-parse 'HEAD^{tree}')
answer 0 '^$' "the checks passed on the files" "$passed"
answer 1 'sh scripts/run-checks.sh' "the checks have not passed on the files" "$(git write-tree)"
answer 2 'Give the hash' "no hash" ""
expect 2 'Give the hash' "no hash after the option" --has-passed
cd / || exit 2
answer 128 'not a git repository' "a folder outside a clone" "$passed"
cd "$repo" || exit 2

echo 'repos: roster' >.pre-commit-config.yaml
git add .
expect 1 'could not run the checks' "a settings file that pre-commit cannot read"

[ "$failures" -eq 0 ] || exit 1
echo "test-run-checks: ok"
