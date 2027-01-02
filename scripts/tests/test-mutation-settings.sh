#!/bin/sh
# Tests the settings in .cargo/mutants.toml:
#
#     sh scripts/tests/test-mutation-settings.sh
#
# cargo-mutants (https://mutants.rs/) has to report a mutant as missed if no
# test fails. The test program could also fail because a crate has no tests at
# all, and cargo-mutants would then count each mutant of that crate as caught.
set -eu
unset CARGO_TARGET_DIR

for tool in cargo-mutants cargo-nextest; do
    if ! command -v "$tool" >/dev/null; then
        echo "test-mutation-settings: $tool is not installed. docs/process/checks.md has its address."
        # GitHub (https://github.com/) sets CI, and has to run this test.
        if [ -n "${CI:-}" ]; then
            exit 1
        fi

        exit 0
    fi
done

top=$(cd "$(dirname "$0")/../.." && pwd)
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
cd "$folder"

mkdir -p .cargo tested/src untested/src
cp "$top/.cargo/mutants.toml" .cargo/
printf '[workspace]\nresolver = "3"\nmembers = ["tested", "untested"]\n' >Cargo.toml
for crate in tested untested; do
    printf '[package]\nname = "%s"\nversion = "0.0.0"\nedition = "2024"\n' "$crate" >"$crate/Cargo.toml"
done

cat >tested/src/lib.rs <<'RUST'
pub fn caught() -> bool {
    true
}

#[test]
fn is_true() {
    assert!(caught());
}
RUST
printf 'pub fn missed() -> bool {\n    true\n}\n' >untested/src/lib.rs

# cargo-mutants fails, because it finds missed mutants.
cargo mutants --no-shuffle --caught --colors never >output.txt 2>&1 || true

for line in "caught.*replace caught -> bool with false" "MISSED.*replace missed -> bool with false"; do
    if ! grep -q "$line" output.txt; then
        echo "test-mutation-settings: no line has '$line' in the output of cargo-mutants:"
        cat output.txt
        exit 1
    fi
done

echo "test-mutation-settings: ok"
