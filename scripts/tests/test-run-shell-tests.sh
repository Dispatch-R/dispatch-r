#!/bin/sh
# Tests scripts/tests/run-shell-tests.sh on a folder of made-up tests. Run the
# test from the repository root:
#
#     sh scripts/tests/test-run-shell-tests.sh

set -u
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR

script=$(pwd)/scripts/tests/run-shell-tests.sh
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
failures=0

# `expect STATUS TEXT CASE` runs the made-up tests. If the script does not exit
# with STATUS or does not print TEXT, this test fails.
expect() {
    said=$(sh "$script" "$folder" 2>&1)
    status=$?
    if [ "$status" -ne "$1" ] || ! printf '%s\n' "$said" | grep -q "$2"; then
        echo "FAIL: $3. The test expected status $1 and the text \"$2\". The script exited with status $status and printed: $said"
        failures=$((failures + 1))
    fi
}

expect 1 'has no shell tests' "a folder with no tests"

echo 'echo "the signal is green"' >"$folder/test-signal.sh"
echo 'echo "the horn is loud"' >"$folder/test-loud horn.sh"
echo 'exit 1' >"$folder/horn.sh"
expect 0 'the signal is green' "every test passes"
expect 0 'the horn is loud' "a test with a space in its name"

# During `git commit -a`, GIT_INDEX_FILE names your real list of staged files.
git init -q "$folder/real"
touch "$folder/real/locomotive.txt"
git -C "$folder/real" add .
GIT_INDEX_FILE=$folder/real/.git/index sh "$script" "$folder" >/dev/null
staged=$(git -C "$folder/real" ls-files)
if [ "$staged" != locomotive.txt ]; then
    echo "FAIL: the script changed the real list of staged files. The list now has: $staged"
    failures=$((failures + 1))
fi

echo 'echo "the points are stuck"; exit 3' >"$folder/test-points.sh"
expect 1 'the points are stuck' "the output of a failed test"
expect 1 '^FAIL: test-points.sh$' "the name of a failed test"
expect 1 'the signal is green' "the other tests still run after a failure"
rm "$folder/test-points.sh"

cat >"$folder/test-caboose.sh" <<'END'
yard=$(dirname "$0")/yard
mkdir -p "$yard" && cd "$yard" && git init -q . && touch caboose.txt && git add caboose.txt
END
expect 1 'edited the list of staged files' "a test that keeps GIT_INDEX_FILE"
expect 1 '^FAIL: test-caboose.sh$' "the name of a test that keeps GIT_INDEX_FILE"

[ "$failures" -eq 0 ] || exit 1
echo "test-run-shell-tests: ok"
