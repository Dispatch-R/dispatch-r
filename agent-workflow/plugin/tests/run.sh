#!/bin/sh
# Runs every test of the plugin.
#
#     sh agent-workflow/plugin/tests/run.sh
#
# The tests need Python (https://www.python.org/) 3.11 or later, because older
# versions do not have `tomllib`. The tests do not run on Windows, because
# Windows does not have `fcntl`. If your computer cannot run the tests, the
# script prints the reason and exits with status 0. Otherwise, a person who
# never changed the plugin could not pass our checks. GitHub
# (https://github.com/) always runs the tests.
if ! python3 -c "import fcntl, tomllib" 2>/dev/null; then
    echo "The tests of the plugin did not run. They need Python 3.11 or later, and they do not run on Windows."
    exit 0
fi

folder=$(dirname "$0")
python3 -m unittest discover "$folder/../hooks/tests" && python3 -m unittest discover "$folder"
