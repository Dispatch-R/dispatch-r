#!/bin/sh
# Some hooks in .pre-commit-config.yaml read or edit plain files. This test
# checks that those hooks leave the data files of our tests alone. A test can
# need a file that is broken, or one whose bytes must not change. The script
# makes a throwaway repository and runs the hooks there. Run the test from the
# repository root:
#
#     sh scripts/tests/test-data-files-kept.sh

set -u
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR SKIP

root=$(pwd)
repo=$(mktemp -d)
trap 'rm -rf "$repo"' EXIT
failures=0

fail() {
    echo "FAIL: $1"
    failures=$((failures + 1))
}

cd "$repo" || exit 2
git init -q .
cp "$root/.pre-commit-config.yaml" .

# The files in `kept` stand for test data and copies.
kept="crates/a/tests/layouts/a.xml crates/a/tests/plans/a.omrif crates/a/tests/broken.json
crates/a/tests/broken.yaml agent-workflow/plugin/hooks/tests/broken.json .ast-grep/tests/a.yml
scripts/tests/review-gate-callers.txt LICENSE-APACHE crates/a/LICENSE
tools/screen-check/lint/eslint-suppressions.json"
# The hooks have to refuse the files in `refused`. Some of those names look
# like names in `kept`.
refused="a.xml crates/a/src/a.omrif crates/a/src/tests.json docs/tests/a.yaml crates/a/tests/a.rs
agent-workflow/plugin/hooks/tests/test_a.py notes.md"

# The test writes trailing spaces, a Windows line end, and no final newline
# into each file. The text also keeps a .json or .yaml file from parsing.
for file in $kept $refused; do
    mkdir -p "$(dirname "$file")"
    printf '{ [  \r\n<<<<<<< a\nlast  \nend  ' >"$file"
done
git add -A

check() {
    hook=$1
    shift
    pre-commit run "$hook" --files "$@" >output 2>&1
}

for hook in check-json check-yaml check-merge-conflict end-of-file-fixer trailing-whitespace; do
    # shellcheck disable=SC2086
    check "$hook" $kept || fail "$hook refused a file that it has to leave alone: $(cat output)"
done
git diff --quiet || fail "a hook changed these files: $(git diff --name-only | xargs)"

check check-json crates/a/src/tests.json && fail "check-json accepted a broken file"
check check-yaml docs/tests/a.yaml && fail "check-yaml accepted a broken file"
check check-merge-conflict a.xml && fail "check-merge-conflict accepted a merge mark"
for hook in end-of-file-fixer trailing-whitespace; do
    for file in a.xml crates/a/src/a.omrif crates/a/tests/a.rs agent-workflow/plugin/hooks/tests/test_a.py; do
        git checkout -q -- "$file"
        check "$hook" "$file" && fail "$hook accepted $file"
    done
done
check trailing-whitespace notes.md || fail "trailing-whitespace refused a Markdown file"

if [ "$failures" -ne 0 ]; then
    echo "$failures test(s) failed."
    exit 1
fi
echo "All tests passed."
