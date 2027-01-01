#!/bin/sh
# Tests scripts/check-git-hooks.sh on a throwaway repository. Run the test from
# the repository root:
#
#     sh scripts/tests/test-check-git-hooks.sh

set -u
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR

root=$(pwd)
repo=$(mktemp -d)
trap 'rm -rf "$repo"' EXIT
failures=0

# `expect STATUS TEXT CASE` runs the script. If the script does not exit with
# STATUS or does not print TEXT, this test fails.
expect() {
    said=$(sh "$root/scripts/check-git-hooks.sh" 2>&1)
    status=$?
    if [ "$status" -ne "$1" ] || ! printf '%s\n' "$said" | grep -qF "$2"; then
        echo "FAIL: $3. The test expected status $1 and the text \"$2\". The script exited with status $status and printed: $said"
        failures=$((failures + 1))
    fi
}

cd "$repo" || exit 2
git init -q .
cp "$root/.pre-commit-config.yaml" .
expect 1 'missing in this clone: pre-commit commit-msg pre-push post-commit' "a new clone"
expect 1 'Your earlier commits in this clone may have skipped our checks.' "the warning about earlier commits"

pre-commit install >/dev/null || exit 2
expect 0 '' "pre-commit installed its hooks"

git -c user.name=test -c user.email=test@example.invalid commit -q --no-verify --allow-empty -m start 2>/dev/null
git worktree add -q yard
cp .pre-commit-config.yaml yard
cd yard || exit 2
expect 0 '' "a second working folder of the same clone"
cd ..

chmod -x .git/hooks/commit-msg
expect 1 'missing in this clone: commit-msg' "a hook that git cannot run"
chmod +x .git/hooks/commit-msg

echo '# This hook replaces pre-commit.' >.git/hooks/pre-push
expect 1 'missing in this clone: pre-push' "a hook that only mentions pre-commit"

mkdir signals
git config core.hooksPath signals
expect 1 'missing in this clone: pre-commit commit-msg pre-push post-commit' "core.hooksPath names another folder"

echo 'repos: []' >.pre-commit-config.yaml
expect 2 'default_install_hook_types' "settings that do not name the hooks"

# scripts/run-checks.sh runs the hooks in the order of the settings.
first=$(sed -n 's/^ *- id: //p' "$root/.pre-commit-config.yaml" | head -n 2 | tr '\n' ' ')
if [ "$first" != "check-tools check-git-hooks " ]; then
    echo "FAIL: check-git-hooks has to be the second hook in .pre-commit-config.yaml. The first two hooks are: $first"
    failures=$((failures + 1))
fi

# The check runs only in an agent's clone, and only as part of run-checks.sh. If
# the check fails, run-checks.sh stops at once.
for line in 'entry: sh scripts/run-for-agents.sh sh scripts/check-git-hooks.sh' 'fail_fast: true' 'stages: \[manual\]'; do
    if ! sed -n '/- id: check-git-hooks$/,/^$/p' "$root/.pre-commit-config.yaml" | grep -q "^ *$line\$"; then
        echo "FAIL: In .pre-commit-config.yaml, check-git-hooks does not have the line: $line"
        failures=$((failures + 1))
    fi
done

[ "$failures" -eq 0 ] || exit 1
echo "test-check-git-hooks: ok"
