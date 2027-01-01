#!/bin/sh
# Tests the hook commit-form in .pre-commit-config.yaml on a throwaway
# repository. It needs pre-commit. Run it from the repository root:
#
#     sh scripts/tests/test-commit-message.sh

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
mkdir scripts
cp "$root/.pre-commit-config.yaml" .
cp "$root/scripts/run-for-agents.sh" "$root/scripts/check-commit-form.py" scripts
git add .

# `expect_exactly STATUS MESSAGE` runs the hook on a commit message.
expect_exactly() {
    printf '%b' "$2" >message
    said=$(pre-commit run commit-form --hook-stage commit-msg --commit-msg-filename message 2>&1)
    status=$?
    [ "$status" -eq "$1" ] || fail "commit-form exits $status, not $1, for '$2': $said"
    # A hook that is missing exits 1 too, but only one that ran gives its ID.
    case "$1$said" in 0* | *"hook id: commit-form"*) ;; *) fail "commit-form did not run" ;; esac
}

# `expect STATUS MESSAGE` adds an `Assisted-by:` line to the message. Then it
# runs the hook on the message.
expect() {
    expect_exactly "$1" "$2\\nAssisted-by: Claude Sonnet 5.6 Low\\n"
}

# The hook checks only the messages of LLM agents.
git config dispatchr.agent true

expect 1 'Added the roster\n\nA locomotive is picked from the roster.\n'
expect 1 'Fixes the roster\n\nThe list was empty.\n'
expect 1 'added the roster\n\nThe list was empty.\n'
expect 1 'Updating the roster\n\nThe list was empty.\n'
expect 1 'Add the roster.\n\nA locomotive is picked from the roster.\n'
expect 0 'Add the roster\n\nAdded cars need a list.\n'
expect 0 'Bring the roster up to date\n\nThe list was empty.\n'
expect 0 'Fixed-width names line up in the roster\n\nThe list was ragged.\n'
expect 0 'Address cars by number\n\nTwo cars can share a name.\n'

expect 1 'Add the roster\n'
expect 1 'Merge the two lists\n'
expect 1 'Add the roster\n\n# Please enter the commit message.\n'
expect 1 'Add the roster\n\nCo-Authored-By: Sam <sam@example.com>\n'
expect 1 'Add the roster\nA locomotive is picked from the roster.\n'
expect 0 'Add the roster\n\nA locomotive is picked from the roster.\n'
expect 0 'Add the roster\n\n\n- A locomotive is picked from the roster.\n'
expect 0 '\nAdd the roster\n\nA locomotive is picked from the roster.\n'

expect_exactly 1 'Add the roster\n\nA locomotive is picked from the roster.\n'
expect_exactly 1 'Add the roster\n\nA locomotive is picked from the roster.\n\nAssisted-by:\n'
expect_exactly 1 'Add the roster\n\nThe list was empty.\n\nAssisted-by: Claude Sonnet 5.6 Low\n\nCo-Authored-By: Sam <sam@example.com>\n'
expect_exactly 1 'Add the roster\n\nThe list was empty.\nAssisted-by: Claude Sonnet 5.6 Low\n'
expect_exactly 1 'Add the roster\n\nThe list was empty.\n\nAssisted-by: Claude Sonnet 5.6 Low\nThe roster is short.\n'
expect_exactly 0 'Add the roster\n\nThe list was empty.\n\nAssisted-by: Claude Sonnet 5.6 Low\nCo-Authored-By: Sam <sam@example.com>\n'
expect_exactly 0 'Add the roster\n\nThe list was empty.\n\nCo-Authored-By: Sam <sam@example.com>\nAssisted-by: Claude Sonnet 5.6 Low\n'
expect_exactly 0 'Add the roster\n\nThe list was empty.\n\nAssisted-by: GPT-6 High\n\n# Please enter the commit message.\n'
expect_exactly 0 'Add the roster\n\nThe list was empty.\n\nAssisted-by: Claude Opus 5.6 High\nAssisted-by: GPT-6 High\n'
# These lines name no model.
expect_exactly 1 'Add the roster\n\nThe list was empty.\n\nAssisted-by: LLM\n'
expect_exactly 1 'Add the roster\n\nThe list was empty.\n\nassisted-by:  ai \n'
expect_exactly 1 'Add the roster\n\nThe list was empty.\n\nAssisted-by: LLM\nAssisted-by: GPT-6 High\n'
expect_exactly 0 "Merge branch 'main' into roster\n"
expect_exactly 0 "Merge remote-tracking branch 'origin/main'\n"
expect_exactly 0 'Merge pull request #12 from sam/roster\n'
expect_exactly 1 'Merge commit checks into the roster\n\nA locomotive is picked from the roster.\n'
expect_exactly 0 'fixup! Add the roster\n'
expect_exactly 0 'squash! Add the roster\n'

# The tests below stage files. The repository needs a first commit, because the
# check compares the staged files with it.
mkdir -p app/benches
printf '[package]\nname = "app"\n\n[dependencies]\nserde = "1"\n' >app/Cargo.toml
printf '#[library_benchmark(config = at_most(50))]\nfn search() {}\n' >app/benches/search.rs
git add app
git -c user.name=Test -c user.email=test@example.com commit -q --no-verify -m 'Start'

# `expect_staged STATUS MESSAGE` runs `expect` and then puts the files back.
expect_staged() {
    git add -A app
    expect "$1" "$2"
    git reset -q HEAD -- app
    git checkout -q -- app
    git clean -qfd app
}

add_package() {
    printf 'serde_json = "1"\n' >>app/Cargo.toml
}
add_package
expect_staged 1 'Read the plan\n\nA plan is read from a file.\n'
add_package
expect_staged 0 'Read the plan\n\nThe crate serde_json reads the file.\n'
add_package
expect_staged 0 'Read the plan\n\nThe crate serde-json reads the file.\n'
# The check ignores the comment lines that git adds.
add_package
expect_staged 1 'Read the plan\n\nA plan is read from a file.\n# serde_json\n'
mkdir app/other
printf '[package]\nname = "other"\n\n[dependencies]\nserde = "1"\napp = { path = ".." }\n' >app/other/Cargo.toml
expect_staged 0 'Add a second crate\n\nIt uses what the first one uses.\n'

add_npm_package() {
    printf '{"devDependencies": {"stylelint": "16"}}\n' >app/package.json
}
add_npm_package
expect_staged 1 'Check the styles\n\nThe styles had mistakes.\n'
add_npm_package
expect_staged 0 'Check the styles\n\nThe tool stylelint finds mistakes.\n'
add_requirement() {
    printf 'vulture==2.16\n' >app/requirements.txt
}
add_requirement
expect_staged 1 'Find dead code\n\nSome code is never run.\n'
add_requirement
expect_staged 0 'Find dead code\n\nThe tool vulture finds it.\n'
# The message of the undone commit has already named the package.
add_package
expect_staged 0 'Revert "Drop the plan"\n\nThis reverts commit 0123456789abcdef.\n'

raise_limit() {
    sed -i 's/at_most(50)/at_most(70)/' app/benches/search.rs
}
raise_limit
expect_staged 1 'Let the search run longer\n\nThe search does more work now.\n'
raise_limit
expect_staged 1 'Let the search run longer\n\nPERF-3 and #12 ask for this.\n'
raise_limit
expect_staged 0 'Let the search run longer\n\nIt now runs 55 million instructions.\n'
raise_limit
expect_staged 0 'Let the search run longer\n\nThe count changed by -12%.\n'
printf '#[library_benchmark(config = at_most(90))]\nfn sort() {}\n' >>app/benches/search.rs
expect_staged 0 'Time the sort\n\nThe sort was not timed.\n'

# If a person runs check-commit-form.py by hand without --agent, the script
# accepts a message with no `Assisted-by:` line.
printf 'Add the roster\n\nThe list was empty.\n' >message
said=$(python3 scripts/check-commit-form.py message) || fail "the script refused a person's message: $said"

[ "$failures" -eq 0 ] || exit 1
echo "test-commit-message: ok"
