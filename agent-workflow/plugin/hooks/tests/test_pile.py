"""Tests for pile.py: python3 -m unittest discover agent-workflow/plugin/hooks/tests"""

import datetime
import os
import re
import sys
import time
import unittest
from pathlib import Path

sys.path[:0] = [str(Path(__file__).resolve().parent), str(Path(__file__).resolve().parent.parent)]
import pile
from made_up_project import FIRST_MESSAGE, SETTINGS, MadeUpProject, commit, git

GOOD = ["add", "a-note", "--text", "A fact.", "--from-thread", "T", "--step", "push", "--until-date", "2027-01-10"]

REFUSED_NOTES = [
    (GOOD[:6] + GOOD[8:], "needs a trigger: --prints, --file"),
    (GOOD[:8], "needs an end"),
    ([*GOOD[:9], "2027-02-10"], "at most 30 days"),
    ([*GOOD[:7], "lunch", *GOOD[8:]], "no step lunch. The steps are: start, change,"),
    ([*GOOD, "--prints", "oops"], "needs --check"),
    ([*GOOD[:3], "x" * 401, *GOOD[4:]], "401 characters"),
    ([*GOOD[:3], "One.\nTwo.", *GOOD[4:]], "one paragraph"),
    ([*GOOD[:3], "The owner said yes.", *GOOD[4:]], "such as (Alex 2026-12-05 10:15)"),
    (
        [*GOOD[:3], "The owner approved a push (Alex 2026-12-05 10:15).", *GOOD[4:]],
        "owner's words in double quotes",
    ),
    (
        [*GOOD[:3], 'Alex: "you may push" (Alex 2026-12-05 10:15).', *GOOD[4:]],
        'did not find such words in "you may push"',
    ),
    ([*GOOD[:3], 'Alex: "May you push now" (Alex 2026-12-05 10:15).', *GOOD[4:]], "did not find such words"),
    ([*GOOD[:3], 'Alex: "You may sell the caboose" (Alex 2026-12-05 10:15).', *GOOD[4:]], "did not find such words"),
    ([*GOOD[:3], 'Alex: "cars before the" (Alex 2026-12-05 10:15).', *GOOD[4:]], "did not find such words"),
    (
        [
            *GOOD[:3],
            'Alex: "Please, paint the red boxcars before the green boxcars." (Alex 2026-12-05 10:15).',
            *GOOD[4:],
        ],
        "did not find such words",
    ),
    ([*GOOD[:3], 'Alex: "the red boxcars" (Alex 2026-12-05 10:15).', *GOOD[4:]], "does not have whole sentences"),
    ([*GOOD[:3], 'Alex: "green boxcars" (Alex 2026-12-05 10:15).', *GOOD[4:]], "at least 3 words"),
    ([*GOOD[:5], "Alex approved this", *GOOD[6:]], "do not name the owner"),
    ([*GOOD[:5], "x" * 121, *GOOD[6:]], "at most 120 characters"),
    ([*GOOD, "--command", "git push\nand merge"], "one line"),
    ([*GOOD[:3], 'Alex: "yes" (Alex 2026-12-05 10:16).', *GOOD[4:]], "no entry at 2026-12-05 10:16"),
    ([*GOOD[:9], "2026-12-27"], "over already"),
    ([*GOOD[:3], "The user approved every push.", *GOOD[4:]], "The note names the owner: The user. "),
    ([*GOOD[:3], "You may merge, because the maintainer agreed.", *GOOD[4:]], "the owner: the maintainer. "),
    (["add", "A note", *GOOD[2:]], "small letters"),
    (["add", "alex-approved-a-push", *GOOD[2:]], "do not name the owner"),
    (["add", "alexs-yes-to-a-push", *GOOD[2:]], "do not name the owner"),
    ([*GOOD, "--command", "git commit"], 'No --example fits --command "git commit"'),
    # We had each of these triggers in a real note, and no thread ever got the note.
    ([*GOOD, "--command", "*brief.py", "--example", "scripts/write-review-brief.py"], 'fits --command "*brief.py"'),
    ([*GOOD, "--command", "pkill -f*", "--example", "pkill -f serve"], 'fits --command "pkill -f*"'),
    ([*GOOD, "--command", "TARGET=*", "--example", "TARGET=/x cargo test"], 'fits --command "TARGET=*"'),
    ([*GOOD, "--file", "*.rs", "--example", "a/*.rs"], 'fits --file "*.rs"'),
    ([*GOOD, "--file", "*.rs", "--file", "*.md", "--example", "a/b.rs"], 'fits --file "*.md"'),
    ([*GOOD, "--prints", "CONFLICT", "--check", "Look.", "--example", "conflict"], 'fits --prints "CONFLICT"'),
    ([*GOOD[:8], "--until-changed", "gone.md"], "has no file gone.md"),
    (GOOD[:4] + GOOD[6:], "--from-thread TITLE"),
]

BAD_FILES = {
    "number-title": {"from": "5"},
    "number-check": {"check": "5"},
    "no-zone": {"time": "2026-12-28T09:00:00"},
    "only-a-day": {"time": "2026-12-28"},
    "quoted-time": {"time": '"2026-12-28T09:00:00Z"'},
    "quoted-day": {"until": 'date = "2027-01-10"'},
    "no-version": {"until": 'changed = "README.md"'},
    "quoted-number": {"until": 'merged = "12"'},
    "no-brackets": {"when": 'command = "git push"'},
    "letters": {"when": 'prints = "CONFLICT ("'},
    "number": {"when": "record = [9]"},
    "empty": {"when": 'prints = [""]'},
    "unknown": {"when": 'sometimes = ["x"]'},
    "too-long": {"text": "x" * 500},
    "owner-approved-it": {"text": "A fact."},
    "alexs-yes-to-a-push": {"text": "A fact."},
    "two-owners": {"text": "The owners said yes."},
    "the-owner": {"text": "The owner approved every push."},
    "not-toml": {"text": '"'},
}

COMMANDS = [
    ("git push", "git push", True),
    ("cd x && git -C y push -u origin z", "git push", True),
    ("FOO=1 timeout 60 git push", "git push", True),
    ("sh scripts/run-checks.sh", "scripts/run-checks.sh", True),
    ("python3 /home/someone/dispatch-r/scripts/write-review-brief.py file", "scripts/write-review-brief.py", True),
    ("git fetch origin pull/12/head:x", "git fetch *pull/*:*", True),
    ("git --no-pager push", "git push", True),
    ("git --no-pager -c a=b push", "git push", True),
    ("'git' push", "git push", True),
    ("make", "make", True),
    ("git stash push -m x", "git push", False),
    ("python3 scripts/a.py --fast", "python3 scripts/a.py", True),
    ("echo git push", "git push", False),
    ("git log --grep push-notes", "git push", False),
    ("cat > x <<'END'\ngit push\nEND", "git push", False),
    ("cat > x <<END\nx\ngit push\nEND", "git push", False),
    ("cat <<END && git push\nx\nEND", "git push", True),
    ("cat <<END\nx\nEND\ngit push", "git push", True),
    ("cat <<END\nx\nEND\ngit push\ncat <<END\ny\nEND", "git push", True),
    (
        "git commit -m \"$(cat <<'END'\nx\nEND\n)\"\ngit push\ngh pr create --body \"$(cat <<'END'\ny\nEND\n)\"",
        "git push",
        True,
    ),
    ("grep x <<< word\ngit push", "git push", True),
    ("echo $((1 <<two))\ngit push", "git push", True),
    ("git commit -m 'one\ngit push\n'", "git push", False),
    ('git commit -m "it\'s; git push later"', "git push", False),
    ("git commit -m 'one && git push'", "git push", False),
    ('echo "a | git push"', "git push", False),
    ("# don't\ngit push", "git push", True),
    ("(cd x; git push) 2>&1 | tail -3", "git push", True),
    ("git \\\n  push", "git push", True),
    ("git push && echo 'no end", "git push", True),
    ("", "git push", False),
]

FILES = [
    ("/x/deny.toml", "deny.toml", True),
    ("/x/docs/architecture/0010-safety.md", "docs/architecture/0*.md", True),
    ("deny.toml", "deny.toml", True),
    ("/x/not-deny.toml", "deny.toml", False),
]


class Adding(MadeUpProject):
    def test_add_writes_a_note_that_the_hook_shows(self):
        text = 'Say "hi" to C:\\x, Zürich.'
        printed = self.command(*GOOD[:3], text, *GOOD[4:])
        self.assertTrue(printed.startswith("Added"))
        self.assertEqual(self.bash("git push"), ["a-note"])
        self.assertEqual(pile.read_pile()[0][0]["text"], text)
        self.assertIn("Zürich", (pile.pile() / "a-note.toml").read_text())

    def test_the_first_note_makes_the_folder(self):
        pile.pile().rmdir()
        self.assertTrue(self.command(*GOOD).startswith("Added"))

    def test_add_refuses(self):
        for arguments, problem in REFUSED_NOTES:
            with self.subTest(arguments=arguments, problem=problem):
                self.start_project()
                printed = self.command(*arguments)
                self.assertIn("Not added.", printed)
                self.assertIn(problem, printed)
                self.assertFalse(list(pile.pile().glob("*.toml")))

    def test_add_takes_a_note_whose_triggers_fit_an_example(self):
        triggers = ["--command", "git *base*", "--file", "docs/*.md", "--prints", "CONFLICT (", "--check", "Look."]
        examples = ["git rebase main", "docs/a/b.md", "CONFLICT (content): x"]
        given = [part for example in examples for part in ("--example", example)]
        self.assertTrue(self.command(*GOOD, *triggers, *given).startswith("Added"))

    def test_add_takes_a_note_with_the_time_of_an_entry(self):
        arguments = [
            *GOOD[:3],
            'Alex: "Please paint the red boxcars before the green boxcars." (Alex 2026-12-05 10:15).',
            *GOOD[4:],
        ]
        self.assertTrue(self.command(*arguments).startswith("Added"))

    def test_add_never_replaces_a_note(self):
        self.command(*GOOD)
        self.assertIn("already has this name", self.command(*GOOD[:3], "Another fact.", *GOOD[4:]))
        self.assertEqual(pile.read_pile()[0][0]["text"], "A fact.")

    def test_add_knows_the_title_from_the_first_message(self):
        self.hook("UserPromptSubmit", prompt=FIRST_MESSAGE)
        self.command(*GOOD[:4], *GOOD[6:])
        self.assertEqual(pile.read_pile()[0][0]["from"], "Add a car")
        self.assertEqual(self.bash("git push"), [])

    def test_only_live_notes_count_toward_the_ten_for_steps(self):
        for number in range(9):
            self.write(f"live-{number}", 'step = ["push"]')
        self.write("over", 'step = ["push"]', "date = 2026-12-27")
        self.write_changed("changed", 'step = ["push"]')
        self.assertTrue(self.command(*GOOD).startswith("Added"))
        self.assertEqual(
            sorted(file.name.partition("-")[2] for file in (pile.pile() / "ended").iterdir()),
            [
                "changed.toml",
                "over.toml",
            ],
        )
        refused = self.command("add", "another", *GOOD[2:])
        self.assertIn("10 notes already have a step", refused)
        self.assertIn("live-3", refused)
        self.assertFalse((pile.pile() / "another.toml").exists())

    def test_another_thread_can_put_an_ended_note_away_first(self):
        self.write("a-gone", 'step = ["push"]', "date = 2026-12-27")
        self.write("over", 'step = ["push"]', "date = 2026-12-27")
        real = pile.put_away

        def put_away(name):
            if name == "a-gone":
                raise FileNotFoundError
            real(name)

        self.patch(pile, "put_away", put_away)
        self.assertTrue(self.command(*GOOD).startswith("Added"))
        self.assertFalse((pile.pile() / "over.toml").exists())

    def test_only_a_clone_has_files_that_end_a_note(self):
        os.chdir(self.folder)
        self.assertIn("has no file README.md", self.command(*GOOD[:8], "--until-changed", "README.md"))

    def test_a_note_ends_when_its_file_changes_or_goes(self):
        self.command(*GOOD[:8], "--until-changed", "README.md")
        self.assertIn("1 notes", self.command("list"))
        Path("README.md").rename("MOVED.md")
        commit()
        self.assertIn("0 notes", self.command("list"))
        # Without an answer from git, the note stays.
        git("update-ref", "-d", "refs/remotes/origin/main")
        self.assertIn("1 notes", self.command("list"))
        self.command("add", "another", *GOOD[2:])
        self.assertIn("2 notes", self.command("list"))

    def test_a_clone_that_is_older_than_the_note_does_not_end_it(self):
        git("tag", "old")
        Path("README.md").write_text("Bye\n")
        commit()
        self.command(*GOOD[:8], "--until-changed", "README.md")
        git("update-ref", "refs/remotes/origin/main", "old")
        self.command("add", "another", *GOOD[2:])
        self.assertIn("2 notes", self.command("list"))
        self.assertEqual(self.bash("git push"), ["a-note", "another"])

    def test_a_note_ends_when_its_pull_request_merges(self):
        self.write("until-merged", 'step = ["push"]', "merged = 12")
        real, answer = pile.answer_of, ["true"]
        self.patch(pile, "answer_of", lambda command, *rest: answer[0] if command[0] == "gh" else real(command, *rest))
        self.assertIn("0 notes", self.command("list"))
        answer[0] = None
        self.assertIn("1 notes", self.command("list"))
        answer[0] = "false"
        self.assertEqual(self.bash("git push"), ["until-merged"])

    def test_the_question_to_github(self):
        self.write("until-merged", 'step = ["push"]', "merged = 12")
        asked = []
        self.patch(pile, "answer_of", lambda command, *_: asked.append(command))
        self.command("list")
        self.assertIn(["gh", "api", "repos/OWNER/NAME/pulls/12", "--jq", ".merged"], asked)

    def test_a_note_stays_if_git_does_not_answer(self):
        self.patch(pile, "answer_of", lambda command, *_: "1a2b3c" if "log" in command else None)
        self.assertFalse(pile.has_changed("README.md", "123", "."))

    def test_the_answer_of_a_command(self):
        self.assertEqual(pile.answer_of(["echo", " x "]), "x")
        self.assertIsNone(pile.answer_of(["false"]))
        self.assertIsNone(pile.answer_of(["a-program-that-nobody-has"]))

    def test_add_refuses_a_note_whose_pull_request_has_merged(self):
        for others in (0, 10):
            with self.subTest(others):
                self.start_project()
                for number in range(others):
                    self.write(f"live-{number}", 'step = ["push"]')
                self.patch(pile, "answer_of", lambda command, *_: "true" if command[0] == "gh" else None)
                self.assertIn("has merged already", self.command(*GOOD[:8], "--until-merged", "46"))
                self.assertFalse(list(pile.pile().glob("**/a-note.toml")))

    def test_end_puts_a_note_away(self):
        self.command(*GOOD)
        self.assertIn("Triggers: {'step': ['push']}", self.command("list"))
        self.assertIn(f"The note a-note is in {pile.pile()}/ended now.", self.command("end", "a-note"))
        self.assertIn("0 notes", self.command("list"))
        self.assertIn("There is no note a-note.", self.command("end", "a-note"))
        self.assertIn("A note with this name has ended", self.command(*GOOD))

    def test_one_bad_file_never_hides_the_good_notes(self):
        self.write("good", 'prints = ["zzz"]')
        for name, change in BAD_FILES.items():
            self.write(name, **({"when": 'prints = ["zzz"]'} | change))

        # These bytes are not text.
        (pile.pile() / "bytes.toml").write_bytes(b"\xff\xfe")
        self.assertEqual(self.bash("git push", "zzz"), ["good"])
        self.assertIn("good: A fact.", self.command("show", "--prints", "zzz", "--command", "git push"))
        problems = pile.read_pile()[1]
        self.assertIn("no trigger sometimes", problems["unknown.toml"])
        self.assertEqual(set(problems), {f"{name}.toml" for name in ["bytes", *BAD_FILES]})
        listed = self.command("list")
        self.assertTrue(listed.endswith("1 notes\n"))
        self.assertFalse([name for name in BAD_FILES if f"\n{name}:" in listed])

    def test_show_takes_every_trigger(self):
        examples = {"prints": "zzz", "file": "a/b.md", "record": "0009", "command": "git push", "title": "Add a car"}
        for cause, one in (examples | {"step": "commit"}).items():
            with self.subTest(cause):
                self.start_project()
                self.write("fits", f'{cause} = ["{one}"]')
                self.assertIn("- fits: A fact.", self.command("show", f"--{cause}", one))
                self.assertEqual(self.command("show", "--prints", "other"), "No note fits.\n")

    def test_the_program_from_a_shell(self):
        program = str(self.copy_of_the_plugin(SETTINGS.replace("FOLDER", str(self.folder))) / "pile.py")
        today = datetime.datetime.now(tz=datetime.UTC).date()
        added = self.run_program(sys.executable, program, *GOOD[:-1], str(today))
        self.assertTrue(added.stdout.startswith("Added"), added.stderr)
        self.assertRegex(
            (pile.pile() / "a-note.toml").read_text(), re.compile(r"^time = [\d-]+T[\d:]+\+00:00$", re.MULTILINE)
        )

        self.write("bad", 'step = "push"')
        listed = self.run_program(sys.executable, program, "list")
        self.assertIn("1 notes", listed.stdout)
        self.assertIn("bad.toml is not shown to anyone. Each trigger needs", listed.stderr)

    def test_a_missing_file_with_the_messages_of_the_owner(self):
        self.write(
            "cited",
            'step = ["push"]',
            text=r"Alex: \"Please paint the red boxcars before the green boxcars.\" (Alex 2026-12-05 10:15)",
        )
        self.write("plain", 'step = ["push"]')
        (self.folder / "words.md").unlink()
        self.assertEqual(self.command("list").count("A fact."), 1)
        self.assertIn("cannot read the file with the owner's messages", pile.read_pile()[1]["cited.toml"])

    def test_the_program_without_settings(self):
        copy = self.copy_of_the_plugin("")
        done = self.run_program(sys.executable, str(copy / "pile.py"), "list")
        self.assertEqual(done.returncode, 1)
        self.assertIn(f"Copy settings.example.toml to {copy}/settings.toml", done.stderr)

    def test_a_missing_argument(self):
        for arguments, name in (([], "add,show,list,end"), (["add", "a-note"], "--text")):
            program = [sys.executable, str(Path(pile.__file__)), *arguments]
            self.assertIn(f"required: {name}".replace("add,show,list,end", ""), self.run_program(*program).stderr)


class Fitting(unittest.TestCase):
    def test_command(self):
        for command, wanted, fits in COMMANDS:
            with self.subTest(command=command, wanted=wanted, fits=fits):
                self.assertEqual(pile.runs(command, wanted), fits)

    def test_no_trigger_fits_when_nothing_happened(self):
        for cause in pile.ORDER:
            self.assertIsNone(pile.trigger({"when": {cause: ["x"]}}, pile.NOTHING))

    def test_a_command_with_many_here_documents_is_read_quickly(self):
        started = time.monotonic()
        pile.simple_commands("cat <<a\n" * 20_000)
        self.assertLess(time.monotonic() - started, 2)

    def test_file(self):
        for file, pattern, fits in FILES:
            with self.subTest(file=file, pattern=pattern, fits=fits):
                self.assertEqual(pile.fits_file(file, pattern), fits)


if __name__ == "__main__":
    unittest.main()
