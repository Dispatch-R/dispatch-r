#!/bin/sh
# Tests scripts/documents-only.sh in a throwaway repository. The last test reads
# .github/workflows/ci.yml. Run the tests from the repository root:
#
#     sh scripts/tests/test-documents-only.sh

set -u
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR

root=$(pwd)
repo=$(mktemp -d)
trap 'rm -rf "$repo"' EXIT
failures=0

fail() {
    echo "FAIL: $1"
    failures=$((failures + 1))
}

commit() {
    git add --all
    git -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m "$1"
}

# `expect ANSWER BASE CASE` runs the script with the commit BASE. If the script
# does not print ANSWER, the test reports CASE as failed.
expect() {
    said=$(sh "$root/scripts/documents-only.sh" "$2" 2>/dev/null)
    [ "$said" = "documents_only=$1" ] || fail "$3: the script printed '$said'"
}

# `expect_files ANSWER FILE...` changes the files in one commit and runs the
# script on that commit.
expect_files() {
    answer=$1
    shift
    for file in "$@"; do
        mkdir -p "$(dirname "$file")"
        echo "one more line" >>"$file"
    done
    commit "$*"
    expect "$answer" HEAD^ "$*"
}

cd "$repo" || exit 2
git init -q .
commit "Start"

expect_files true docs/VISION.md
expect_files true README.md _typos.toml docs/architecture/0001-outline.md docs/requirements/inventory.md
expect_files false docs/VISION.md crates/server/src/main.rs README.md
expect_files false Cargo.toml
expect_files false crates/server/README.md
expect_files false tools/screen-check/README.md
expect_files false docs/install.md
expect_files false docs/design/ux-foundation.md
expect_files false docs/process/protected-files.txt
expect_files false .github/workflows/ci.yml

git mv crates/server/src/main.rs docs/architecture/main.md
commit "Move code into the documents"
expect false HEAD^ "code that became a document"

git rm -q docs/VISION.md
commit "Delete a document"
expect true HEAD^ "a deleted document"

expect false HEAD~2 "code in an earlier commit of the change"
expect false HEAD "a change with no files"
expect false "" "no commit to compare with"
expect false missing "a commit that git does not have"

# If a slow job's `if` does not read `documents_only`, the job runs after every
# change. The job `container` always runs, so there both slow steps read
# `documents_only`. The comment above that job gives the reason.
slow="oldest-rust rust-version-not-too-high windows speed mutants-diff coverage container web-page-build"
for job in $slow; do
    conditions=1
    [ "$job" = container ] && conditions=2
    awk -v job="  $job:" -v conditions="$conditions" '
        /^  [a-z-]+:$/ { inside = ($0 == job) }
        inside && /needs: documents-only$/ { needs = 1 }
        inside && /^ +(- )?if: .*needs\.documents-only\.outputs\.documents_only != .true./ { reads++ }
        END { exit !(needs && reads == conditions) }
    ' "$root/.github/workflows/ci.yml" || fail "the job $job runs after a change to documents"
done

# The job `web-page` has to fail if no browser checked a change to the program.
# This test runs the command of that job.
gate=$(sed -n '/^  web-page:$/,$ s/^ *run: //p' "$root/.github/workflows/ci.yml")

# `expect_gate STATUS RESULT DOCUMENTS_ONLY` runs the command with two answers.
expect_gate() {
    RESULT=$2 DOCUMENTS_ONLY=$3 sh -c "$gate"
    status=$?
    [ "$status" -eq "$1" ] || fail "web-page exited with status $status after '$2' and '$3'"
}

expect_gate 0 success false
expect_gate 0 skipped true
expect_gate 1 failure false
expect_gate 1 skipped false
expect_gate 1 skipped ""

[ "$failures" -eq 0 ] || exit 1
echo "test-documents-only: ok"
