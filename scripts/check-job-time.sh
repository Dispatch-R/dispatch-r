#!/bin/sh
# Fails if a job of the nightly mutation tests came close to its time limit:
#
#   sh scripts/check-job-time.sh START END
#
# START and END are times in seconds, as `date +%s` prints them.
#
# If GitHub (https://github.com/) stops a job at its time limit, the job does
# not test the rest of its mutants. This script fails a finished job that took
# 70 minutes or longer, so that someone can add another job before that happens.
# The limit is the `timeout-minutes` of the job `mutants` in
# .github/workflows/ci.yml.
set -eu

limit=90
too_close=70

minutes=$((($2 - $1) / 60))
echo "This job took $minutes minutes."

if [ "$minutes" -ge "$too_close" ]; then
    echo "::error::This job took $minutes minutes, and GitHub stops it after $limit. To make each job shorter, add the next number to 'shard' in the job 'mutants' in .github/workflows/ci.yml."
    exit 1
fi
