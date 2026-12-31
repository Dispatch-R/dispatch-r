#!/bin/sh
# Finds out whether a change touches only documents and scripts for reviews. If
# every changed file is on one of the two lists below, the script prints
# `documents_only=true`. Otherwise, the script prints `documents_only=false`. If
# every changed file is on the list of documents, the script also prints
# `pages_only=true`. Otherwise, the script prints `pages_only=false`. To check
# your branch, run this command from the repository root:
#
#     sh scripts/documents-only.sh "$(git merge-base origin/main HEAD)"
#
# The workflow .github/workflows/ci.yml uses the script. If a change touches only
# files on the two lists, GitHub (https://github.com/) skips the slow jobs. If a
# change touches only documents, GitHub also skips the fast jobs and steps that
# check only code. If the script gets no commit, or if git cannot compare that
# commit with HEAD, the script prints `false` on both lines. Every job then runs.
#
# We use this script instead of paths-filter
# (https://github.com/dorny/paths-filter) because our tests can run the script.
# paths-filter runs only inside a workflow. The setting `paths-ignore` of
# GitHub would skip the whole workflow. GitHub would then wait forever for the
# required checks.
#
# To ask about one file, add --is-document and the path of the file. If the path
# is on the list of documents, the script exits with status 0. If not, the
# script exits with status 1. scripts/compare-without-comments.py runs a command
# like this one:
#
#     sh scripts/documents-only.sh --is-document docs/VISION.md

set -u

# If a slow job reads a document, leave the document out of this list. The
# container check reads docs/install.md, and the screen check reads
# docs/design/ux-foundation.md. Some crates have tests that read their own
# README. The settings file _typos.toml is on the list because only the spelling
# check reads it. In the patterns below, `*` also matches a slash, so
# `agent-workflow/*.md` includes agent-workflow/plugin/README.md.
#
# If a Markdown file is not on this list and the function `job_that_needs` in
# scripts/tests/test-documents-only.sh does not name it, that test fails. If no
# slow job reads your new file, add a pattern for the file to this list. If a
# slow job reads the file, add the file and the name of the job to that
# function.
is_document() {
    case $1 in
        docs/architecture/*.md | docs/process/*.md | docs/reference/*.md | docs/requirements/*.md) ;;
        .agents/agents/*.md | .claude/agents/*.md | agent-workflow/*.md) ;;
        .github/pull_request_template.md | other-layouts/README.md) ;;
        tools/layout-roundtrip/README.md | tools/screen-check/README.md) ;;
        docs/REQUIREMENTS.md | docs/ROADMAP.md | docs/VISION.md | _typos.toml) ;;
        */*) return 1 ;;
        *.md) ;;
        *) return 1 ;;
    esac
}

# People and LLM agents run these scripts before and during a review. If a slow
# job uses a script on this list, scripts/tests/test-documents-only.sh fails.
# The job `check` runs the tests of the listed scripts. GitHub runs that job on
# every pull request.
is_review_script() {
    case $1 in
        scripts/review-gate.py | scripts/tests/test-review-gate.py) ;;
        scripts/run-review-gate.sh) ;;
        scripts/tests/review-gate-callers.txt | scripts/tests/test-review-gate-callers.py) ;;
        scripts/run-checks.sh | scripts/tests/test-run-checks.sh) ;;
        scripts/write-review-brief.py | scripts/tests/test-write-review-brief.sh) ;;
        *) return 1 ;;
    esac
}

# Sets `documents_only` and `pages_only` for the change since a commit.
look_at_changes() {
    documents_only=false
    pages_only=false
    [ -n "$1" ] || return
    # With --no-renames, git lists the old name and the new name of a moved file.
    files=$(git diff --no-renames --name-only "$1" HEAD) || return
    [ -n "$files" ] || return

    documents_only=true
    pages_only=true
    while IFS= read -r file; do
        is_document "$file" && continue
        pages_only=false
        is_review_script "$file" || documents_only=false
    done <<EOF
$files
EOF
}

if [ "${1:-}" = --is-document ]; then
    is_document "${2:-}"
    exit
fi

look_at_changes "${1:-}"
echo "documents_only=$documents_only"
echo "pages_only=$pages_only"
