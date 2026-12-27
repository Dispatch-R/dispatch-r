#!/usr/bin/env python3
"""Fails when the built web page is over 3% larger than main's.

    python3 scripts/check-page-size.py MAIN_PAGE NEW_PAGE

Each argument is a folder that holds a built web page. The script compresses each
file with gzip and adds up the compressed sizes. If the new page is over the
limit, the script exits with status 1.

size-limit (https://github.com/ai/size-limit) and compressed-size-action
(https://github.com/preactjs/compressed-size-action) are set up through npm
(https://www.npmjs.com/). This project builds its page with dx, and the page has
no package.json file.
"""

import gzip
import sys
from pathlib import Path

ALLOWED_PERCENT = 3


def compressed_size(folder):
    files = [path for path in Path(folder).rglob("*") if path.is_file()]

    if not files:
        sys.exit(f"{folder} holds no files.")

    return sum(len(gzip.compress(path.read_bytes(), compresslevel=6, mtime=0)) for path in files)


def main():
    main_folder, new_folder = sys.argv[1:]
    before, after = compressed_size(main_folder), compressed_size(new_folder)
    growth = (after - before) * 100 / before
    print(f"Compressed page: {before} bytes on main, {after} bytes with this change ({growth:+.2f}%).")

    if after * 100 > before * (100 + ALLOWED_PERCENT):
        print(f"The page may grow by {ALLOWED_PERCENT}% in one change.", file=sys.stderr)
        return 1

    return 0


if __name__ == "__main__":
    sys.exit(main())
