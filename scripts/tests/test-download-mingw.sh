#!/bin/sh
# Tests scripts/download-mingw.sh with a stand-in for apt-get. In the first part
# of the test, the first two downloads are too slow. The script must stop them and
# save the package on the third try. In the second part, the third download is too
# slow as well. The script must then fail. A stand-in for timeout shortens the
# limit to one second. Run the test from the repository root:
#
#     sh scripts/tests/test-download-mingw.sh

set -u
script="$(pwd)/scripts/download-mingw.sh"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkdir "$dir/bin"
printf '#!/bin/sh\nexec "$@"\n' >"$dir/bin/sudo"
cat >"$dir/bin/timeout" <<SH
#!/bin/sh
shift
exec $(command -v timeout) 1 "\$@"
SH
cat >"$dir/bin/apt-get" <<'SH'
#!/bin/sh
[ "$1" = install ] || exit 0
echo try >>"$TRIES"
[ "$(wc -l <"$TRIES")" -gt "$SLOW" ] || sleep 5
for word in "$@"; do
    case $word in Dir::Cache::archives=*) touch "${word#*=}/compiler.deb" ;; esac
done
SH
chmod +x "$dir/bin/sudo" "$dir/bin/timeout" "$dir/bin/apt-get"

# Runs the script and makes the first $1 downloads too slow.
download() {
    TRIES="$dir/tries-$1" SLOW=$1 PATH="$dir/bin:$PATH" sh "$script" "$dir/packages-$1" 2>/dev/null
}

if ! download 2 || [ ! -e "$dir/packages-2/compiler.deb" ]; then
    echo "test-download-mingw: the third try did not save the package" >&2
    exit 1
fi

if download 3; then
    echo "test-download-mingw: the script passed after three slow downloads" >&2
    exit 1
fi
echo "test-download-mingw: ok"
