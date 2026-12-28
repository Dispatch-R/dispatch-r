//! These tests read and write comments that hold a name and a description. The
//! rules are in section 1 of `docs/architecture/0005-inventory.md`.
//!
//! Some tests make up texts at random. If one of these tests fails, it prints
//! the shortest text that causes the failure.

use dispatchrr_equipment::NameAndDescription;
use proptest::prelude::*;

// With only a few characters to choose from, a text often has two quotes side
// by side.
const RANDOM_TEXT: &str = "[\"“” \n(0aé]{0,10}";

fn parts(name: &str, description: &str) -> NameAndDescription {
    NameAndDescription {
        name: name.to_owned(),
        description: description.to_owned(),
    }
}

#[test]
fn a_name_in_quotes_is_split_from_the_description() {
    let cases = [
        (
            "\"C.K. Holliday\" needs work",
            "C.K. Holliday",
            "needs work",
        ),
        ("\"C.K. Holliday\"", "C.K. Holliday", ""),
        ("\"C.K. Holliday\" ", "C.K. Holliday", ""),
        (
            " \"C.K. Holliday\"\nneeds work",
            "C.K. Holliday",
            "needs work",
        ),
        (
            "\"Mallard\" has a \"new\" tender",
            "Mallard",
            "has a \"new\" tender",
        ),
        ("\"Mallard\" \"Old\" decal", "Mallard", "\"Old\" decal"),
    ];

    for (comment, name, description) in cases {
        assert_eq!(NameAndDescription::read(comment), parts(name, description));
    }
}

#[test]
fn a_comment_without_a_name_in_quotes_is_the_description() {
    for comment in [
        "",
        "SP Heritage unit",
        "The \"old\" one",
        "\"Mallard needs work",
        "\"",
        "\"\" needs work",
        "\" \" needs work",
        "“Mallard” needs work",
    ] {
        assert_eq!(NameAndDescription::read(comment), parts("", comment));
    }
}

#[test]
fn a_new_name_and_description_are_written_into_the_comment() {
    let cases = [
        (
            "C.K. Holliday",
            "needs work",
            "\"C.K. Holliday\" needs work",
        ),
        (" C.K. Holliday ", "", "\"C.K. Holliday\""),
        ("", "SP Heritage unit", "SP Heritage unit"),
        (" ", "SP Heritage unit", "SP Heritage unit"),
        ("", "", ""),
    ];

    for (name, description, expected) in cases {
        assert_eq!(parts(name, description).write("old text"), expected);
    }
}

#[test]
fn a_straight_quote_that_would_mark_a_name_becomes_curly() {
    let cases = [
        ("The \"Big\" One", "", "\"The “Big” One\""),
        ("\"Mallard\"", "", "\"“Mallard”\""),
        ("One (\"Big\")", "", "\"One (“Big”)\""),
        ("", "\"Old\" decal", "“Old\" decal"),
        ("Mallard", "\"Old\" decal", "\"Mallard\" “Old\" decal"),
        ("", "12\" long", "12\" long"),
    ];

    for (name, description, expected) in cases {
        assert_eq!(parts(name, description).write(""), expected);
    }
}

#[test]
fn a_new_name_leaves_the_description_as_it_was() {
    let old_comment = "\"Mallard\" \"Old\" decal";

    let renamed = parts("Mallard II", "\"Old\" decal").write(old_comment);
    assert_eq!(renamed, "\"Mallard II\" \"Old\" decal");

    let unnamed = parts("", "\"Old\" decal").write(old_comment);
    assert_eq!(unnamed, "“Old\" decal");
}

proptest! {
    #[test]
    fn a_comment_stays_the_same_if_nobody_changes_its_parts(comment in RANDOM_TEXT) {
        prop_assert_eq!(NameAndDescription::read(&comment).write(&comment), comment);
    }

    #[test]
    fn a_new_name_and_description_are_read_back(
        name in "[a-z“”(]( ?[a-z“”(]){0,5}",
        description in "([a-z“”(][a-z\"“” ]{0,8}[a-z\"“”])?",
    ) {
        let new = parts(&name, &description);
        prop_assert_eq!(NameAndDescription::read(&new.write("")), new);
    }

    #[test]
    fn any_text_that_a_person_types_stays_in_its_own_part(
        name in RANDOM_TEXT,
        description in RANDOM_TEXT,
    ) {
        let straight = |text: &str| text.trim().replace(['“', '”'], "\"");
        let comment = parts(&name, &description).write("old text");
        let read = NameAndDescription::read(&comment);

        prop_assert_eq!(straight(&read.name), straight(&name));
        prop_assert_eq!(straight(&read.description), straight(&description));
    }
}
