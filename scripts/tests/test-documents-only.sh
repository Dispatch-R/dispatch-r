#!/bin/sh
# Tests scripts/documents-only.sh in throwaway repositories. The last tests read
# .github/workflows/ci.yml and the files that the slow jobs use. Run the tests
# from the repository root:
#
#     sh scripts/tests/test-documents-only.sh

set -u
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR

root=$(pwd)
repo=$(mktemp -d)
example=$(mktemp -d)
trap 'rm -rf "$repo" "$example"' EXIT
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
expect_files true .agents/agents/reviewer.md .claude/agents/reviewer.md docs/process/review.md
expect_files true agent-workflow/README.md agent-workflow/plugin/README.md
expect_files false docs/VISION.md crates/server/src/main.rs README.md
expect_files false agent-workflow/README.md agent-workflow/plugin/build.py
expect_files false .claude/settings.json
expect_files false Cargo.toml
expect_files false crates/server/README.md
expect_files false tools/screen-check/README.md
expect_files false docs/install.md
expect_files false docs/design/ux-foundation.md
expect_files false docs/process/protected-files.txt
expect_files false .github/workflows/ci.yml
expect_files true scripts/write-review-brief.py scripts/tests/test-write-review-brief.sh docs/process/review.md
expect_files false scripts/write-review-brief.py crates/server/src/main.rs
expect_files false scripts/documents-only.sh
expect_files false scripts/a-new-script.sh

git mv crates/server/src/main.rs docs/architecture/main.md
commit "Move code into the documents"
expect false HEAD^ "code that became a document"

git rm -q docs/VISION.md
commit "Delete a document"
expect true HEAD^ "a deleted document"

sh "$root/scripts/documents-only.sh" --is-document docs/VISION.md || fail "docs/VISION.md is a document"
for file in docs/install.md scripts/write-review-brief.py ""; do
    ! sh "$root/scripts/documents-only.sh" --is-document "$file" || fail "'$file' is not on the list of documents"
done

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

# Prints the part of a workflow file that belongs to one job.
job_text() {
    awk -v job="  $2:" '/^  [a-z-]+:$/ { inside = ($0 == job) } inside' "$1"
}

# This test checks that the list above names every slow job in the workflow. A
# later test searches those jobs for scripts.
readers=$(awk '
    /^  [a-z-]+:$/ { job = substr($1, 1, length($1) - 1) }
    /^ +(- )?if: .*documents_only/ && !seen[job]++ { print job }
' "$root/.github/workflows/ci.yml" | xargs)
[ "$readers" = "$slow" ] || fail "these jobs read documents_only: $readers. The test expects: $slow"

without_comments='/^[[:space:]]*\(#\|\/\/[\/!]*\)\([[:space:]]\|$\)/d'

# Prints the text of the slow jobs. The function also prints the container files,
# Cargo's settings, and the files in crates/ and tools/. It leaves out Markdown
# files and lines that hold only a comment. The first argument is the folder of
# the repository. Each argument after that names more files for git to leave out.
slow_job_text() (
    cd "$1" || exit 2
    shift
    # The job web-page-browser is slow too. It checks the page that the job
    # web-page-build made.
    for job in $slow web-page-browser; do
        job_text .github/workflows/ci.yml "$job"
    done | sed "$without_comments"
    git ls-files -z -- Dockerfile .dockerignore Cargo.toml .cargo crates tools ':!*.md' "$@" |
        xargs -0 sed "$without_comments"
)

# Prints every file in scripts/ that the slow jobs use. A job can run a script
# itself. The container image, the code in crates/ and tools/, and the other
# scripts can use scripts too. The function looks for the name of each script in
# the slow jobs, the container files, the settings of Cargo, crates/, tools/, and
# every script that it has already found. It skips Markdown files and lines that
# hold only a comment. If a job builds the name of a script from parts or uses a
# pattern such as `scripts/*.py`, the function cannot find the script.
used_by_slow_jobs() (
    cd "$1" || exit 2
    text=$(mktemp)
    trap 'rm -f "$text"' EXIT
    slow_job_text . >"$text"

    unused=$(git ls-files -- scripts)
    found=yes
    while [ "$found" = yes ]; do
        found=no
        rest=
        for script in $unused; do
            name=$(basename "$script" | sed 's/\./\\./g')
            if grep -aqE "(^|[^A-Za-z0-9_-])$name" "$text"; then
                echo "$script"
                case $script in *.md) ;; *) sed "$without_comments" "$script" >>"$text" ;; esac
                found=yes
            else
                rest="$rest $script"
            fi
        done
        unused=$rest
    done
)

# In this example, a slow job runs one.sh, one.sh runs two.sh, and two.sh runs
# three.py. The job `check` is fast, and only that job runs fast.sh. A comment
# in the workflow names comment.sh.
mkdir -p "$example/.github/workflows" "$example/scripts"
cat >"$example/.github/workflows/ci.yml" <<'EOF'
jobs:
  check:
    steps:
      - run: sh scripts/fast.sh
  speed:
    steps:
      # See scripts/comment.sh.
      - run: sh scripts/one.sh
EOF
echo 'sh scripts/two.sh' >"$example/scripts/one.sh"
echo 'python3 scripts/three.py' >"$example/scripts/two.sh"
touch "$example/scripts/three.py" "$example/scripts/fast.sh" "$example/scripts/comment.sh"
git init -q "$example"
git -C "$example" add .
used=$(used_by_slow_jobs "$example" | sort | tr '\n' ' ')
[ "$used" = "scripts/one.sh scripts/three.py scripts/two.sh " ] ||
    fail "the slow jobs of the example use three scripts, and the test found: $used"

# If a slow job uses a script, every job has to run after a change to that
# script.
used=$(used_by_slow_jobs "$root")
for script in scripts/check-container.sh scripts/fetch-tool.sh scripts/install-dx.sh scripts/run-speed-checks.py; do
    echo "$used" | grep -qx "$script" || fail "the test did not find that a slow job uses $script"
done
for script in $used; do
    mkdir -p "$(dirname "$script")"
    echo "one more line" >>"$script"
    commit "$script"
    expect false HEAD^ "a slow job uses $script. Take it off the list in scripts/documents-only.sh"
done

is_listed() {
    sh "$root/scripts/documents-only.sh" --is-document "$1"
}

# Prints each listed page that a slow job reads. The function looks for the name
# of the page in the text of the slow jobs and in the scripts that they use.
# Many folders have a README.md, so for a README.md the function looks for the
# name of the folder together with the name of the file. The function skips
# grade.py, try_jobs.py, and the tests of the screen checker, because no slow job
# runs them. It also skips rubric.py, because only those skipped files import it.
# The function cannot find a job that reads the README.md in the main folder,
# reads a whole folder, or builds the name of a page from parts.
listed_pages_read_by_slow_jobs() (
    cd "$1" || exit 2
    text=$(mktemp)
    trap 'rm -f "$text"' EXIT
    checker=:!tools/screen-check
    slow_job_text . "$checker/tests" "$checker/grade.py" "$checker/try_jobs.py" "$checker/screencheck/rubric.py" >"$text"
    for script in $(used_by_slow_jobs .); do
        case $script in *.md) ;; *) sed "$without_comments" "$script" >>"$text" ;; esac
    done

    git ls-files -- '*.md' ':!README.md' | while IFS= read -r page; do
        is_listed "$page" || continue
        name=$(basename "$page")
        [ "$name" != README.md ] || name=$(basename "$(dirname "$page")")/README.md
        name=$(echo "$name" | sed 's/\./\\./g')
        ! grep -aqE "(^|[^A-Za-z0-9_-])$name" "$text" || echo "$page"
    done
)

# If a page is not on the list in scripts/documents-only.sh, every job runs after
# a change to that page. For each page that a slow job needs, this function names
# the job. If a slow job needs your new page, add the page and the job here. If no
# slow job needs the page, put it on the list in scripts/documents-only.sh.
job_that_needs() {
    case $1 in
        # The build of the container image copies the whole folder crates/.
        crates/*) echo container ;;
        docs/install.md) echo container ;;
        docs/design/ux-foundation.md) echo web-page-browser ;;
        # TODO: ask the project's owner whether these pages may go on the list. No
        # slow job reads them, but a change to one of them still runs every job.
        .github/pull_request_template.md | other-layouts/README.md) echo none ;;
        scripts/comment-density/README.md) echo none ;;
        tools/layout-roundtrip/README.md | tools/screen-check/README.md) echo none ;;
        *) return 1 ;;
    esac
}

# Prints each Markdown file that is neither on the list nor in `job_that_needs`.
# The function also prints a file that is in both places.
undecided_pages() {
    git -C "$1" ls-files -- '*.md' | while IFS= read -r page; do
        places=0
        ! is_listed "$page" || places=$((places + 1))
        ! job_that_needs "$page" >/dev/null || places=$((places + 1))
        [ "$places" -eq 1 ] || echo "$page"
    done
}

# This part of the test adds pages to the example. The scripts two.sh and three.py
# each read one of the pages. A comment in one.sh names a third page. The
# function `job_that_needs` names every page in crates/, but the page in
# new-folder/ is neither in that function nor on the list.
mkdir -p "$example/agent-workflow" "$example/crates/a" "$example/docs/process" "$example/new-folder"
echo 'cat agent-workflow/README.md' >>"$example/scripts/two.sh"
echo 'open("docs/process/checks.md")' >"$example/scripts/three.py"
echo '# See docs/VISION.md.' >>"$example/scripts/one.sh"
for page in agent-workflow/README.md crates/a/README.md docs/process/checks.md docs/VISION.md new-folder/page.md; do
    touch "$example/$page"
done
git -C "$example" add .
read_pages=$(listed_pages_read_by_slow_jobs "$example" | xargs)
[ "$read_pages" = "agent-workflow/README.md docs/process/checks.md" ] ||
    fail "the test should find the two pages that the slow job of the example reads, but it found: $read_pages"
undecided=$(undecided_pages "$example")
[ "$undecided" = new-folder/page.md ] || fail "the test should find only new-folder/page.md in the example, but it found: $undecided"

for page in $(listed_pages_read_by_slow_jobs "$root"); do
    fail "a slow job reads $page. Take it off the list in scripts/documents-only.sh, and add it to job_that_needs in this test"
done
for page in $(undecided_pages "$root"); do
    fail "$page has to be in exactly one place: the list in scripts/documents-only.sh or job_that_needs in this test. If no slow job reads the page, use the list"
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
