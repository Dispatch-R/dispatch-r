#!/bin/sh
# Downloads MinGW-w64 (https://www.mingw-w64.org/) into a folder. MinGW-w64 is a
# C compiler for Windows, and Ubuntu (https://ubuntu.com/) has packages of it.
# If a download fails or takes longer than five minutes, the script tries again.
# The next try continues where the last try stopped. If the third try fails, the
# script fails. Give the script the full path of the folder:
#
#     sh scripts/download-mingw.sh /tmp/mingw
#     sudo dpkg --install /tmp/mingw/*.deb
#
# The automatic checks keep the packages in a cache for later runs.
# cache-apt-pkgs-action (https://github.com/awalsh128/cache-apt-pkgs-action)
# does that too, but it has no time limit for a slow download.

set -eu
if [ $# -ne 1 ]; then
    echo "usage: sh scripts/download-mingw.sh <folder>" >&2
    exit 2
fi
folder=$1
mkdir -p "$folder"

# The package gcc-mingw-w64-x86-64 installs two versions of the compiler. The
# versions differ in how they run threads. The package below has only the
# version that Ubuntu uses by default. Its download is about half as large.
#
# The limit of five minutes covers both apt-get commands. GitHub
# (https://github.com/) stops the job rust-version-not-too-high after 30
# minutes. All three tries and the rest of the job have to fit into that time.
download() {
    sudo timeout 5m sh -c 'apt-get update &&
        apt-get install --yes --download-only --option Dir::Cache::archives="$1" gcc-mingw-w64-x86-64-win32' \
        sh "$folder"
}

for try in 1 2 3; do
    if download; then exit 0; fi
    echo "download-mingw: try $try of 3 failed" >&2
done
exit 1
