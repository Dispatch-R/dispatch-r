#!/usr/bin/env python3
"""Checks the web page in Firefox (https://www.firefox.com/) before you push your work.

    python3 scripts/check-page-in-firefox.py
    python3 scripts/check-page-in-firefox.py --before-push

The script builds the page from the staged files and runs the screen checker in
tools/screen-check on it. If the page does not build, if the checker finds a problem, or
if the checker stops early, the script exits with status 1. If the page passes, the script
saves an empty file in the folder page-records inside the .git folder. A later run finds
that file and skips the check if the files of the page have not changed.

With --before-push, the script checks the commit that you push. If that commit is your
last one, the script first asks scripts/pick-checks.py whether your branch can change the
page. If not, the script does not check the page. With --dry-run, the script only prints
whether it would check the page.

GitHub (https://github.com/) checks the page at 12 window sizes, in 3 themes, and in 3
browsers. The checker presses every control at two window sizes, and this script uses only
those two, in the light theme. If a check sets its own window sizes, the script runs that
check too.

The first run sets up Firefox and the build tools in target/firefox-check. Playwright
(https://playwright.dev/) can download Firefox itself, but the network of a cloud computer
often blocks that download. For this reason, the script takes Firefox out of the container
image that the job web-page-browser in ci.yml uses. The script unpacks the image itself,
because many cloud computers cannot run Docker (https://www.docker.com/). Skopeo
(https://github.com/containers/skopeo) and crane
(https://github.com/google/go-containerregistry) can also take files out of an image, but
the script would first have to install one of them. curl and tar are already there.

The setup installs packages as the user root, and it works only on an x86-64 computer with
Ubuntu (https://ubuntu.com/) 24.04. If the setup or a download fails, the script
prints the reason and exits with status 0. A failed download would otherwise stop a push
that has no mistake. GitHub still checks the page.
"""

import argparse
import functools
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import threading
from concurrent.futures import ThreadPoolExecutor
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

IMAGE = re.compile(r"image: mcr\.microsoft\.com/(playwright/python):\S+@(sha256:[0-9a-f]{64})")
MANIFEST = "application/vnd.oci.image.index.v1+json, application/vnd.oci.image.manifest.v1+json"
WASM_BINDGEN = re.compile(r'name = "wasm-bindgen"\nversion = "([^"]+)"')
# dx (https://dioxuslabs.com/) needs these two programs and can download them itself. But
# dx does not trust the certificate that some cloud networks present, so the script
# installs both programs. The numbers are the versions that dx 0.7.10 asks for. If you
# change the version of dx in scripts/install-dx.sh, change these numbers too.
NODE_TOOLS = ("esbuild@0.27.3", "binaryen@129.0.0")
# If one of these files changes, the check runs again. The list has the files that this
# script uses, and every file that starts the job web-page-build in scripts/pick-checks.py.
# It leaves out pick-checks.py and check-opened-files.py, because they cannot change the
# page.
PAGE_FILES = (
    *("crates", "Cargo.toml", "Cargo.lock", ".cargo", "rust-toolchain.toml", "tools/screen-check"),
    *("docs/design/ux-foundation.md", ".github/workflows/ci.yml"),
    *("scripts/check-page-in-firefox.py", "scripts/page-fonts.conf"),
    *("scripts/install-dx.sh", "scripts/fetch-tool.sh"),
)
CHECK_OPTIONS = (
    *("--browser", "firefox", "--simulated"),
    *("--contract", "crates/dispatchrr-web/screens.json", "--skip", "reading-settings"),
    *("--widths", "320,1280", "--themes", "light"),
)
# These files hold made-up answers to the two requests that the page sends to the server.
ANSWERS = {
    "api/v0/equipment/items": "crates/dispatchrr-inventory/tests/made-up-list.json",
    "api/v0/layout/backup": "crates/dispatchrr-core/tests/made-up-backup-state.json",
}
FOUND_PROBLEMS = 1
MAIN = "refs/remotes/origin/main"


class Problem(Exception):
    """The page does not build, or the screen checker did not pass it."""


class NotChecked(Exception):
    """The script could not check the page."""


def run(*command, failure=NotChecked, **settings):
    """Runs a command and returns what it printed. If the command fails, raises the exception `failure`."""
    try:
        done = subprocess.run(command, capture_output=True, encoding="utf-8", errors="replace", check=False, **settings)
    except OSError as error:
        raise failure(str(error)) from error

    if done.returncode != 0:
        last_lines = "\n".join((done.stderr.strip() or done.stdout.strip()).splitlines()[-5:])
        raise failure(f"{' '.join([Path(command[0]).name, *command[1:4]])} failed:\n{last_lines}")

    return done.stdout.strip()


def without_git_variables():
    """Returns the environment without the variables that a git hook sets.

    With those variables, git would work on your own repository even in another folder.
    """
    return {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}


def branch_can_change_page():
    base = subprocess.run(["git", "merge-base", MAIN, "HEAD"], capture_output=True, encoding="utf-8", check=False)
    # If git cannot find the commit where your branch left main, pick-checks.py gets
    # an empty argument and picks every check.
    answer = run(sys.executable, "scripts/pick-checks.py", base.stdout.strip())
    return "skip_web_page_build=true" not in answer.splitlines()


def record_of(tree):
    """Returns the path of the empty file that the script saves after these files have passed."""
    listed = run("git", "ls-tree", tree, "--", *PAGE_FILES)
    folder = run("git", "rev-parse", "--path-format=absolute", "--git-common-dir")
    return Path(folder, "page-records", hashlib.sha256(listed.encode()).hexdigest())


def refuse_other_computers():
    system = platform.freedesktop_os_release() if sys.platform == "linux" else {}
    ubuntu = (system.get("ID"), system.get("VERSION_ID")) == ("ubuntu", "24.04")
    if not ubuntu or platform.machine() != "x86_64" or os.geteuid() != 0:
        raise NotChecked("the setup works only for the user root on an x86-64 computer with Ubuntu 24.04.")


def wait_for_other_run(lock):
    """If another run is using the folder of the script, waits until that run ends."""
    import fcntl  # noqa: PLC0415 - Windows (https://www.microsoft.com/windows) does not have this module.

    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        print("Another run is checking the page. The script waits until that run ends.", flush=True)
        fcntl.flock(lock, fcntl.LOCK_EX)


def write_files(tree, place):
    """Writes the files of a tree into a folder. Files that did not change keep their dates, so Cargo skips them."""
    lint = Path("tools/screen-check/lint/node_modules").resolve()
    if not lint.is_dir():
        raise NotChecked("the screen checker needs its tools. Run `npm ci --prefix tools/screen-check/lint`.")

    files = place / "files"
    files.mkdir(exist_ok=True)
    index = os.environ | {"GIT_INDEX_FILE": str(place / "index")}
    run("git", f"--work-tree={files}", "read-tree", "--reset", "-u", tree, env=index)
    link = files / "tools/screen-check/lint/node_modules"
    if not link.is_symlink():
        link.symlink_to(lint)

    return files


def download(address, digest, target):
    """Downloads one part of the container image. Refuses a file that does not have the expected SHA-256."""
    run("curl", "-sSfL", "--retry", "3", "-H", f"Accept: {MANIFEST}", "-o", str(target), address)
    with open(target, "rb") as file:
        found = hashlib.sha256()
        while part := file.read(1 << 20):
            found.update(part)

    if f"sha256:{found.hexdigest()}" != digest:
        raise NotChecked(f"{address} does not have the expected SHA-256.")


def get_firefox(files, tools):
    """Takes Firefox out of the container image, and installs the libraries and fonts that it needs."""
    name, digest = IMAGE.search((files / ".github/workflows/ci.yml").read_text(encoding="utf-8")).groups()
    source = f"https://mcr.microsoft.com/v2/{name}"
    manifest = tools / "manifest.json"
    download(f"{source}/manifests/{digest}", digest, manifest)
    images = json.loads(manifest.read_text(encoding="utf-8"))["manifests"]
    digest = next(image["digest"] for image in images if image["platform"]["architecture"] == "amd64")
    download(f"{source}/manifests/{digest}", digest, manifest)
    # The browsers are in the largest layer of the image.
    layers = json.loads(manifest.read_text(encoding="utf-8"))["layers"]
    digest = max(layers, key=lambda layer: layer["size"])["digest"]
    layer = tools / "layer.tgz"
    download(f"{source}/blobs/{digest}", digest, layer)
    run("tar", "-xzf", str(layer), "-C", str(tools), "--wildcards", "ms-playwright/firefox-*")
    layer.unlink()
    packages = tools / "python"
    requirements = files / "tools/screen-check/requirements.txt"
    run(sys.executable, "-m", "pip", "install", "--quiet", "--target", str(packages), "-r", str(requirements))
    run(sys.executable, "-m", "playwright", "install-deps", "firefox", env=os.environ | {"PYTHONPATH": str(packages)})


def get_build_tools(files, tools):
    """Installs dx and the programs that dx needs to build the page."""
    version = WASM_BINDGEN.search((files / "Cargo.lock").read_text(encoding="utf-8"))[1]
    (tools / "bin").mkdir()
    run("sh", str(files / "scripts/install-dx.sh"), str(tools / "bin"))
    run("npm", "install", "--no-audit", "--no-fund", "--prefix", str(tools), *NODE_TOOLS)
    command = ("cargo", "install", "--locked", "--root", str(tools), "wasm-bindgen-cli", "--version", version)
    run(*command, env=without_git_variables())


def get_tools(files, place):
    """Returns the folder with Firefox and the build tools. The first run fills the folder."""
    tools = place / "tools"
    # In this file, the script saves a copy of the text that gives the version of each
    # tool. If that text changes, the script sets up everything again.
    ready = tools / "ready"
    text = "".join(
        [
            IMAGE.search((files / ".github/workflows/ci.yml").read_text(encoding="utf-8"))[0],
            WASM_BINDGEN.search((files / "Cargo.lock").read_text(encoding="utf-8"))[0],
            (files / "scripts/install-dx.sh").read_text(encoding="utf-8"),
            (files / "tools/screen-check/requirements.txt").read_text(encoding="utf-8"),
            *NODE_TOOLS,
        ]
    )
    if ready.exists() and ready.read_text(encoding="utf-8") == text:
        return tools

    print("Setting up Firefox and the build tools takes about two minutes.")
    shutil.rmtree(tools, ignore_errors=True)
    tools.mkdir()
    with ThreadPoolExecutor() as pool:
        for part in [pool.submit(get_firefox, files, tools), pool.submit(get_build_tools, files, tools)]:
            part.result()

    ready.write_text(text, encoding="utf-8")
    return tools


def get_downloads(files, tools):
    """Downloads the crates and the font Roboto, so that the build and the checker need no network."""
    run("cargo", "fetch", "--locked", cwd=files, env=without_git_variables())
    get_font = "from screencheck.phone_font import roboto_file; roboto_file()"
    settings = os.environ | {"PYTHONPATH": str(tools / "python")}
    run(sys.executable, "-c", get_font, cwd=files / "tools/screen-check", env=settings)


def build_page(files, tools, page):
    """Builds the page, and copies the page and the made-up server answers into the folder `page`."""
    path = f"{tools / 'bin'}:{tools / 'node_modules/.bin'}:{os.environ['PATH']}"
    settings = {"PATH": path, "NO_DOWNLOADS": "1", "TELEMETRY": "false"}
    command = "dx bundle --package dispatchrr-web --profile web-page --debug-symbols false --locked"
    run(*command.split(), failure=Problem, cwd=files, env=without_git_variables() | settings)
    shutil.copytree(files / "target/dx/dispatchrr-web/release/web/public", page)
    for address, answer in ANSWERS.items():
        (page / address).parent.mkdir(parents=True)
        shutil.copy(files / answer, page / address)


class QuietHandler(SimpleHTTPRequestHandler):
    """Serves files without printing a line for each request."""

    def log_message(self, *_):
        pass


def check_page(files, tools, page):
    """Runs the screen checker on the page."""
    settings = {
        "PLAYWRIGHT_BROWSERS_PATH": str(tools / "ms-playwright"),
        "FONTCONFIG_FILE": str(files / "scripts/page-fonts.conf"),
        "PYTHONPATH": str(tools / "python"),
    }
    handler = functools.partial(QuietHandler, directory=page)
    server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
    # The thread is a daemon, so the server ends when the script ends.
    threading.Thread(target=server.serve_forever, daemon=True).start()
    address = f"http://127.0.0.1:{server.server_port}/"
    command = (sys.executable, "tools/screen-check/check.py", address, *CHECK_OPTIONS)
    status = subprocess.run(command, cwd=files, env=without_git_variables() | settings, check=False).returncode
    if status == FOUND_PROBLEMS:
        raise Problem(
            "The screen checker found the problems above in Firefox. tools/screen-check/README.md explains each check.\n"
            "Repair the page. Then run `python3 scripts/check-page-in-firefox.py` again.\n"
            "If a line has the name `tool-error`, the checker itself failed. In that case, run the script again."
        )

    if status != 0:
        raise Problem(f"The screen checker did not finish. It ended with status {status}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument(
        "--before-push", action="store_true", help="if the branch can change the page, check the pushed commit"
    )
    parser.add_argument("--dry-run", action="store_true", help="print whether the script would check the page")
    options = parser.parse_args()
    os.chdir(run("git", "rev-parse", "--show-toplevel"))
    if options.before_push:
        # pre-commit (https://pre-commit.com/) puts the pushed commit in PRE_COMMIT_TO_REF.
        commit = run("git", "rev-parse", os.environ.get("PRE_COMMIT_TO_REF", "HEAD") + "^{commit}")
        # pick-checks.py can judge only the last commit of the branch that is checked out.
        if commit == run("git", "rev-parse", "HEAD") and not branch_can_change_page():
            if options.dry_run:
                print("Your branch cannot change the web page, so the script would not check it.")

            return

        tree = run("git", "rev-parse", f"{commit}^{{tree}}")
    else:
        tree = run("git", "write-tree")

    record = record_of(tree)
    if record.exists():
        print("These files have already passed the check in Firefox.")
        return

    refuse_other_computers()
    if options.dry_run:
        print("The script would build the web page and check it in Firefox.")
        return

    place = Path.cwd() / "target/firefox-check"
    place.mkdir(parents=True, exist_ok=True)
    with open(place / "lock", "w", encoding="utf-8") as lock, tempfile.TemporaryDirectory() as folder:
        wait_for_other_run(lock)
        files = write_files(tree, place)
        tools = get_tools(files, place)
        get_downloads(files, tools)
        print("Checking the web page in Firefox takes two to three minutes.", flush=True)
        page = Path(folder, "page")
        build_page(files, tools, page)
        check_page(files, tools, page)

    record.parent.mkdir(exist_ok=True)
    record.touch()


if __name__ == "__main__":
    try:
        main()
    except Problem as problem:
        sys.exit(str(problem))
    except NotChecked as reason:
        print(f"The page was not checked in Firefox, because {reason}\nGitHub still checks it.")
