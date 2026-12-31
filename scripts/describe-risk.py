#!/usr/bin/env python3
"""Writes the risk text that goes at the top of a pull request's description.

A person who reviews on a phone sees only a small part of a long change. The
script reads the change with git and prints the risk text in Markdown. The risk
text gives a risk level and the reason for it. It also lists what the change
edits, such as protected files, checks, and requirements. Usage:

    python3 scripts/describe-risk.py origin/main

With `--description FILE`, the script adds the risk text to the top of the
description in FILE and prints the result. If the description already has a risk
text, the script replaces that text. The script only reads FILE. The
workflow .github/workflows/risk.yml uses this option.

The script picks the risk level from what the change edits:

- High: a protected file, the decision record on train safety, or code that
  replaces, moves, or deletes the files of a layout, or that decides which of
  those files may change.
- Medium: any other part of the program, a check, a tool for developers, a
  rule of the project, a requirement, or a decision record. The level is also
  medium if a change rewrites or removes a test assertion, or edits a file that
  is neither a test nor a document.
- Low: only tests, comments, or other documents.

If the only edits to a Rust (https://www.rust-lang.org/) file are in its
comments, the script ignores that file when it picks the level. If a change edits
only the comments of a protected file, the level is still high.

The labeler action (https://github.com/actions/labeler) can label a pull request
by its changed files. We also need the names of the requirements that changed.
Danger (https://danger.systems/) writes a comment below the description, and a
person on a phone has to scroll to reach that comment. With Danger, we would
still need our own code to find out what the change edits.
"""

import argparse
import importlib.util
import re
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
START, END = "<!-- risk: start -->", "<!-- risk: end -->"
# A longer list of names would fill the screen of a phone.
NAMES_SHOWN = 7
OLD_TEXT = re.compile(rf"{START}.*?{END}\s*", re.DOTALL)

PROTECTED_LIST = "docs/process/protected-files.txt"
TRAIN_SAFETY = re.compile(r"docs/architecture/0010-")
LAYOUT_FILES = re.compile(
    r"crates/dispatchrr-layout-save/src/|crates/dispatchrr-server-shell/src/"
    r"(backups|database_copier|database_copy|database_restore|in_use_mark|layout_access|layout_files|open_layout)[./]"
)
CHECKS = re.compile(
    r"^\.(agents|aislop|ast-grep|cargo|claude|github|vale)/|(scripts|tools)/(?!(.*/)?tests/)"
    r"|(^|/)(\.gitattributes|\.pre-commit-config\.yaml|\.vale\.ini|\.markdownlint-cli2\.yaml|\.jscpd\.json|\.cargo-crap\.toml)$"
    r"|^(_typos|clippy|deny|l10n|lychee|ruff|rustfmt)\.toml$"
)
RULES = re.compile(
    r"(AGENTS|AI_POLICY|CLAUDE|CODE_QUALITY|CONTRIBUTING)\.md$|docs/(REQUIREMENTS|VISION)\.md$|docs/(process|requirements)/.*\.md$"
)
PROGRAM_SETTINGS = {"Cargo.lock", "Dockerfile", "rust-toolchain.toml"}
RECORD = re.compile(r"docs/architecture/(\d{4})-")
DOCUMENT = re.compile(r"\.md$|^docs/")
REQUIREMENT_FILES = ("docs/REQUIREMENTS.md", "docs/requirements/")
REQUIREMENT = re.compile(r"^- \*\*([A-Z]+-\d+)\b(.*?)(?=^- \*\*[A-Z]+-\d+\b|^#|\Z)", re.MULTILINE | re.DOTALL)


def load(name):
    """Loads another script. An import statement cannot load our scripts, because their names have hyphens."""
    spec = importlib.util.spec_from_file_location(name, SCRIPTS / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


change_size = load("check-change-size")
changed_assertions = load("changed-assertions")
git = change_size.git


def read(commit, path):
    """Returns the text of a file in a commit. If the commit does not have the file, the text is empty."""
    return git("show", f"{commit}:{path}") if git("ls-tree", "--name-only", commit, "--", path) else ""


def edits_code(base, path):
    """If a change to a Rust file only touches comments and blank lines, returns false."""
    if not path.endswith(".rs"):
        return True

    diff = git("diff", "-U0", base, "HEAD", "--", path)
    lines = [line[1:].strip() for line in diff[diff.find("\n@@") :].splitlines() if line[:1] in ("+", "-")]
    return any(line and not line.startswith("//") for line in lines)


def requirements(commit, paths):
    """Returns a dictionary from each requirement's ID to the words of its text."""
    return {name: text.split() for path in paths for name, text in REQUIREMENT.findall(read(commit, path))}


def changed_requirements(base, paths):
    files = [path for path in paths if path.startswith(REQUIREMENT_FILES)]
    before, after = requirements(base, files), requirements("HEAD", files)
    changed = [name for name in before.keys() | after.keys() if before.get(name) != after.get(name)]
    return sorted(changed, key=lambda name: (name.split("-")[0], int(name.split("-")[1])))


def protected_files(base, paths):
    # One change can take a file off the protected list and also edit that file. The
    # script reads the old list too, so that it still finds the file.
    listed = {*read(base, PROTECTED_LIST).splitlines(), *read("HEAD", PROTECTED_LIST).splitlines()}
    return [path for path in paths if path in listed]


def level(protected, assertions, paths):
    """Returns the risk level and the reason for it."""
    program = [path for path in paths if change_size.is_shipped(path) or path in PROGRAM_SETTINGS]
    tests = changed_assertions.TEST_FILE
    unknown = [path for path in paths if not tests.search(path) and not DOCUMENT.search(path)]
    reasons = [
        ("high", protected, "The change edits a protected file."),
        ("high", any(map(TRAIN_SAFETY.match, paths)), "The change edits the rules for train safety."),
        ("high", any(map(LAYOUT_FILES.match, paths)), "The change edits code that changes the files of a layout."),
        ("medium", program, "The change edits the program."),
        ("medium", any(map(CHECKS.search, paths)), "The change edits a check or a tool for developers."),
        ("medium", any(map(RECORD.match, paths)), "The change edits a decision record."),
        ("medium", any(map(RULES.match, paths)), "The change edits the project's rules or requirements."),
        ("medium", assertions, "The change rewrites or removes a test assertion."),
        ("medium", unknown, "The change edits a file that is neither a test nor a document."),
        ("low", True, "The change edits only tests, comments, or other documents."),
    ]
    return next((risk, reason) for risk, applies, reason in reasons if applies)


def count(number, one, many):
    return f"{number} {one if number == 1 else many}"


def removed_assertions(base):
    """Counts the test assertions that the change rewrote or removed, also if it edits only tests."""
    patterns = [f":/*.{ending}" for ending in changed_assertions.LANGUAGES]
    files = git("diff", "--no-renames", "--name-only", base, "HEAD", "--", *patterns).splitlines()
    return len(list(changed_assertions.only_in_first(base, "HEAD", files, changed_assertions.ASSERTIONS)))


def describe(base):
    paths = git("diff", "--no-renames", "--name-only", base, "HEAD").splitlines()
    protected = protected_files(base, paths)
    paths = [path for path in paths if edits_code(base, path)]
    checks = [path for path in paths if CHECKS.search(path)]
    named = changed_requirements(base, paths)
    records = sorted({found[1] for found in map(RECORD.match, paths) if found})
    size = change_size.check(argparse.Namespace(base=base))
    assertions = removed_assertions(base)
    risk, reason = level(protected, assertions, paths)

    facts = [
        size and f"{count(size, 'line', 'lines')} of the program changed. The limit is {change_size.LIMIT}.",
        list_changed(short_names(protected), "protected file", "protected files"),
        list_changed(short_names(checks), "check or tool for developers", "checks or tools for developers"),
        named and list_changed(named, "requirement", "requirements"),
        records and list_changed(records, "decision record", "decision records"),
        assertions and f"{count(assertions, 'test assertion', 'test assertions')} changed or removed.",
    ]
    found = "\n".join(f"- {fact}" for fact in facts if fact)
    return f"{START}\n**Risk: {risk}.** {reason}\n\n**This pull request touches:**\n\n{found}\n{END}"


def short_names(files):
    """Returns the name of each file and its folder. Without the folder, two files named mod.rs would look the same.
    The names are formatted as code. If a name such as `ruff.toml` is not code, the wording check reads a part of it as
    the name of a project. The check then asks for a link to the project.
    """
    return ["`" + "/".join(file.split("/")[-2:]) + "`" for file in files]


def list_changed(names, one, many):
    """Returns a sentence that counts the changed items and names the first few."""
    if not names:
        return f"No {many} changed."

    more = f", and {len(names) - NAMES_SHOWN} more" if len(names) > NAMES_SHOWN else ""
    return f"{count(len(names), one, many)} changed: {', '.join(names[:NAMES_SHOWN])}{more}."


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base", help="the branch or commit to compare with HEAD")
    parser.add_argument(
        "--description", type=Path, metavar="FILE", help="put the risk text at the top of the description in this file"
    )
    args = parser.parse_args()

    text = describe(git("merge-base", args.base, "HEAD").strip())

    if args.description:
        text = f"{text}\n\n{OLD_TEXT.sub('', args.description.read_text(encoding='utf-8')).strip()}".strip()

    print(text)


if __name__ == "__main__":
    main()
