#!/bin/sh
# Tests scripts/check-job-time.sh: sh scripts/tests/test-check-job-time.sh
set -eu

script="$(dirname "$0")/../check-job-time.sh"
start=1000

if ! sh "$script" "$start" $((start + 69 * 60 + 59)) >/dev/null; then
    echo "test-check-job-time: a job of 69 minutes failed"
    exit 1
fi

if message=$(sh "$script" "$start" $((start + 70 * 60))); then
    echo "test-check-job-time: a job of 70 minutes passed"
    exit 1
fi

case $message in
*"::error::This job took 70 minutes"*"'shard'"*) ;;
*)
    echo "test-check-job-time: the message does not name the time and the setting: $message"
    exit 1
    ;;
esac

echo "test-check-job-time: ok"
