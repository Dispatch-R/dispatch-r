#!/bin/sh
# Runs the smallest set of tests, which has to pass on every MVP branch. Such a
# branch holds the first demo of a new workflow, and its name starts with
# `mvp/`. Other tests may be broken there. Run the script from the repository
# root:
#
#     sh scripts/check-mvp.sh
#
# The script builds the program and the web page. Then it runs tests that start
# the real server. They check that saved changes are still there after a restart
# and after a sudden stop, and that the server leaves the files of the layout as
# they were.
#
# Write a test that tries your new workflow from start to finish. Add that test
# to the last command in this script.

set -eu
cargo build --workspace --locked
cargo build -p dispatchrr-web --target wasm32-unknown-unknown --locked
cargo nextest run -p dispatchrr-server --test label_a_car --test quit --locked
