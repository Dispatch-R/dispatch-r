"""Starts Dispatch-R's server on a made-up railroad for grade.py and try_jobs.py.

The server gets a copy of a made-up railroad and settings that this file writes. It never opens a layout that someone
uses, and it is connected to no command station.
"""

import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from contextlib import contextmanager
from pathlib import Path

TOP = Path(__file__).resolve().parents[3]
SERVER = TOP / "target" / "release" / ("dispatchrr-server.exe" if sys.platform == "win32" else "dispatchrr-server")
LAYOUTS = TOP / "crates" / "jmri-records" / "tests" / "layouts"
LIST = "/api/v0/equipment/items"
START_SECONDS = 20
# JMRI (https://www.jmri.org/) reads this file to find the folder with the other files of a layout.
PROFILE = "profile/profile.properties"
IN_THIS_FOLDER = "jmri-implementation.user-files=profile:\n"


class CannotGrade(Exception):
    """Something that grade.py or try_jobs.py needs is missing or does not work."""


def free_port():
    """Asks the operating system for a free port."""
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def write_folders(folder, railroad, port):
    """Copies the railroad and writes the settings of the server. Returns the server's data folder."""
    layout = folder / "layout"
    shutil.copytree(LAYOUTS / railroad, layout)
    (layout / PROFILE).parent.mkdir()
    (layout / PROFILE).write_text(IN_THIS_FOLDER, encoding="utf-8")
    data = folder / "data"
    data.mkdir()
    settings = f"port = {port}\nown_addresses = ['127.0.0.1']\nlayout_folder = '{layout}'\n"
    (data / "install.toml").write_text(settings, encoding="utf-8")
    return data


def wait_for_list(process, address, log):
    """Waits until the server sends the list of cars and locomotives."""
    end = time.monotonic() + START_SECONDS
    while time.monotonic() < end:
        if process.poll() is not None:
            break
        try:
            with urllib.request.urlopen(address + LIST, timeout=START_SECONDS):  # noqa: S310 - our own http address
                return
        except (urllib.error.URLError, ConnectionError):
            time.sleep(0.2)
    said = log.read_text(encoding="utf-8", errors="replace").strip()
    raise CannotGrade(
        f"Dispatch-R's server did not send the list of the made-up railroad. It printed: {said or 'nothing'}"
    )


@contextmanager
def made_up_railroad(railroad):
    """Runs the server until the block ends. Gives the address of the web page."""
    if not SERVER.exists():
        raise CannotGrade(f"{SERVER} is missing. Build it as docs/install.md describes.")
    # Without this line, `kill` would end this program at once, and the server would keep running.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit("The made-up railroad was stopped"))
    with tempfile.TemporaryDirectory() as folder:
        port = free_port()
        data = write_folders(Path(folder), railroad, port)
        log = Path(folder) / "server.log"
        with log.open("wb") as printed:
            process = subprocess.Popen(  # noqa: S603 - runs this repository's own program
                [SERVER, data], stdout=printed, stderr=subprocess.STDOUT
            )
        try:
            address = f"http://127.0.0.1:{port}"
            wait_for_list(process, address, log)
            yield address + "/"
        finally:
            process.terminate()
            process.wait()
