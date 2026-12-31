#!/usr/bin/env python3
"""Finds structs and enums that have the same field or variant names.

If two types have the same fields, each new field has to be added to both types.
A person can easily forget one of the types. The script reads the Rust
(https://www.rust-lang.org/) code in `crates/`. It compares the field names of a
struct or the variant names of an enum with the names in the other types.
`RoadName` and `road_name` count as the same name. If only one of two names has
an ending such as `_name` or `_number`, the script ignores the ending. For
example, `road` matches either `road_name` or `road_number`. But `road_name`
does not match `road_number`. `ENDINGS` lists every ending.

If two types share at least four names, and those are at least 60% of the names
in the smaller type, the script reports the two types. It always compares types
in the same crate. If two crates are both Dispatch-R crates, or if one depends
on the other, the script also compares types across the two crates. The script
skips code that only tests use.

If two types are listed together in `scripts/separate-types.toml`, the script
does not report them. See the comment at the top of that file.

The script reads the code with tree-sitter (https://tree-sitter.github.io/) and
its Rust grammar. `.pre-commit-config.yaml` and `tools/requirements-dev.txt` set
the version of both. Run the check from the repository root:

    pre-commit run check-repeated-names --all-files

Lists every found problem. If anything is wrong, the script exits with status 1.

A reviewer needs a list of the new types in a change. An older type with a new
set of field or variant names is also on the list. To print the list, give the
script two commits or trees:

    pip install -r tools/requirements-dev.txt
    python3 scripts/check-repeated-names.py --new-types BEFORE AFTER

The script prints each type on the list. Below it, the script prints up to five
types that share at least two names with it. Types can share names by chance. A
reviewer decides whether the types hold the same facts.
scripts/write-review-brief.py copies the list into the brief.

Similar tools: jscpd (https://jscpd.dev/) looks for runs of the same code. If
two types list the same fields in a different order, jscpd misses them.
cargo-scan-dupes (https://codeberg.org/DannyStoll/cargo-scan-dupes) compares
structs only with structs, and enums only with enums. ast-grep
(https://ast-grep.github.io/) looks at one file at a time. similarity-rs
(https://github.com/mizchi/similarity) has no list for types that have to be
separate.
"""

import argparse
import io
import re
import subprocess
import sys
import tarfile
from collections import Counter, namedtuple
from itertools import combinations
from pathlib import Path, PurePosixPath

import tomli
import tree_sitter_rust
from tree_sitter import Language, Parser

SEPARATE_TYPES = Path("scripts/separate-types.toml")
# Types that have nothing to do with each other often share three names.
FEWEST_SHARED_NAMES = 4
SMALLEST_SHARE = 0.6
FEWEST_FOR_A_REVIEWER = 2
MOST_FOR_A_REVIEWER = 5
OUR_PREFIX = "dispatchrr-"
# A field named `color` and a field named `color_code` probably hold the same fact.
ENDINGS = ["code", "id", "key", "name", "number", "text"]
ENDING = re.compile("|".join(f"(?<=.)(_{ending}|{ending.title()})$" for ending in ENDINGS))
MEMBERS = {
    "struct_item": ("struct", "field_declaration"),
    "enum_item": ("enum", "enum_variant"),
}

RustType = namedtuple("RustType", "crate name keyword names place")


def is_test_code(node):
    """Looks for `#[cfg(test)]` in the lines above an item."""
    above = node.prev_named_sibling
    while above and above.type in {"attribute_item", "line_comment", "block_comment"}:
        if above.text == b"#[cfg(test)]":
            return True
        above = above.prev_named_sibling
    return False


def items_in(node):
    for child in node.named_children:
        if is_test_code(child):
            continue
        if child.type in MEMBERS:
            yield child
        yield from items_in(child)


def as_key(name):
    """Returns the name in lower case with no `_`, so `RoadName` matches `road_name`."""
    return name.replace("_", "").lower()


def names_in(item, member_type):
    """Reads the names in one type."""
    body = item.child_by_field_name("body")
    members = body.named_children if body else []
    names = [member.child_by_field_name("name").text.decode() for member in members if member.type == member_type]
    return {as_key(name): name for name in names}


def types_in(path, contents, crate):
    tree = Parser(Language(tree_sitter_rust.language())).parse(contents)
    for item in items_in(tree.root_node):
        keyword, member_type = MEMBERS[item.type]
        name = f"{crate}::{item.child_by_field_name('name').text.decode()}"
        place = f"{path}:{item.start_point.row + 1}"
        yield RustType(crate, name, keyword, names_in(item, member_type), place)


def read_crates(paths, read):
    """Reads the types in every crate and the dependencies of each crate.

    The function `read` takes a path and returns the contents of the file.
    """
    types, dependencies = [], {}
    # A Cargo.toml file deeper in the folder of a crate can be test data.
    manifests = [path for path in paths if path.name == "Cargo.toml" and str(path.parent.parent) == "crates"]
    for manifest in sorted(manifests):
        settings = tomli.loads(read(manifest).decode())
        crate = settings["package"]["name"]
        dependencies[crate] = set(settings.get("dependencies", {}))
        source = manifest.parent / "src"
        for path in sorted(path for path in paths if path.suffix == ".rs" and source in path.parents):
            if "tests" not in path.with_suffix("").parts:
                types.extend(types_in(path, read(path), crate))

    return types, dependencies


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, check=True).stdout


def read_tree(tree):
    """Reads the crates of a commit or a tree. If there are no crates, the function finds no types."""
    if not git("ls-tree", tree, "crates"):
        return [], {}

    with tarfile.open(fileobj=io.BytesIO(git("archive", "--format=tar", tree, "crates"))) as archive:
        files = {PurePosixPath(file.name): file for file in archive if file.isfile()}
        return read_crates(files, lambda path: archive.extractfile(files[path]).read())


def are_related(one, other, dependencies):
    if one == other or other in dependencies[one] or one in dependencies[other]:
        return True
    return one.startswith(OUR_PREFIX) and other.startswith(OUR_PREFIX)


def without_endings(names):
    """Returns a dictionary of the names that have an ending. The key for `road_name` is `road`."""
    return {as_key(name[: ending.start()]): name for name in names if (ending := ENDING.search(name))}


def shared_names(one, other):
    """Lists the names that both types have. If the names differ by an ending, the second type's name is in brackets."""
    shared = [name for key, name in one.names.items() if key in other.names]
    rest = {key: name for key, name in one.names.items() if key not in other.names}
    other_rest = {key: name for key, name in other.names.items() if key not in one.names}
    shorter, other_shorter = without_endings(rest.values()), without_endings(other_rest.values())
    shared += [f"{name} ({other_shorter[key]})" for key, name in rest.items() if key in other_shorter]
    shared += [f"{shorter[key]} ({name})" for key, name in other_rest.items() if key in shorter]
    return shared


def repeats(types, dependencies):
    """Finds the pairs of types that share too many names."""
    for one, other in combinations(types, 2):
        shared = shared_names(one, other)
        smaller = min(len(one.names), len(other.names))
        if len(shared) < FEWEST_SHARED_NAMES or len(shared) < SMALLEST_SHARE * smaller:
            continue
        if are_related(one.crate, other.crate, dependencies):
            yield one, other, shared


def list_problems(entry, found):
    """Finds what is wrong with one entry of the list of separate types."""
    if not entry.get("reason", "").strip():
        yield f"{SEPARATE_TYPES}: give a reason for the entry with {entry['types'][0]}."
    for one, other in combinations(entry["types"], 2):
        if (one, other) not in found and (other, one) not in found:
            yield (
                f"{SEPARATE_TYPES}: {one} and {other} do not share enough names to be in one entry."
                " Take one of the two out of the entry, or delete the whole entry."
            )


def is_listed(one, other, entries):
    """If both types have the same name, the entry has to hold that name twice."""
    return any(Counter([one.name, other.name]) <= Counter(entry["types"]) for entry in entries)


def similar_types(new, types, dependencies):
    """Finds the types that share the most names with a new type. Returns each of those types with the shared names."""
    others = [other for other in types if other is not new and are_related(new.crate, other.crate, dependencies)]
    pairs = [(other, shared_names(new, other)) for other in others]
    similar = [(other, shared) for other, shared in pairs if len(shared) >= FEWEST_FOR_A_REVIEWER]
    return sorted(similar, key=lambda pair: -len(pair[1]))[:MOST_FOR_A_REVIEWER]


def list_new_types(before, after):
    """If a crate gets a second type with the same name and fields, one of the two is on the list."""
    old = Counter((each.name, frozenset(each.names)) for each in read_tree(before)[0])
    types, dependencies = read_tree(after)
    for new in types:
        key = (new.name, frozenset(new.names))
        if old[key]:
            old[key] -= 1
            continue

        print(f"- `{new.place}`: the {new.keyword} `{new.name}`")
        for other, shared in similar_types(new, types, dependencies):
            print(f"  - `{other.place}`: the {other.keyword} `{other.name}` shares {', '.join(shared)}")


def check():
    entries = tomli.loads(SEPARATE_TYPES.read_text(encoding="utf-8")).get("separate", [])
    repeated, found = [], set()
    for one, other, shared in repeats(*read_crates(list(Path("crates").rglob("*")), Path.read_bytes)):
        found.add((one.name, other.name))
        if not is_listed(one, other, entries):
            repeated.append(
                f"{one.place}: the {one.keyword} {one.name} and the {other.keyword} {other.name} ({other.place})"
                f" share {len(shared)} names: {', '.join(shared)}"
            )
    wrong_entries = [problem for entry in entries for problem in list_problems(entry, found)]

    for problem in repeated + wrong_entries:
        print(problem)
    if repeated:
        print(
            "Write the shared fields in one type, and use that type in both places."
            " If the values have different types, try a generic type."
            f" If a shared type would cause a problem, add an entry to {SEPARATE_TYPES}."
            " Name that problem in the entry.",
            file=sys.stderr,
        )
    return 1 if repeated or wrong_entries else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--new-types",
        nargs=2,
        metavar=("BEFORE", "AFTER"),
        help="list each type with a new set of names in AFTER, with the types that share names with it",
    )
    trees = parser.parse_args().new_types
    if not trees:
        return check()

    try:
        list_new_types(*trees)
    except subprocess.CalledProcessError as error:
        sys.exit(error.stderr.decode().strip())

    return 0


if __name__ == "__main__":
    sys.exit(main())
