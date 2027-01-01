"""Finds the files of this repository that a test of our scripts opens by name.

For each test, test-pick-checks.py calls `files_read_by`. It then checks that a change
to one of these files starts the test. Many tests make a small repository of their own
and write files there, such as docs/VISION.md. This repository has files with the same
names, so a search for the names alone would report far too many files. To avoid that,
these functions work out where each path starts:

- In a Python (https://www.python.org/) test, a path has to start from `__file__` or
  from `Path.cwd()`, as in `ROOT / "docs" / "VISION.md"`.
- In a shell test, a path has to start from `$(pwd)`, or from a variable such as
  `root`, set by `root=$(pwd)`. Some paths have neither. They start from the folder
  that the test runs in, which is the root of the repository until the test moves to
  another folder with `cd`. These functions skip such a path after the `cd`, and
  inside a shell function.

The functions cannot find a file that only a script opens while a test runs the
script, or a path that a test puts together in another way. strace
(https://strace.io/) lists every file that a test opens, but it runs only on Linux,
and it needs several minutes for all our tests.
"""

import ast
import re
from pathlib import Path

from ast_grep_py import SgRoot

ROOT = Path(__file__).resolve().parents[2]
# These two commands print the root of the repository. Our shell tests are two folders
# below the root.
THIS_FOLDER = r"""\$\((?:pwd|cd "\$\(dirname "\$0"\)/\.\./\.\." && pwd)\)"""
ROOT_VARIABLE = re.compile(rf"""^(\w+)="?{THIS_FOLDER}"?$""", re.MULTILINE)
COMMENT_LINE = re.compile(r"^\s*#.*$", re.MULTILINE)


def files_read_by(test):
    """Returns the files that the test opens. Each name starts from the root of the repository."""
    text = (ROOT / test).read_text(encoding="utf-8")
    paths = python_paths(text, ROOT / test) if test.endswith(".py") else shell_paths(text)
    return {path.relative_to(ROOT).as_posix() for path in paths if path.is_relative_to(ROOT) and path.is_file()}


def python_paths(text, test):
    """Returns every path in a Python test that starts from a folder of this repository."""
    tree = ast.parse(text)
    values = {}

    def add(target, value):
        if isinstance(target, ast.Name):
            values[target.id] = values.get(target.id, set()) | values_of(value, values, test)

    for node in ast.walk(tree):
        if isinstance(node, ast.Assign):
            add(node.targets[0], node.value)
        elif isinstance(node, (ast.For, ast.comprehension)):
            add(node.target, node.iter)

    found = [values_of(node, values, test) for node in ast.walk(tree) if isinstance(node, ast.expr)]
    return {value for group in found for value in group if isinstance(value, Path)}


def values_of(node, values, test):
    """Returns the texts and the paths that can be the value of the expression.

    `values` has the values of each variable. For any other type of expression, the
    function returns an empty set.
    """
    match node:
        case ast.Constant(value=str(text)):
            return {text}
        case ast.Name(id=name):
            return values.get(name, set())
        case ast.Tuple(elts=items) | ast.List(elts=items) | ast.Set(elts=items):
            return {value for item in items for value in values_of(item, values, test)}
        case ast.Call(func=ast.Name(id="Path"), args=[ast.Name(id="__file__")]):
            return {test}
        case ast.Call(func=ast.Attribute(value=ast.Name(id="Path"), attr="cwd")):
            return {ROOT}

    return paths_from_a_path(node, values, test)


def paths_from_a_path(node, values, test):
    """Returns the paths that the expression makes from another path, as in `folder.parent` or `folder / name`."""

    def paths(part):
        return {value for value in values_of(part, values, test) if isinstance(value, Path)}

    match node:
        case ast.Call(func=ast.Attribute(value=start, attr="resolve")):
            return paths(start)
        case ast.Call(func=ast.Attribute(value=start, attr="glob" | "rglob" as way), args=[ast.Constant(value=name)]):
            return {path for folder in paths(start) for path in getattr(folder, way)(name)}
        case ast.Attribute(value=start, attr="parent"):
            return {path.parent for path in paths(start)}
        case ast.Subscript(value=ast.Attribute(value=start, attr="parents"), slice=ast.Constant(value=steps)):
            return {path.parents[steps] for path in paths(start)}
        case ast.BinOp(left=start, op=ast.Div(), right=rest):
            return {path / name for path in paths(start) for name in values_of(rest, values, test)}

    return set()


def shell_paths(text):
    """Returns every path in a shell test that starts from the root of this repository."""
    roots = [THIS_FOLDER, *(rf"\$\{{?{name}\}}?(?!\w)" for name in ROOT_VARIABLE.findall(text))]
    from_root = re.compile(rf"(?:{'|'.join(roots)})(?:/([\w./-]+))?")
    found = {ROOT / name for name in from_root.findall(COMMENT_LINE.sub("", text))}
    in_root = True
    for command in SgRoot(text, "bash").root().find_all(any=[{"kind": "command"}, {"kind": "file_redirect"}]):
        words = [part.text().strip("\"'") for part in command.children()]
        # A `cd` at the start of a line moves the test to another folder. A `cd` in the
        # middle of a line usually runs in a subshell, so the test stays in its folder.
        if words[0] == "cd" and command.range().start.column == 0:
            in_root = from_root.fullmatch(words[-1]) is not None
        elif in_root and words[0] not in {">", ">>"}:
            # A function runs when the test calls it. By then, the test may be in another
            # folder.
            in_function = "function_definition" in {outer.kind() for outer in command.ancestors()}
            found |= set() if in_function else {ROOT / word for word in words}

    return found
