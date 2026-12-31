#!/usr/bin/env python3
"""Joins your change with the newest main branch and checks the result.

    python3 scripts/check-with-main.py compile
    python3 scripts/check-with-main.py mutants
    python3 scripts/check-with-main.py push

Main can move while you work. Your change can compile by itself and still fail
after it is joined with the newest main. Each of these commands fetches main and
joins it with your change in the folder target/with-main. Your own files stay as
they are. If git finds a conflict, the script lists the files that have a
conflict and exits with status 1.

`compile` then compiles the result. The script skips that step unless both main
and your change have new code. If only your change has new code, Clippy
(https://github.com/rust-lang/rust-clippy) has already compiled it.

`mutants` runs cargo-mutants (https://mutants.rs/) on the lines of Rust
(https://www.rust-lang.org/) that you changed. cargo-mutants breaks the code on
purpose. If every test still passes after an edit, the code needs a better test.
If every edit makes a test fail, the script saves an empty file. The file goes
into the folder mutation-records inside the .git folder.

`push` does the same as `compile` for the commit that you push. Then it looks for
the file that `mutants` saved. If the file is missing, the script exits with
status 1.

If you add --dry-run, the script stops before it writes to target/with-main. It
prints the command that it would run there.

If the script cannot reach the network, it prints a message and uses the main
branch that you fetched last. If your Git (https://git-scm.com/) is older than
2.38, the script prints a message and checks nothing. If you changed Rust code
and cargo-mutants or cargo-nextest (https://nexte.st/) is missing, `mutants`
fails. `push` fails too, unless the mutation tests have already passed.

On a pull request, GitHub (https://github.com/) makes the same checks. Its merge
queue also runs every test on the joined code. The script joins the branches with
`git merge-tree`, because that command never touches your files. A merge in a new
worktree would leave a worktree that the script has to remove.
"""

import argparse
import contextlib
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

try:
    import fcntl
except ImportError:
    fcntl = None  # nomut - only Windows has no module fcntl

MAIN = "refs/remotes/origin/main"
FETCH_SECONDS = 60
CONFLICT = 1
UNKNOWN_OPTION = 129
HOW_TO_JOIN = (
    "To repair this, first join your branch with the newest main."
    " If you have not pushed your branch, run `git rebase origin/main`."
    " If you have pushed it, run `git merge origin/main`."
)
# Cargo (https://doc.rust-lang.org/cargo/) reads the code and its settings from these
# paths.
CODE = ("crates", "Cargo.toml", "Cargo.lock", ".cargo", "rust-toolchain.toml")


class CheckError(Exception):
    """The check could not run."""


class Problem(Exception):
    """The change has a problem, or a tool is missing."""


class Skipped(Exception):
    """This computer has no copy of main, or its Git is too old."""


def run_git(*arguments, index=None, text="", seconds=None):
    """Runs git and returns the finished process. The function does not check whether git failed."""
    environment = os.environ | ({"GIT_INDEX_FILE": str(index)} if index else {})
    return subprocess.run(
        ["git", *arguments],
        env=environment,
        input=text,
        timeout=seconds,
        capture_output=True,
        # A changed file can have bytes that are not UTF-8.
        encoding="utf-8",
        errors="surrogateescape",
        check=False,
    )


def git(*arguments, **settings):
    """Runs git and returns what it printed. If git fails, the check cannot run."""
    done = run_git(*arguments, **settings)
    if done.returncode != 0:
        raise CheckError(f"git {' '.join(arguments)}: {done.stderr.strip()}")

    return done.stdout.rstrip("\n")


def fetch_main():
    """Fetches main and returns its newest commit. If the fetch fails, the function uses main as you fetched it last."""
    try:
        git("fetch", "--quiet", "--no-tags", "origin", f"+refs/heads/main:{MAIN}", seconds=FETCH_SECONDS)
    except (CheckError, subprocess.TimeoutExpired):
        print("The script could not fetch main. It uses the main branch that you fetched last.")

    # Another fetch can move `origin/main` while this script runs. For that reason,
    # the script looks up the commit only once.
    found = run_git("rev-parse", "--verify", "--quiet", MAIN)
    if found.returncode != 0:
        raise Skipped("this clone has no copy of the main branch of `origin`.")

    return found.stdout.strip()


def branch_point(newest, commit):
    """Returns the newest commit that is part of both main and the history of a commit."""
    done = run_git("merge-base", newest, commit)
    if done.returncode != 0:
        raise CheckError(
            "git could not find where your branch left main. If your clone is shallow, run `git fetch --unshallow`."
        )

    return done.stdout.strip()


def commit_of_my_files():
    """Makes a commit of all your files. No branch points at the commit, and nothing is staged."""
    with tempfile.TemporaryDirectory() as folder:
        # The function starts from a copy of your index. In an empty index,
        # `git add` would skip a committed file that .gitignore names.
        index = Path(folder, "index")
        shutil.copy(git("rev-parse", "--git-path", "index"), index)
        git("add", "--all", index=index)
        tree = git("write-tree", index=index)

    who = ("-c", "user.name=check", "-c", "user.email=check@example.invalid")
    return git(*who, "commit-tree", tree, "-p", "HEAD", "-m", "My files")


def join(newest, commit):
    """Joins a commit with main and returns the tree of the result."""
    branch_point(newest, commit)
    done = run_git("merge-tree", "--write-tree", "--name-only", "--no-messages", newest, commit)
    if done.returncode == CONFLICT:
        files = "\n".join(f"  {name}" for name in done.stdout.splitlines()[1:])
        raise Problem(f"Your change has a conflict with the newest main branch in these files:\n{files}\n{HOW_TO_JOIN}")

    if done.returncode == UNKNOWN_OPTION:
        raise Skipped("it needs Git 2.38 or newer (https://git-scm.com/).")

    if done.returncode != 0:
        raise CheckError(f"git merge-tree: {done.stderr.strip()}")

    return done.stdout.strip()


def changed_code(before, after):
    return git("diff", "--name-only", before, after, "--", *CODE).splitlines()


@contextlib.contextmanager
def folder_of(tree):
    """Writes the files of a tree into target/with-main. Files that did not change keep their dates."""
    place = Path.cwd() / "target" / "with-main"
    files = place / "files"
    files.mkdir(parents=True, exist_ok=True)
    with open(place / "lock", "w", encoding="utf-8") as lock:
        if fcntl:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                print("Another run is working in target/with-main. The script waits until that run ends.", flush=True)
                fcntl.flock(lock, fcntl.LOCK_EX)

        git(f"--work-tree={files}", "read-tree", "--reset", "-u", tree, index=place / "index")
        yield files


def run_cargo(files, *arguments):
    """Runs Cargo in the folder of the joined files and returns its status."""
    # A git hook sets variables that point at the real repository. The function
    # removes them, so that no test changes that repository.
    environment = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
    # The script leaves out debug information. The build is then faster and takes
    # less space.
    settings = {"CARGO_TARGET_DIR": str(files.parent / "build"), "CARGO_PROFILE_DEV_DEBUG": "0"}
    # On GitHub, a warning of the compiler is an error too.
    settings["RUSTFLAGS"] = "-D warnings"
    sys.stdout.flush()
    return subprocess.run(["cargo", *arguments], cwd=files, env=environment | settings, check=False).returncode


def compile_joined(newest, commit, tree, dry_run):
    if not changed_code(branch_point(newest, commit), newest) or not changed_code(newest, tree):
        print("Your change joins with the newest main branch without a conflict.")
        return

    need("cargo", "See https://rustup.rs/.")
    command = ("check", "--workspace", "--all-targets", "--locked", "--quiet")
    if dry_run:
        print(f"The script would run `cargo {' '.join(command)}`.")
        return

    with folder_of(tree) as files:
        failed = run_cargo(files, *command)

    if failed:
        raise Problem(
            f"Your change does not compile together with the newest main branch. The errors are above.\n{HOW_TO_JOIN}"
        )

    print("Your change compiles together with the newest main branch.")


def changes_between(before, after, *paths):
    """Returns the changes in the form that other programs can read, whatever your git settings are."""
    return git("diff", "--no-color", "--no-ext-diff", "--no-textconv", before, after, "--", *paths) + "\n"


def path_of_record(before, tree):
    """Returns the path of the empty file for a change. If the mutation tests passed, the script has saved the file."""
    # The name depends on the changed lines and on the three lines above and below
    # them. If main changes any other line, the script still finds the file.
    name = git("patch-id", text=changes_between(before, tree, *CODE)).split()[0]
    return Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"), "mutation-records", name)


def changed_rust(before, tree):
    return [name for name in changed_code(before, tree) if name.endswith(".rs")]


def need(tool, advice):
    if not shutil.which(tool):
        raise Problem(f"{tool} is not installed. {advice}")


def need_cargo_mutants():
    need("cargo-mutants", "To install it, run `cargo install --locked cargo-mutants`.")
    need("cargo-nextest", "To install it, run `cargo install --locked cargo-nextest`.")


def test_mutants(newest, tree, dry_run):
    # If the change builds on another branch, scripts/run-checks.sh sets
    # CHANGE_BASE. The mutation tests of the other branch run in that branch.
    base = os.environ.get("CHANGE_BASE")
    before = join(newest, base) if base else newest
    if not changed_rust(before, tree):
        print("The change has no Rust code to test.")
    else:
        need_cargo_mutants()
        if not dry_run:
            run_mutants(before, tree)

    if dry_run:
        print("Without --dry-run, the script would run `cargo mutants` on any changed Rust code and save the result.")
        return

    for start in (before, newest):
        if changed_rust(start, tree):
            passed = path_of_record(start, tree)
            passed.parent.mkdir(exist_ok=True)
            passed.touch()


def run_mutants(before, tree):
    with tempfile.TemporaryDirectory() as folder, folder_of(tree) as files:
        changes = Path(folder, "changes.diff")
        changes.write_text(changes_between(before, tree, "*.rs"), encoding="utf-8")
        options = (
            "--in-place",
            "--in-diff",
            str(changes),
            "--output",
            folder,
            "--cargo-arg=--locked",
            "--cap-lints=true",
        )
        if run_cargo(files, "mutants", *options):
            raise Problem(
                "A test is missing, or the tests failed. The lines above that start with MISSED or TIMEOUT name"
                " the edits that no test noticed.\nFor each one, add a test that fails after the edit. If no test can"
                " notice the edit, see .cargo/mutants.toml."
            )


def check_push(newest, tree):
    if not changed_rust(newest, tree) or path_of_record(newest, tree).exists():
        return

    need_cargo_mutants()
    raise Problem(
        "The mutation tests have not passed on the Rust code that you want to push.\n"
        "Run `python3 scripts/check-with-main.py mutants`. Then push again."
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("step", choices=("compile", "mutants", "push"))
    parser.add_argument("--dry-run", action="store_true")
    options = parser.parse_args()
    step = options.step
    os.chdir(git("rev-parse", "--show-toplevel"))
    # pre-commit puts the pushed commit in PRE_COMMIT_TO_REF.
    commit = os.environ.get("PRE_COMMIT_TO_REF", "HEAD") if step == "push" else commit_of_my_files()
    newest = fetch_main()
    tree = join(newest, commit)
    if step == "mutants":
        test_mutants(newest, tree, options.dry_run)
        return

    compile_joined(newest, commit, tree, options.dry_run)
    if step == "push":
        check_push(newest, tree)


if __name__ == "__main__":
    try:
        main()
    except Skipped as reason:
        print(f"This check did not run to the end: {reason}")
    except Problem as problem:
        sys.exit(str(problem))
    except CheckError as error:
        print(f"check-with-main could not run. {error}", file=sys.stderr)
        sys.exit(2)
