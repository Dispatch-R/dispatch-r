#!/bin/sh
# Runs a command unless you work on a branch whose name starts with `mvp/`. On
# such a branch, the script skips the command and exits with status 0. An MVP
# branch holds the first demo of a new workflow, and some checks wait until the
# code goes to the main branch. CONTRIBUTING.md has the rules for MVP branches.
# The commit hooks use this script:
#
#     sh scripts/run-unless-mvp.sh python3 scripts/check-change-size.py
#
# During a push, the script looks at the name of the branch on the remote,
# because you can push a local branch to a branch with another name.
#
# pre-commit (https://pre-commit.com) can also skip a hook if its name is in the
# variable SKIP, but you would have to set SKIP before every commit.
#
# scripts/run-checks.sh sets EVERY_CHECK=yes, and then this script never skips the
# command. Otherwise scripts/run-checks.sh could record that files passed every
# check when some checks did not run.

set -u
# pre-commit sets PRE_COMMIT_REMOTE_BRANCH during a push.
branch=${PRE_COMMIT_REMOTE_BRANCH:-$(git symbolic-ref --quiet HEAD)}
case ${EVERY_CHECK:-no}$branch in
    norefs/heads/mvp/*) exit 0 ;;
esac
exec "$@"
