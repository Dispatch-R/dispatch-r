#!/usr/bin/env python3
"""Shows a reviewer where a change may have made a test weaker.

The script lists every test assertion that the change removed or rewrote. If the
change only moves an assertion or changes its layout, the script leaves that
assertion out of the list. If the change edits only test files, the script lists
assertions only with the option --with.

The script also lists each new mark that skips a test, such as `#[ignore]` in
Rust (https://www.rust-lang.org/) and `@unittest.skip` in Python
(https://www.python.org/). The script lists these marks even if the change edits
only test files.

The script reads every changed Rust, Python, JavaScript, and shell file. Rust
unit tests sit in the same file as the code, so reading only the test files would
miss them. The script finds assertions with ast-grep
(https://ast-grep.github.io/), which reads code the way a compiler does.

The script writes both lists in Markdown. GitHub (https://github.com/) can then
show them on the summary page of a pull request's checks. Both lists are only
notes for the reviewer. Usage:

    pip install -r tools/requirements-dev.txt
    python3 scripts/changed-assertions.py origin/main

The script compares the commit that you name with HEAD. If you want to use
another commit or a tree in place of HEAD, add --with and its hash.
scripts/write-review-brief.py uses that option for the staged files.

Similar tools: On every pull request, cargo-mutants (https://mutants.rs/) makes
small edits to the code and checks that a test fails. cargo-mutants takes
minutes to run. Its report lists the edits that no test caught. It does not list
the assertions that a pull request removed. difftastic
(https://difftastic.wilfred.me.uk/) compares the structure of code, but it shows
every change and cannot list only the assertions.
"""

import argparse
import re
import subprocess
import sys
from collections import Counter

from ast_grep_py import SgRoot

LANGUAGES = {"rs": "rust", "py": "python", "js": "javascript", "mjs": "javascript", "sh": "bash"}
TEST_FILE = re.compile(r"(^|/)tests?/|_tests?\.|\.test\.|\.spec\.|(^|/)test_[^/]*\.py$")

# ast-grep gives each piece of code a type, such as "call" for a function call.
# An assertion can have any of the types in the table below. The pattern next to
# a type shows how an assertion of that type starts. For example, a function
# call is an assertion if the name of the function starts with `assert`. The
# table also has `fail` and `expect`, the two functions that our shell tests use
# to check a result.
CALL = re.compile(r"([\w.:]*[.:])?(debug_)?assert(?![a-z])|expect\(")
ASSERTIONS = {
    "macro_invocation": CALL,
    "call_expression": CALL,
    "call": CALL,
    "assert_statement": CALL,
    "attribute_item": re.compile(r"#\[([\w:]*\btest|should_panic)\b"),
    "command": re.compile(r"(fail|expect)\s"),
}
# The patterns in this table find the marks that skip a test in Rust and Python.
# TODO: If we add JavaScript tests, add the marks that skip them. Without those
# marks, the script would miss a skipped JavaScript test. The function `needs` in
# tools/screen-check/tests/run_tool.py skips a test that the browser cannot run.
SKIPS = {
    "attribute_item": re.compile(r"#\[(ignore|cfg_attr\(.*\bignore)\b", re.DOTALL),
    "decorator": re.compile(r"@([\w.]+\.)?(skip|skipIf|skipUnless|skipif|xfail|expectedFailure|needs)\b"),
    "call": re.compile(r"(\w+\.)?(skipTest|SkipTest|pytest\.(mark\.)?(skip|skipif|xfail|importorskip))\("),
}
FUNCTIONS = {"function_item", "function_definition"}
SHELL_CHECK = {"command", "list", "case_item", "case_statement"}


def git(*arguments):
    return subprocess.run(["git", *arguments], capture_output=True, text=True, check=True).stdout


def matches(node, patterns):
    """Yields each piece of code that matches the pattern for its type."""
    pattern = patterns.get(node.kind())
    if pattern is None or not pattern.match(node.text()):
        for child in node.children():
            yield from matches(child, patterns)

        return

    # Our shell tests write the condition first and then call `fail`, as in
    # `[ -f out ] || fail "no output"`.
    while node.kind() in SHELL_CHECK and node.parent().kind() in SHELL_CHECK:
        node = node.parent()

    yield node


def words(node):
    """Returns the words and symbols of an assertion.

    Leaves out comments and everything that a formatter can add.
    """
    if "comment" in node.kind():
        return []

    children = node.children()
    # ast-grep can lose part of a Python string when it splits the string into
    # pieces. For `"saved\n"`, ast-grep gives the quotes and the `\n` but loses
    # the word "saved". If any text is lost, the script compares the whole
    # string.
    text_in_children = "".join(child.text() for child in children)
    if "".join(node.text().split()) != "".join(text_in_children.split()):
        return [node.text()]

    # If the message of a Python assertion is too long for its line, Ruff
    # (https://docs.astral.sh/ruff/) wraps the message in parentheses.
    if node.kind() == "parenthesized_expression" and node.parent().kind() == "assert_statement":
        children = children[1:-1]

    found = [word for child in children for word in words(child)]
    # A formatter adds a comma after the last item of a list that it splits over
    # several lines. That comma changes nothing. The comma in `(1,)` has to stay,
    # because Python reads `(1,)` as a tuple and `(1)` as a number.
    is_one_item_tuple = node.kind() == "tuple" and [child.kind() for child in children].count(",") == 1
    ends_with_bracket = bool(children) and children[-1].text() in {")", "]", "}"}
    if ends_with_bracket and not is_one_item_tuple and found[-2:-1] == [","]:
        del found[-2]

    return found


def test_name(node):
    """Returns the name of the test that a mark skips.

    If the mark is outside every test, returns an empty string.
    """
    if node.kind() == "attribute_item":
        while node and node.kind() not in FUNCTIONS:
            node = node.next()

    while node and node.kind() not in FUNCTIONS | {"decorated_definition"}:
        node = node.parent()

    if node and node.kind() == "decorated_definition":
        node = node.field("definition")

    return node.field("name").text() if node else ""


def count_matches(commit, file, patterns):
    """Finds the assertions or the skip marks in one version of a file.

    Returns how many times each one appears, and the text of each one.
    """
    if not git("ls-tree", "--full-tree", commit, "--", file):
        return Counter(), {}

    root = SgRoot(git("show", f"{commit}:{file}"), LANGUAGES[file.rsplit(".", 1)[1]]).root()
    texts = []
    # Many tests have the same skip mark. The name of the test shows whether the
    # mark moved to another test.
    for node in matches(root, patterns):
        name = test_name(node) if patterns is SKIPS else ""
        texts.append(((name, *words(node)), " ".join(node.text().split())))

    return Counter(key for key, _ in texts), dict(texts)


def only_in_first(first, second, files, patterns):
    """Finds each assertion or skip mark that is only in the first version of the files.

    If an assertion only moved, the function leaves it out. If a test moved with its
    skip mark, the function leaves the mark out. Yields the text of each assertion or
    skip mark that it finds, and the name of the file.
    """
    lost, gained, texts = {}, Counter(), {}
    for file in files:
        old, old_texts = count_matches(first, file, patterns)
        new, _ = count_matches(second, file, patterns)
        lost[file] = old - new
        gained += new - old
        texts |= old_texts

    for file, missing in lost.items():
        moved = missing & gained
        gained -= moved
        for key in (missing - moved).elements():
            yield texts[key], file


def print_list(title, advice, found):
    notes = [f"- `{file}`: `{text}`" for text, file in found]
    if notes:
        print(f"### {title}\n\n{advice}\n")
        print("\n".join(notes) + "\n")


def main():
    parser = argparse.ArgumentParser(
        description="Lists the test assertions that a change removed and the tests that it marks to be skipped."
    )
    parser.add_argument("base", help="the branch or commit that the change starts from")
    parser.add_argument("--with", dest="after", help="the hash of a commit or a tree to compare with the base")
    args = parser.parse_args()
    base, after = args.base, args.after or "HEAD"
    try:
        before = base if args.after else git("merge-base", base, "HEAD").strip()
    except subprocess.CalledProcessError as error:
        sys.exit(
            f"changed-assertions: cannot compare HEAD with {base}. To download the missing commits, run `git fetch`. In a shallow clone, run `git fetch --unshallow`. {error.stderr}"
        )

    patterns = [f":/*.{ending}" for ending in LANGUAGES]
    files = git("diff", "-z", "--no-renames", "--name-only", before, after, "--", *patterns).split("\0")[:-1]
    if args.after or not all(TEST_FILE.search(file) for file in files):
        print_list(
            "Test assertions changed or removed",
            "For each assertion below, check that a test still covers the same behavior:",
            only_in_first(before, after, files, ASSERTIONS),
        )

    print_list(
        "New skipped tests",
        "For each mark below, check that there is a good reason to skip the test:",
        only_in_first(after, before, files, SKIPS),
    )


if __name__ == "__main__":
    main()
