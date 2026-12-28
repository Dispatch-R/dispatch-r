"""Reads settings.toml, the file with everything that is different in each project.

settings.example.toml explains each setting. Git ignores the file with the real values, because it is private.
"""

import tomllib
from pathlib import Path

FILE = Path(__file__).resolve().parent / "settings.toml"
MOUNTS = Path("/proc/mounts")


def read(file):
    """Returns the settings. If the file does not exist, returns no settings, and the plugin does nothing."""
    return tomllib.loads(file.read_text(encoding="utf-8")) if file.is_file() else {}


SETTINGS = read(FILE)
FILES = Path(SETTINGS.get("files", "/no/settings"))
MARK = SETTINGS.get("mark", "")
CLONES = Path(SETTINGS.get("clones", "/no/settings"))
REPOSITORY = SETTINGS.get("repository", "")
OWNER = SETTINGS.get("owner", {}).get("name", "")
OWNER_WORDS = SETTINGS.get("owner", {}).get("words", "")
# DECIDE is the command that saves the decision about a new thread. DECISIONS is the folder that has the saved
# decisions.
DECIDE = SETTINGS.get("threads", {}).get("decide", "")
DECISIONS = SETTINGS.get("threads", {}).get("decisions", "")
CHECK_REVIEWERS = SETTINGS.get("reviewers", {}).get("check", False)


def in_project():
    """Returns whether this computer belongs to the project that the settings describe."""
    if MARK:
        return MOUNTS.is_file() and MARK in MOUNTS.read_text(encoding="utf-8")
    return FILES.is_dir()
