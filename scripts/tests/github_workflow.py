"""Reads a workflow file of GitHub (https://github.com/), and finds the jobs that run after an event.

test-pick-checks.py uses these functions to compare the merge queue, the run on main,
and the nightly run.

`jobs_after` reads the condition of each job as GitHub does. If GitHub skips a job, it
also skips each job that needs it and has no `always()` or `cancelled()` in its
condition. The function treats every output of a job as `false`. In ci.yml, that value
means that a job has to run. The merge queue may skip a job that the changed files
cannot affect, but the test needs every job that the merge queue can run.

If a condition has a word that `VALUES` does not list, the function fails with a
`KeyError`. Add the word to `VALUES`.

We also looked at two tools:

- actionlint (https://github.com/rhysd/actionlint) finds mistakes in a condition.
  It does not list the jobs that run.
- act (https://github.com/nektos/act) can list the jobs for an event, but its list
  also has the jobs that their conditions skip.
"""

import re
import textwrap

from ast_grep_py import SgRoot

VALUES = {
    "&&": " and ",
    "||": " or ",
    "!": " not ",
    "always()": "True",
    "cancelled()": "False",
    "github.ref": "'refs/heads/main'",
    "vars.MIRROR_URL": "'an address'",
    "vars.WINDOWS_TESTS": "'true'",
}
WORD = re.compile(r"'[^']*'|[\w.-]+(?:\(\))?|&&|\|\||!(?!=)")


def read_yaml(text):
    """Returns the values in a YAML file. Each value is a list, a mapping, or text.

    Our other checks already install ast-grep (https://ast-grep.github.io/), which can
    read YAML, so we do not add PyYAML (https://pyyaml.org/).
    """
    anchors = {}

    def value(node):
        kind = node.kind()
        parts = [part for part in node.children() if part.is_named() and part.kind() != "comment"]
        if kind in {"block_mapping", "flow_mapping"}:
            pairs = [(pair.field("key"), pair.field("value")) for pair in parts]
            return {value(key): value(item) if item else "" for key, item in pairs}

        if kind in {"block_sequence", "flow_sequence"}:
            return [value(part) for part in parts]

        if kind == "alias":
            return anchors[node.text().removeprefix("*")]

        if kind == "block_scalar":
            style, _, lines = node.text().partition("\n")
            lines = textwrap.dedent(lines).strip("\n")
            return lines.replace("\n", " ") if style.startswith(">") else lines

        if kind in {"double_quote_scalar", "single_quote_scalar"}:
            return node.text()[1:-1]

        if kind == "plain_scalar":
            return " ".join(node.text().split())

        if not parts:
            raise ValueError(f"read_yaml cannot read this part of the file: {node.text()}")

        found = value(parts[-1])
        if parts[0].kind() == "anchor":
            anchors[parts[0].text().removeprefix("&")] = found

        return found

    return value(SgRoot(text, "yaml").root())


def is_met(condition, event):
    def in_python(word):
        text = word[0]
        if text.startswith("'"):
            return text
        if re.fullmatch(r"needs\.[\w-]+\.outputs\.\w+", text):
            return "'false'"
        return repr(event) if text == "github.event_name" else VALUES[text]

    condition = condition.removeprefix("${{").removesuffix("}}")
    return bool(eval(WORD.sub(in_python, condition).strip(), {}))  # noqa: S307 - the text is from our own workflow file


def jobs_after(event, jobs):
    runs = {}
    for name, job in jobs.items():
        needs = job.get("needs", [])
        needs = [needs] if isinstance(needs, str) else needs
        condition = job.get("if", "'true'")
        ignores_needs = re.search(r"(always|cancelled)\(\)", condition)
        runs[name] = is_met(condition, event) and (bool(ignores_needs) or all(runs[need] for need in needs))
    return sorted(name for name, run in runs.items() if run)
