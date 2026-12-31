#!/usr/bin/env python3
"""Tests scripts/check-repeated-names.py: pre-commit run repeated-names-tests --all-files"""

import os
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-repeated-names.py"
CAR = "pub struct Car {\n    pub road_name: String,\n    owner: String,\n    color: String,\n    built: String,\n}\n"
CAR_VALUE = "enum CarValue {\n    RoadName(String),\n    Built(String),\n    Owner { name: String },\n    Color,\n}\n"
# During a commit, git sets variables that name the repository of the commit. If
# the tests kept them, the git commands of the tests would change that repository.
NO_GIT_VARIABLES = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}


class RepeatedNames(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.list_separate_types("")

    def list_separate_types(self, text):
        path = self.root / "scripts/separate-types.toml"
        path.parent.mkdir(exist_ok=True)
        path.write_text(textwrap.dedent(text), encoding="utf-8")

    def add_crate(self, name, source, dependencies=""):
        folder = self.root / "crates" / name / "src"
        folder.mkdir(parents=True)
        (folder / "lib.rs").write_text(source, encoding="utf-8")
        manifest = f'[package]\nname = "{name}"\n\n[dependencies]\n{dependencies}\n'
        (folder.parent / "Cargo.toml").write_text(manifest, encoding="utf-8")

    def findings(self):
        command = [sys.executable, str(SCRIPT)]
        result = subprocess.run(command, cwd=self.root, capture_output=True, text=True, check=False)
        found = result.stdout.splitlines()
        self.advice = result.stderr
        self.assertEqual(result.returncode, 1 if found else 0, result.stderr)
        return found

    def test_an_enum_that_repeats_the_fields_of_a_struct_is_reported(self):
        self.add_crate("records", CAR + CAR_VALUE)
        expected = (
            "crates/records/src/lib.rs:1: the struct records::Car and the enum records::CarValue"
            " (crates/records/src/lib.rs:7) share 4 names: road_name, owner, color, built"
        )
        self.assertEqual(self.findings(), [expected])

    def test_types_of_two_dispatch_r_crates_are_compared(self):
        self.add_crate("dispatchrr-cars", CAR)
        self.add_crate("dispatchrr-web", CAR_VALUE)
        self.assertEqual(len(self.findings()), 1)

    def test_types_are_compared_if_one_crate_depends_on_the_other(self):
        self.add_crate("dispatchrr-storage", CAR, "records.workspace = true")
        self.add_crate("records", CAR_VALUE)
        self.assertEqual(len(self.findings()), 1)

    def test_the_crate_with_the_dependency_can_come_second(self):
        self.add_crate("cars", CAR)
        self.add_crate("records", CAR_VALUE, "cars.workspace = true")
        self.assertEqual(len(self.findings()), 1)

    def test_types_of_two_crates_with_no_link_between_them_pass(self):
        self.add_crate("dispatchrr-cars", CAR)
        self.add_crate("records", CAR_VALUE)
        self.assertEqual(self.findings(), [])

    def test_three_shared_names_pass(self):
        self.add_crate("records", CAR + "struct Paint { road_name: String, owner: String, color: String }")
        self.assertEqual(self.findings(), [])

    def test_four_shared_names_out_of_seven_pass(self):
        same = "road_name: A, owner: A, color: A, built: A"
        car = f"struct Car {{ {same}, length: A, weight: A, load: A }}\n"
        train = f"struct Train {{ {same}, number: A, engineer: A, track: A }}\n"
        self.add_crate("records", car + train)
        self.assertEqual(self.findings(), [])

    def test_six_shared_names_out_of_ten_are_reported(self):
        same = "road_name: A, owner: A, color: A, built: A, length: A, weight: A"
        car = f"struct Car {{ {same}, load: A, model: A, comment: A, place: A }}\n"
        train = f"struct Train {{ {same}, number: A, engineer: A, track: A, route: A }}\n"
        self.add_crate("records", car + train)
        self.assertEqual(len(self.findings()), 1)

    def test_a_name_matches_the_same_name_with_an_ending(self):
        car = "struct Car { road_name: A, unit: A, color_code: A, place_id: A, dcc: A, note_text: A }\n"
        self.add_crate("records", car + "enum CarValue { Road, UnitNumber, Color, Place, DccKey, Note }\n")
        expected = (
            "crates/records/src/lib.rs:1: the struct records::Car and the enum records::CarValue"
            " (crates/records/src/lib.rs:2) share 6 names: unit (UnitNumber), dcc (DccKey), road_name (Road),"
            " color_code (Color), place_id (Place), note_text (Note)"
        )
        self.assertEqual(self.findings(), [expected])

    def test_two_names_with_different_endings_do_not_match(self):
        car = "struct Car { road_name: A, owner: A, color: A, built: A }\n"
        self.add_crate("records", car + "struct Train { road_number: A, owner: A, color: A, built: A }\n")
        self.assertEqual(self.findings(), [])

    def test_one_name_does_not_match_two_names(self):
        car = "struct Car { road_name: A, road_number: A, owner: A, color: A }\n"
        self.add_crate("records", car + "struct Train { road: A, owner: A, color: A }\n")
        self.assertEqual(self.findings(), [])

    def test_code_that_only_tests_use_is_left_out(self):
        self.add_crate("records", CAR + "#[cfg(test)]\n// Sample cars.\nmod tests {\n" + CAR_VALUE + "}\n")
        self.assertEqual(self.findings(), [])

    def test_a_file_of_tests_is_left_out(self):
        self.add_crate("records", CAR + "#[cfg(test)]\nmod tests;\n")
        (self.root / "crates/records/src/tests.rs").write_text(CAR_VALUE, encoding="utf-8")
        self.assertEqual(self.findings(), [])

    def test_a_listed_pair_passes_and_an_entry_can_hold_three_types(self):
        self.add_crate("records", CAR + CAR_VALUE + CAR.replace("Car", "Wagon"))
        self.list_separate_types(
            """\
            [[separate]]
            types = ["records::Wagon", "records::Car", "records::CarValue"]
            reason = "The wagon belongs to another railroad."
            """
        )
        self.assertEqual(self.findings(), [])

    def test_two_types_with_the_same_name_can_be_listed(self):
        self.add_crate("records", CAR + "mod saved {\n" + CAR + "}\n")
        self.assertEqual(len(self.findings()), 1)
        self.list_separate_types(
            '[[separate]]\ntypes = ["records::Car", "records::Car"]\nreason = "The second type is only for the file."\n'
        )
        self.assertEqual(self.findings(), [])

    def test_a_new_type_with_the_name_of_a_listed_type_is_reported(self):
        self.add_crate("records", CAR + CAR_VALUE + "mod saved {\n" + CAR + "}\n")
        self.list_separate_types(
            '[[separate]]\ntypes = ["records::Car", "records::CarValue"]\nreason = "CarValue holds one value."\n'
        )
        expected = (
            "crates/records/src/lib.rs:1: the struct records::Car and the struct records::Car"
            " (crates/records/src/lib.rs:14) share 4 names: road_name, owner, color, built"
        )
        self.assertEqual(self.findings(), [expected])
        self.assertIn("Name that problem in the entry", self.advice)

    def test_an_entry_without_a_reason_is_reported(self):
        self.add_crate("records", CAR + CAR_VALUE)
        self.list_separate_types('[[separate]]\ntypes = ["records::Car", "records::CarValue"]\nreason = " "\n')
        expected = "scripts/separate-types.toml: give a reason for the entry with records::Car."
        self.assertEqual(self.findings(), [expected])

    def test_a_listed_pair_that_shares_too_few_names_is_reported(self):
        load = "length: A, weight: A, load: A, track: A"
        both = f"road_name: A, owner: A, color: A, built: A, {load}"
        self.add_crate("records", CAR + f"struct Everything {{ {both} }}\nstruct Load {{ {load} }}\n")
        self.list_separate_types(
            """\
            [[separate]]
            types = ["records::Everything", "records::Car", "records::Load"]
            reason = "Everything has the fields of a car and of a load."
            """
        )
        expected = (
            "scripts/separate-types.toml: records::Car and records::Load do not share enough names to be in one entry."
            " Take one of the two out of the entry, or delete the whole entry."
        )
        self.assertEqual(self.findings(), [expected])
        self.assertEqual(self.advice, "")

    def git(self, *args):
        command = ["git", "-c", "user.name=test", "-c", "user.email=test@example.invalid", *args]
        answer = subprocess.run(
            command, cwd=self.root, env=NO_GIT_VARIABLES, capture_output=True, text=True, check=True
        )
        return answer.stdout.strip()

    def stage(self):
        self.git("add", "--all")
        return self.git("write-tree")

    def new_types(self, before, after):
        command = [sys.executable, str(SCRIPT), "--new-types", before, after]
        return subprocess.run(command, cwd=self.root, env=NO_GIT_VARIABLES, capture_output=True, text=True, check=False)

    def test_new_and_edited_types_are_listed_beside_the_most_similar_types(self):
        self.git("init", "-q")
        no_crates = self.stage()
        self.add_crate("records", CAR + "struct Train { owner: A }\nstruct Paint { color: A, built: A }\n")
        before = self.stage()
        source = self.root / "crates/records/src/lib.rs"
        edited = "struct Train { owner: A, color: A, built: A }\nenum Unlike { Car }\n"
        source.write_text(
            "// A moved type.\n" + CAR + edited + "struct Paint { color: A, built: A }\n", encoding="utf-8"
        )
        after = self.stage()
        source.unlink()

        expected = [
            "- `crates/records/src/lib.rs:8`: the struct `records::Train`",
            "  - `crates/records/src/lib.rs:2`: the struct `records::Car` shares owner, color, built",
            "  - `crates/records/src/lib.rs:10`: the struct `records::Paint` shares color, built",
            "- `crates/records/src/lib.rs:9`: the enum `records::Unlike`",
        ]
        self.assertEqual(self.new_types(before, after).stdout.splitlines(), expected)
        self.assertEqual(self.new_types(after, after).stdout, "")
        self.assertEqual(len(self.new_types(no_crates, before).stdout.splitlines()), 5)
        self.assertEqual(self.new_types(after, no_crates).stdout, "")

    def test_a_copy_of_a_type_is_listed_but_a_new_order_of_fields_is_not(self):
        self.git("init", "-q")
        car = "struct Car { owner: A, color: A }\n"
        self.add_crate("records", car)
        before = self.stage()
        source = self.root / "crates/records/src"
        (source / "lib.rs").write_text("struct Car { color: A, owner: A }\n", encoding="utf-8")
        self.assertEqual(self.new_types(before, self.stage()).stdout, "")

        (source / "yard.rs").write_text(car, encoding="utf-8")
        expected = [
            "- `crates/records/src/yard.rs:1`: the struct `records::Car`",
            "  - `crates/records/src/lib.rs:1`: the struct `records::Car` shares owner, color",
        ]
        self.assertEqual(self.new_types(before, self.stage()).stdout.splitlines(), expected)

    def test_a_cargo_file_inside_a_crate_is_not_another_crate(self):
        self.add_crate("dispatchrr-cars", CAR)
        self.add_crate("dispatchrr-cars/samples/crates/copy", CAR)
        self.assertEqual(self.findings(), [])

    def test_the_five_types_that_share_the_most_names_are_listed(self):
        self.git("init", "-q")
        before = self.stage()
        pairs = "".join(f"struct Pair{number} {{ owner: A, color: A }}\n" for number in range(5))
        source = pairs + "struct Triple { owner: A, color: A, built: A }\nstruct One { built: A }\n"
        self.add_crate("records", source + "struct Train { owner: A, color: A, built: A, length: A }\n")
        answer = self.new_types(before, self.stage()).stdout

        similar = answer.partition("struct `records::Train`\n")[2].splitlines()
        names = [line.split("`")[3] for line in similar]
        self.assertEqual(names, ["records::Triple", *(f"records::Pair{number}" for number in range(4))])

    def test_a_tree_that_does_not_exist_is_an_error(self):
        self.git("init", "-q")
        answer = self.new_types("no-such-tree", "no-such-tree")
        self.assertEqual(answer.returncode, 1)
        self.assertIn("no-such-tree", answer.stderr)


if __name__ == "__main__":
    unittest.main()
