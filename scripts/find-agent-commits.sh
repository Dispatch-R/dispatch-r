#!/bin/sh
# Finds out whether an LLM agent wrote any of the commits in a range. An agent
# ends each commit message with a paragraph of credits. That paragraph names the
# models that wrote the change, in lines such as `Assisted-by: Claude Sonnet 5.6
# Low`. Older commits say `Assisted-by: LLM`. If at least one message has an
# `Assisted-by:` line there, the script prints `agent=true`. Otherwise, the
# script prints `agent=false`. To check the commits on your branch, run this
# command from the repository root:
#
#     sh scripts/find-agent-commits.sh origin/main..HEAD
#
# Some checks on GitHub (https://github.com/) are only for agents. The workflows
# use this script to decide whether to run those checks. The script reads the
# git history. Run it in a clone that has every commit in the range.

set -u

values=$(git log --format='%(trailers:key=Assisted-by,valueonly)' "$1") || exit

# Git prints a blank line for each commit that has no `Assisted-by:` line.
case $values in
    *[![:space:]]*) echo agent=true ;;
    *) echo agent=false ;;
esac
