#!/bin/sh
# Runs `vale sync` with the grammars of the Vale (https://vale.sh/) release that
# the commit hooks pin. The hook builds Vale from source, so the program calls
# itself "master" and cannot pick the release on its own. The script reads the
# release from the "# frozen:" comment beside the pinned commit. Dependabot
# updates the two together. The commit hooks run it from the repository root,
# with Vale on the path. If you run it by hand and have no Vale on the path, the
# script starts the commit hook. The commit hook has its own copy of Vale. If
# `vale sync` fails, the script tries again. If the third try fails, the script
# fails.

set -u
# pre-commit sets PRE_COMMIT for its hooks. The hook must not start itself
# again.
if [ -z "${PRE_COMMIT:-}" ] && ! command -v vale >/dev/null; then
    # With --all-files, pre-commit (https://pre-commit.com/) leaves unstaged
    # edits in place.
    exec pre-commit run vale-sync --all-files
fi

release=$(grep -A1 'repo: https://github.com/vale-cli/vale$' .pre-commit-config.yaml |
    sed -n 's/.*# frozen: \(v[0-9.]*\).*/\1/p')
if [ -z "$release" ]; then
    echo "vale-sync: the Vale hook's rev in .pre-commit-config.yaml has no '# frozen: vX.Y.Z' comment" >&2
    exit 1
fi
export VALE_GRAMMARS_URL="https://github.com/vale-cli/vale/releases/download/$release"

# If a download fails, the same download often works a few seconds later.
for try in 1 2 3; do
    vale sync --if-needed --plain-progress && exit 0
    echo "vale-sync: try $try of 3 failed" >&2
    [ "$try" -eq 3 ] || sleep 10
done
exit 1
