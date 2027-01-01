#!/bin/sh
# Tests scripts/run-unless-mvp.sh in a throwaway repository. Also checks that
# the tests named in scripts/check-mvp.sh exist. That script runs only on MVP
# branches, so without this check nobody on another branch would notice a
# renamed test. Run the test from the repository root:
#
#     sh scripts/tests/test-mvp-branches.sh

set -u
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR
# pre-commit (https://pre-commit.com) sets PRE_COMMIT_REMOTE_BRANCH before a push,
# and scripts/run-checks.sh sets EVERY_CHECK.
unset PRE_COMMIT_REMOTE_BRANCH EVERY_CHECK

root=$(pwd)
repo=$(mktemp -d)
trap 'rm -rf "$repo"' EXIT
failures=0

fail() {
    echo "FAIL: $1"
    failures=$((failures + 1))
}

names=$(sed -n 's/^cargo nextest run //p' scripts/check-mvp.sh | grep -o -e '--test [a-z_]*' | cut -d ' ' -f 2)
[ -n "$names" ] || fail "scripts/check-mvp.sh names no test"
for name in $names; do
    [ -f "crates/dispatchrr-server/tests/$name.rs" ] || fail "scripts/check-mvp.sh names the test $name, which does not exist"
done

# mvp.yml and ci.yml have to use the same versions of the tools.
grep -q nextest@ .github/workflows/mvp.yml || fail "mvp.yml does not name the version of cargo-nextest"
sed -n -E 's/.*(uses: [^ ]+@[0-9a-f]{40}|cargo-nextest@[0-9.]+|https:.*[.]tar[.]gz|[0-9a-f]{64}).*/\1/p' \
    .github/workflows/mvp.yml >"$repo/versions"
while read -r version; do
    grep -qF -- "$version" .github/workflows/ci.yml ||
        fail "mvp.yml has another version than ci.yml: $version"
done <"$repo/versions"
python=$(sed -n 's/^ *python-version: //p' .github/workflows/mvp.yml)
grep -qF "PYTHON_VERSION: $python" .github/workflows/ci.yml || fail "mvp.yml has another version of Python than ci.yml: $python"

cd "$repo" || exit 2
git init -q .

# `expect STATUS CASE` gives the script the command `exit 3`, then checks the
# exit status of the script. Status 3 means that the script ran the command.
# Status 0 means that the script skipped it.
expect() {
    sh "$root/scripts/run-unless-mvp.sh" sh -c 'exit 3'
    status=$?
    [ "$status" -eq "$1" ] || fail "$2: the script exited with status $status instead of $1"
}

for branch in main fix/mvp/cars mvp-cars; do
    git symbolic-ref HEAD "refs/heads/$branch"
    expect 3 "a commit on $branch"
done

PRE_COMMIT_REMOTE_BRANCH=refs/heads/mvp/cars expect 0 "a push to an MVP branch from another branch"

git symbolic-ref HEAD refs/heads/mvp/cars
expect 0 "a commit on an MVP branch"
EVERY_CHECK=yes expect 3 "scripts/run-checks.sh on an MVP branch"
PRE_COMMIT_REMOTE_BRANCH=refs/heads/cars expect 3 "a push from an MVP branch to another branch"

git -c user.name=test -c user.email=test@example.invalid commit -q --allow-empty -m first
git checkout -q --detach
expect 3 "no branch"

[ "$failures" -eq 0 ] || exit 1
echo "test-mvp-branches: ok"
