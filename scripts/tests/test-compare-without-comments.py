#!/usr/bin/env python3
"""Tests scripts/compare-without-comments.py on a throwaway repository.

To run the tests:

    pip install -r tools/requirements-dev.txt
    python3 scripts/tests/test-compare-without-comments.py

"""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

# When a commit starts this test, git sets variables such as GIT_DIR. Those
# variables would make the git commands in this test change your own repository.
ENVIRONMENT = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
SCRIPT = Path(__file__).resolve().parent.parent / "compare-without-comments.py"
RUST = "crates/a/src/lib.rs"

ONLY_COMMENTS = [
    ("a new word", RUST, "// Loads.\nfn a() {}\n", "// Unloads.\nfn a() {}\n"),
    ("a doc comment", RUST, "/// Loads é.\nfn a() {}\n", "/// Unloads.\n///\n/// Slowly.\nfn a() {}\n"),
    ("a comment above the file", RUST, "//! Cars.\nfn a() {}\n", "//! Cars and engines.\nfn a() {}\n"),
    ("a new comment", RUST, "fn a() {\n    b();\n}\n", "fn a() {\n    // One.\n    // Two.\n    b(); // Three.\n}\n"),
    ("a block comment", RUST, "fn a(b: /* old */ u8) {}\n", "fn a(b: /* new */ u8) {}\n"),
    ("a comment in the last line", RUST, "fn a() {}\n// Old", "fn a() {}\n// New"),
    ("Python", "a.py", "a = 1  # Old\n", "# New\na = 1\n"),
    ("shell", "a.sh", "#!/bin/sh\n# Old\necho a\n", "#!/bin/sh\necho a # New\n"),
    ("a document", "docs/VISION.md", "Old\n", "New\n"),
    ("a new document", "docs/VISION.md", None, "New\n"),
]
MORE_THAN_COMMENTS = [
    ("code", RUST, "// A.\nfn a() {}\n", "// B.\nfn b() {}\n"),
    ("text that looks like a comment", RUST, 'const A: &str = "// a";\n', 'const A: &str = "// b";\n'),
    ("text in several lines", RUST, 'const A: &str = "\n// a\n";\n', 'const A: &str = "\n// b\n";\n'),
    ("code turned into a comment", RUST, "fn a() {\n    b();\n}\n", "fn a() {\n    // b();\n}\n"),
    ("code before a comment", RUST, "fn a(b: /* c */ u8) {}\n", "fn d(b: /* c */ u8) {}\n"),
    ("two names joined", RUST, "fn a() { b!(c/* d */e) }\n", "fn a() { b!(ce) }\n"),
    ("code that ast-grep cannot read", RUST, "fn a( {\n// Old\n", "fn a( {\n// New\n"),
    ("a docstring", "a.py", '"""Old"""\n', '"""New"""\n'),
    ("less indentation", "a.py", "if a:\n    b()\n    c()\n", "if a:\n    b()\nc()\n"),
    ("a `nomut` comment", "a.py", "a = b + 1\n", "a = b + 1  # nomut - only a real layout can test this\n"),
    ("a `no mutate` comment", "a.py", "a = b + 1\n", "a = b + 1  # pragma: no mutate\n"),
    ("the first line of a script", "a.sh", "#!/bin/sh\necho a\n", "#!/bin/bash\necho a\n"),
    ("a here-document", "a.sh", "cat <<END\n# Old\nEND\n", "cat <<END\n# New\nEND\n"),
    ("a comment that ends a command", "a.sh", "echo a \\\n  b\n", "echo a \\\n  # c\n  b\n"),
    ("a settings file", "a.toml", "# Old\n", "# New\n"),
    ("a README of a crate", "crates/a/README.md", "Old\n", "New\n"),
    ("the review document that a test reads", "docs/process/review.md", "Old\n", "New\n"),
    ("the form for a pull request that a test reads", ".github/pull_request_template.md", "Old\n", "New\n"),
    ("the plugin page that a test reads", "agent-workflow/plugin/README.md", "Old\n", "New\n"),
    ("a new file", RUST, None, "// New.\n"),
    ("a deleted file", RUST, "// Old.\n", None),
]


class CompareWithoutComments(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.repository = Path(folder.name)
        self.git("init", "-q")

    def git(self, *arguments):
        command = ["git", *arguments]
        done = subprocess.run(command, cwd=self.repository, env=ENVIRONMENT, capture_output=True, text=True, check=True)
        return done.stdout.strip()

    def tree(self, name, text, mode=0o644):
        path = self.repository / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.unlink(missing_ok=True)
        if text is not None:
            path.write_text(text, encoding="utf-8")
            path.chmod(mode)

        self.git("add", "--all")
        return self.git("write-tree")

    def compare(self, *trees):
        command = [sys.executable, SCRIPT, *trees]
        return subprocess.run(
            command, cwd=self.repository, env=ENVIRONMENT, capture_output=True, text=True, check=False
        )

    def test_only_comments(self):
        for case, name, old, new in ONLY_COMMENTS:
            with self.subTest(case):
                done = self.compare(self.tree(name, old), self.tree(name, new))
                self.assertEqual((done.returncode, done.stdout, done.stderr), (0, "", ""))

    def test_more_than_comments(self):
        for case, name, old, new in MORE_THAN_COMMENTS:
            with self.subTest(case):
                done = self.compare(self.tree(name, old), self.tree(name, new))
                self.assertEqual(
                    (done.returncode, done.stdout, done.stderr), (1, f"{name} has changes outside its comments.\n", "")
                )

    def test_code_beside_a_comment(self):
        self.tree("a.sh", "# Old\n")
        old = self.tree("b.sh", "echo a\n")
        self.tree("a.sh", "# New\n")
        done = self.compare(old, self.tree("b.sh", "echo b\n"))
        self.assertEqual((done.returncode, done.stdout), (1, "b.sh has changes outside its comments.\n"))

    def test_code_beside_a_document(self):
        self.tree("docs/VISION.md", "Old\n")
        old = self.tree("scripts/a.sh", "echo a\n")
        self.tree("docs/VISION.md", "New\n")
        self.assertEqual(self.compare(old, self.tree("scripts/a.sh", "echo b\n")).returncode, 1)

    def test_permissions(self):
        done = self.compare(self.tree("a.sh", "# Old\n"), self.tree("a.sh", "# New\n", mode=0o755))
        self.assertEqual(done.returncode, 1)

    def test_same_files(self):
        tree = self.tree("a.sh", "echo a\n")
        self.assertEqual(self.compare(tree, tree).returncode, 0)

    def test_wrong_arguments(self):
        self.assertEqual(self.compare("HEAD").returncode, 2)
        done = self.compare("0" * 40, "1" * 40)
        self.assertEqual(done.returncode, 3)
        self.assertIn("fatal", done.stderr)


if __name__ == "__main__":
    unittest.main()
