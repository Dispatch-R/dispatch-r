#!/usr/bin/env python3
"""Builds the file that you upload to Claude or install in Claude Code (https://claude.com/product/claude-code).

    python3 agent-workflow/plugin/build.py --settings SETTINGS.toml --out dispatch-r-rules.zip

The programs in this folder are the same for everybody. The settings are not in the repository, because they are
private. This script puts both into one zip file. Never publish the zip file, because it has your settings.

Claude Code can also ask for settings when you turn on a plugin
(https://code.claude.com/docs/en/plugins-reference). We use a file, because `pile.py` also needs the settings in other
tools. The documentation does not explain whether Claude Code can ask in a session on claude.ai.

The script needs Python (https://www.python.org/) 3.11 or later. If a setting is missing or unknown, the script exits with status 1.
"""

import argparse
import sys
import tomllib
import zipfile
from pathlib import Path

PLUGIN = Path(__file__).resolve().parent
EXAMPLE = PLUGIN / "settings.example.toml"
# The script gives this time to every file in the zip file. If the source and the settings stay the same, the zip file
# then stays the same too.
TIME = (2026, 1, 1, 0, 0, 0)


def names(settings):
    """Returns the name of each setting, such as {"files", "owner.name"}."""
    inside = {f"{table}.{key}" for table, one in settings.items() if isinstance(one, dict) for key in one}
    return {key for key, one in settings.items() if not isinstance(one, dict)} | inside


def problems_of(written):
    """Returns a line for each missing or unknown setting. settings.example.toml has every setting."""
    try:
        given = names(tomllib.loads(written))
    except tomllib.TOMLDecodeError as error:
        return [f"The script cannot read the settings: {error}"]
    wanted = names(tomllib.loads(EXAMPLE.read_text(encoding="utf-8")))
    missing = [f"The setting {name} is missing." for name in sorted(wanted - given)]
    return missing + [f"{name} is not a setting." for name in sorted(given - wanted)]


def source_files():
    """Lists the files that an installed plugin needs. The list leaves out the tests and this script."""
    hooks = [file for file in (PLUGIN / "hooks").iterdir() if file.suffix in {".py", ".json"}]
    return sorted([PLUGIN / ".claude-plugin/plugin.json", PLUGIN / "README.md", *hooks])


def build(written, out):
    with zipfile.ZipFile(out, "w") as made:
        for file in source_files():
            made.writestr(zipfile.ZipInfo(str(file.relative_to(PLUGIN)), TIME), file.read_bytes())
        made.writestr(zipfile.ZipInfo("hooks/settings.toml", TIME), written)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--settings", type=Path, required=True, help="your copy of settings.example.toml")
    parser.add_argument("--out", type=Path, required=True, help="where to write the zip file")
    arguments = parser.parse_args()

    written = arguments.settings.read_text(encoding="utf-8")
    if problems := problems_of(written):
        sys.exit("\n".join(problems))
    build(written, arguments.out)
    print(f"Wrote {arguments.out}. Never publish it, because it has your settings.")


if __name__ == "__main__":
    main()
