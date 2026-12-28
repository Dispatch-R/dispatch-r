//! These tests check which values [JMRI](https://www.jmri.org/) accepts. The
//! road numbers come from "Road numbers that JMRI's windows refuse" in
//! `docs/reference/jmri-inventory-files.md`. The list of characters comes from
//! <https://www.w3.org/TR/xml/#charsets>.

use jmri_records::{accepts_road_number, accepts_text, accepts_weight};

#[test]
fn a_road_number_in_a_form_that_jmri_accepts() {
    for number in [
        "",
        "12345",
        "1234567890",
        "12345-0042",
        "12345-0042-1",
        "1234567890-0042",
        "1234567-(1)",
        "1234567890-2147483647",
        "1234567890-0042-anything",
        "ABC-DEF-GH",
        "éééééééééé",
    ] {
        assert!(accepts_road_number(number), "{number}");
    }
}

#[test]
fn a_road_number_in_a_form_that_jmri_refuses() {
    for number in [
        "12345678901",
        "1234567890-AB",
        "12345678901-0042",
        "1234567890-2147483648",
        "1234567890-",
        "1234567890-+42",
        "1234567890-(1",
        "1234567890-1)",
    ] {
        assert!(!accepts_road_number(number), "{number}");
    }
}

#[test]
fn a_character_that_jmri_refuses_in_every_road_number() {
    for letter in ['.', '<', '>', ':', '"', '/', '\\', '|', '?', '*'] {
        assert!(!accepts_road_number(&format!("12{letter}3")), "{letter}");
        let number = format!("12345-0042-{letter}");
        assert!(!accepts_road_number(&number), "{number}");
    }
}

#[test]
fn a_weight_is_a_number_of_ounces() {
    for weight in ["", "0", "2.5"] {
        assert!(accepts_weight(weight), "{weight}");
    }

    for weight in [
        ".", "2,5", "2.5 oz", "-1", "1e3", "inf", "NaN", " 2", "2.5.1",
    ] {
        assert!(!accepts_weight(weight), "{weight}");
    }
}

#[test]
fn a_text_can_have_every_character_that_xml_allows() {
    for text in [
        "",
        "Needs a coupler\r\n\tand paint",
        "<&\">",
        "é 🚂",
        "\u{FFFD}",
    ] {
        assert!(accepts_text(text), "{text:?}");
    }

    for text in ["\0", "a\u{1}b", "\u{B}", "\u{1F}", "\u{FFFE}", "\u{FFFF}"] {
        assert!(!accepts_text(text), "{text:?}");
    }
}

#[test]
fn the_reader_of_xml_files_accepts_the_same_characters() {
    // The reader sees `<` and `&` as markup.
    for letter in ('\0'..='\u{1FFFF}').filter(|letter| !['<', '&'].contains(letter)) {
        let text = letter.to_string();
        let is_read = roxmltree::Document::parse(&format!("<a>{text}</a>")).is_ok();
        assert_eq!(accepts_text(&text), is_read, "{text:?}");
    }
}
