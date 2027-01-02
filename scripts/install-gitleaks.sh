#!/bin/sh
# Downloads gitleaks (https://github.com/gitleaks/gitleaks) into a folder.
# gitleaks looks for passwords and keys in the repository. The workflows ci.yml
# and mvp.yml both use this script, so they use the same version. If you change
# the version below, copy the new checksum from the checksums.txt file on the
# release page of gitleaks. With --dry-run, the script downloads gitleaks,
# checks the download, and prints where gitleaks would go. Usage:
#
#     sh scripts/install-gitleaks.sh [--dry-run] <folder>

set -eu

version=8.30.1

dry_run=
if [ "${1:-}" = --dry-run ]; then
    dry_run=--dry-run
    shift
fi
if [ $# -ne 1 ]; then
    echo "usage: sh scripts/install-gitleaks.sh [--dry-run] <folder>" >&2
    exit 2
fi

# Do not put quotes around $dry_run. If it is empty, the quotes would pass an
# empty argument to fetch-tool.sh.
sh "$(dirname "$0")/fetch-tool.sh" $dry_run "$1" \
    "https://github.com/gitleaks/gitleaks/releases/download/v$version/gitleaks_${version}_linux_x64.tar.gz" \
    551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb gitleaks
