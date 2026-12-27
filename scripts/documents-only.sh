#!/bin/sh
# Finds out whether a change touches only documents. If every changed file is on
# the list of documents below, the script prints `documents_only=true`.
# Otherwise, the script prints `documents_only=false`. To check your branch, run
# this command from the repository root:
#
#     sh scripts/documents-only.sh "$(git merge-base origin/main HEAD)"
#
# The workflow .github/workflows/ci.yml uses the script. If a change touches
# only the listed documents, GitHub (https://github.com/) skips the slow jobs.
# If the script gets no commit, or if git cannot compare that commit with HEAD,
# the script prints `documents_only=false`. Every job then runs.
#
# We use this script instead of paths-filter
# (https://github.com/dorny/paths-filter) because our tests can run the script.
# paths-filter runs only inside a workflow. The setting `paths-ignore` of
# GitHub would skip the whole workflow. GitHub would then wait forever for the required
# checks.

set -u

# If a slow job reads a document, leave the document out of this list. The
# container check reads docs/install.md, and the screen check reads
# docs/design/ux-foundation.md. Some crates have tests that read their own
# README. _typos.toml is a settings file, and it is on the list because only the
# spelling check reads it.
is_document() {
    case $1 in
        docs/architecture/*.md | docs/process/*.md | docs/reference/*.md | docs/requirements/*.md) ;;
        docs/REQUIREMENTS.md | docs/ROADMAP.md | docs/VISION.md | _typos.toml) ;;
        */*) return 1 ;;
        *.md) ;;
        *) return 1 ;;
    esac
}

documents_only() {
    [ -n "$1" ] || return 1
    # With --no-renames, git lists the old name and the new name of a moved file.
    files=$(git diff --no-renames --name-only "$1" HEAD) || return 1
    [ -n "$files" ] || return 1

    while IFS= read -r file; do
        is_document "$file" || return 1
    done <<EOF
$files
EOF
}

if documents_only "${1:-}"; then
    echo documents_only=true
else
    echo documents_only=false
fi
