//! These tests link and count short lists of equipment entries and DCC entries.
//! Each entry is written as a road name, a space, and a road number.

use std::num::NonZeroU8;

use dispatchrr_equipment::{
    CopyForm, LinkEntry, RoadNumber, RoadNumberSettings, count_locomotives, link_records,
};

const SETTINGS: RoadNumberSettings = RoadNumberSettings {
    code_digits: NonZeroU8::new(4),
    copy_form: CopyForm::Plain,
};

const NO_CODES: RoadNumberSettings = RoadNumberSettings {
    code_digits: None,
    copy_form: CopyForm::Plain,
};

// A road name, a road number, and the parts of the road number.
type Split<'a> = (&'a str, &'a str, RoadNumber);

fn split(entry: &str) -> Split<'_> {
    split_with(SETTINGS, entry)
}

fn split_with(settings: RoadNumberSettings, entry: &str) -> Split<'_> {
    let (road, number) = entry.rsplit_once(' ').unwrap_or_default();
    (road, number, RoadNumber::read(number, settings))
}

fn entry<'a>((road, number, parts): &'a Split<'_>) -> LinkEntry<'a> {
    LinkEntry {
        road,
        number,
        parts,
        dcc_key: None,
        is_car: false,
    }
}

// Gives the linked entries as text, in alphabetical order.
fn links<'a>(equipment: &[&'a str], dcc: &[&'a str]) -> Vec<(&'a str, &'a str)> {
    links_with(SETTINGS, equipment, dcc)
}

// Splits the numbers in `dcc` with `dcc_settings`.
fn links_with<'a>(
    dcc_settings: RoadNumberSettings,
    equipment: &[&'a str],
    dcc: &[&'a str],
) -> Vec<(&'a str, &'a str)> {
    let split_equipment: Vec<_> = equipment.iter().copied().map(split).collect();
    let split_dcc = dcc.iter().map(|entry| split_with(dcc_settings, entry));
    let split_dcc: Vec<_> = split_dcc.collect();
    let equipment_entries: Vec<_> = split_equipment.iter().map(entry).collect();
    let dcc_entries: Vec<_> = split_dcc.iter().map(entry).collect();

    let mut linked: Vec<_> = link_records(&equipment_entries, &dcc_entries, true)
        .pairs
        .into_iter()
        .filter_map(|link| Some((*equipment.get(link.equipment)?, *dcc.get(link.dcc)?)))
        .collect();
    linked.sort_unstable();
    linked
}

fn count(equipment: &[&str], dcc: &[&str]) -> usize {
    let equipment: Vec<_> = equipment.iter().copied().map(split).collect();
    let dcc: Vec<_> = dcc.iter().copied().map(split).collect();
    count_split(&equipment, &dcc)
}

// Counts the locomotives, then counts them again with one list reversed and
// with the two lists swapped. The number must stay the same.
fn count_split(equipment: &[Split<'_>], dcc: &[Split<'_>]) -> usize {
    let equipment_entries: Vec<_> = equipment.iter().map(entry).collect();
    let mut dcc_entries: Vec<_> = dcc.iter().map(entry).collect();
    let counted = count_locomotives(&equipment_entries, &dcc_entries, true);

    dcc_entries.reverse();
    assert_eq!(
        count_locomotives(&equipment_entries, &dcc_entries, true),
        counted
    );
    assert_eq!(
        count_locomotives(&dcc_entries, &equipment_entries, true),
        counted
    );
    counted
}

#[test]
fn the_same_road_and_full_number_link() {
    let numbers = ["ATSF 2650", "ATSF 2651-0042", "ATSF 2652-1", "SP 2650"];
    let reversed = ["SP 2650", "ATSF 2652-1", "ATSF 2651-0042", "ATSF 2650"];

    let expected = numbers.map(|number| (number, number));
    assert_eq!(links(&numbers, &reversed), expected);
}

#[test]
fn a_number_links_to_the_same_number_with_a_code_or_copy_number() {
    let base = "ATSF 2650";

    for longer in ["ATSF 2650-0042", "ATSF 2650-0042-1", "ATSF 2650-1"] {
        assert_eq!(links(&["SP 1", longer], &[base]), [(longer, base)]);
        assert_eq!(links(&[base], &["SP 1", longer]), [(base, longer)]);
    }
}

#[test]
fn a_full_match_wins_over_a_base_match() {
    let coded = "ATSF 2650-0042";

    assert_eq!(links(&[coded], &["ATSF 2650", coded]), [(coded, coded)]);
    assert_eq!(links(&["ATSF 2650", coded], &[coded]), [(coded, coded)]);
}

#[test]
fn a_full_match_leaves_the_remaining_two_to_link_by_base_number() {
    let base = "ATSF 2650";
    let coded = "ATSF 2650-0042";
    let other = "ATSF 2650-0043";

    let expected = [(base, other), (coded, coded)];
    assert_eq!(links(&[base, coded], &[coded, other]), expected);
    let expected = [(coded, coded), (other, base)];
    assert_eq!(links(&[coded, other], &[base, coded]), expected);
}

#[test]
fn entries_that_do_not_fit_stay_unpaired() {
    let cases = [
        ("ATSF 2650-0042", "ATSF 2650-0043"),
        ("ATSF 2650-0042", "ATSF 2650-1"),
        ("ATSF 2650", "SP 2650"),
        ("ATSF 2650", "SP 2650-0042"),
        ("ATSF 2650", "atsf 2650"),
        ("ATSF 2650", "ATSF 02650"),
        (" 2650", " 2650"),
        (" 2650", " 2650-0042"),
        ("ATSF ", "ATSF "),
        ("ATSF -0042", "ATSF -0042"),
        ("ATSF ", "ATSF -0042"),
    ];

    for (equipment, dcc) in cases {
        assert_eq!(links(&[equipment], &[dcc]), []);
    }
}

#[test]
fn a_repeat_on_either_side_blocks_the_link() {
    let cases = [
        (["ATSF 2650", "ATSF 2650"], "ATSF 2650"),
        (["ATSF 2650-0042", "ATSF 2650-0042"], "ATSF 2650-0042"),
        (["ATSF 2650-0042", "ATSF 2650-0043"], "ATSF 2650"),
        (["ATSF 2650", "ATSF 2650"], "ATSF 2650-0042"),
    ];

    for (repeats, single) in cases {
        assert_eq!(links(&repeats, &[single]), []);
        assert_eq!(links(&[single], &repeats), []);
    }
}

#[test]
fn an_entry_with_a_repeated_full_match_does_not_link_by_base_number() {
    let coded = "ATSF 2650-0042";
    let repeats = [coded, coded, "ATSF 2650"];

    assert_eq!(links(&[coded], &repeats), []);
    assert_eq!(links(&repeats, &[coded]), []);
}

#[test]
fn an_entry_that_does_not_fit_does_not_block_a_link() {
    let base_and_coded = ["ATSF 2650", "ATSF 2650-0042"];
    let other = "ATSF 2650-0043";

    assert_eq!(links(&base_and_coded, &[other]), [("ATSF 2650", other)]);
    assert_eq!(links(&[other], &base_and_coded), [(other, "ATSF 2650")]);
}

#[test]
fn the_order_of_the_lists_does_not_matter() {
    let mut equipment = ["N 1", "N 2", "N 2-0042", "N 3-0001", "N 4", "N 4"];
    let mut dcc = ["N 1-1", "N 2-0042", "N 2-0043", "N 3", "N 3-0002", "N 4"];
    let expected = links(&equipment, &dcc);
    assert_eq!(expected.len(), 4);

    equipment.reverse();
    assert_eq!(links(&equipment, &dcc), expected);
    dcc.reverse();
    assert_eq!(links(&equipment, &dcc), expected);
}

#[test]
fn two_names_of_one_railroad_link() {
    for number in ["2650", "2650-0042"] {
        let mark = format!("ATSF {number}");
        let name = format!("Santa Fe {number}");
        assert_eq!(links(&[&mark], &[&name]), [(&*mark, &*name)]);
        assert_eq!(links(&[&name], &[&mark]), [(&*name, &*mark)]);
        assert_eq!(links(&["ATSF 2650"], &[&name]), [("ATSF 2650", &*name)]);
        assert_eq!(links(&[&name], &["ATSF 2650"]), [(&*name, "ATSF 2650")]);
    }
}

#[test]
fn two_marks_of_one_railroad_do_not_link() {
    assert_eq!(links(&["CP 10"], &["CPAA 10"]), []);
    assert_eq!(links(&["CP 10"], &["CPAA 10-0042"]), []);

    let marks = ["CP 10", "CPAA 10"];
    assert_eq!(links(&marks, &marks), marks.map(|mark| (mark, mark)));
}

// The name in the second list fits both marks.
#[test]
fn a_name_that_fits_two_marks_does_not_link() {
    let marks = ["CP 10", "CPAA 10"];
    let name = "Canadian Pacific 10";

    assert_eq!(links(&marks, &[name]), []);
    assert_eq!(links(&[name], &marks), []);
    assert_eq!(links(&["CP 10"], &["CP 10", name]), []);
    assert_eq!(links(&["CP 10"], &[name, "CPAA 10-0042"]), []);
}

#[test]
fn a_name_that_several_railroads_share_links_only_to_itself() {
    let shared = "Southern Railway 10";

    assert_eq!(links(&[shared], &["SOU 10"]), []);
    assert_eq!(links(&["SOU 10"], &[shared]), []);
    assert_eq!(links(&["SOU 10", shared], &[shared]), [(shared, shared)]);
}

#[test]
fn two_names_of_one_railroad_in_one_list_block_the_link() {
    let both = ["ATSF 2650", "Santa Fe 2650"];

    for single in ["ATSF 2650", "Santa Fe 2650", "ATSF 2650-0042"] {
        assert_eq!(links(&both, &[single]), []);
        assert_eq!(links(&[single], &both), []);
    }
}

// ROCK and RI are marks of the Rock Island. The name fits both marks, but the
// marks do not fit each other.
#[test]
fn a_locomotive_that_one_list_has_twice_does_not_link_to_another_mark() {
    for (both, single) in [
        (["ROCK 7", "Rock Island 7"], "RI 7"),
        (["ROCK 7", "Rock Island 7"], "RI 7-0061"),
        (["ROCK 7-0061", "Rock Island 7-0061"], "RI 7"),
        (["ROCK 7-0061", "Rock Island 7-0061"], "RI 7-0061"),
    ] {
        assert_eq!(links(&both, &[single]), []);
        assert_eq!(links(&[single], &both), []);
    }
}

#[test]
fn a_number_with_a_code_blocks_the_same_number_without_one() {
    for longer in ["ATSF 7-0061", "ATSF 7-2", "Santa Fe 7-0061"] {
        let both = ["ATSF 7", longer];
        assert_eq!(links(&both, &["ATSF 7"]), []);
        assert_eq!(links(&["ATSF 7"], &both), []);
        assert_eq!(links(&both, &both), both.map(|number| (number, number)));
    }
}

// The base number has a different code in each list.
#[test]
fn a_number_that_was_blocked_does_not_link_by_its_base_number() {
    let equipment = ["ATSF 7", "ATSF 7-0061"];
    let dcc = ["ATSF 7", "ATSF 7-0062"];

    assert_eq!(links(&equipment, &dcc), []);
}

#[test]
fn numbers_of_other_railroads_do_not_block_a_link() {
    let equipment = ["ATSF 7", "SP 7-0061", "CP 7"];
    let dcc = ["Santa Fe 7", "CPAA 7-0061", "CP 7"];

    let expected = [("ATSF 7", "Santa Fe 7"), ("CP 7", "CP 7")];
    assert_eq!(links(&equipment, &dcc), expected);
}

#[test]
fn the_same_full_number_links_when_the_lists_are_split_by_different_settings() {
    let coded = "ATSF 2650-0042";
    let numbers = [coded, "ATSF 2650"];

    let expected = [("ATSF 2650", "ATSF 2650"), (coded, coded)];
    assert_eq!(links_with(NO_CODES, &numbers, &numbers), expected);
}

#[test]
fn empty_lists_count_as_no_locomotives() {
    assert_eq!(count(&[], &[]), 0);
}

#[test]
fn a_linked_pair_counts_once() {
    assert_eq!(
        count(&["ATSF 2650", "SP 1"], &["ATSF 2650-0042", "SP 1"]),
        2
    );
}

#[test]
fn only_the_entries_left_after_linking_are_paired_for_the_count() {
    let equipment = ["ATSF 2650", " 2650-0042"];
    let dcc = ["ATSF 2650-0042", " 2650-0043"];

    assert_eq!(count(&equipment, &dcc), 3);
}

#[test]
fn the_same_full_number_fits_when_the_lists_are_split_by_different_settings() {
    let equipment = [split("ATSF 2650-0042")];

    for number in ["ATSF 2650-0042", " 2650-0042"] {
        let dcc = split_with(NO_CODES, number);
        assert_eq!(count_split(&equipment, &[dcc]), 1);
    }
}

#[test]
fn the_same_number_split_two_ways_in_one_list_is_compared_both_ways() {
    let number = "ATSF 2650-0042";
    let equipment = [split(number), split_with(NO_CODES, number)];
    let dcc = [split("ATSF 2650"), split("ATSF 2650")];

    assert_eq!(count_split(&equipment, &dcc), 3);
}

#[test]
fn repeats_count_as_the_fewest_locomotives_they_can_stand_for() {
    let repeats = ["ATSF 2650", "ATSF 2650"];

    assert_eq!(count(&["ATSF 2650"], &repeats), 2);
    assert_eq!(count(&repeats, &repeats), 2);
    assert_eq!(count(&["ATSF 2650", "ATSF 2650-1"], &repeats), 2);
    assert_eq!(count(&["ATSF 2650-1", "ATSF 2650-1"], &["ATSF 2650-1"]), 2);
}

#[test]
fn an_empty_road_name_fits_any_road_name() {
    for number in ["2650", "2650-0042"] {
        let named = format!("ATSF {number}");
        let unnamed = format!(" {number}");

        assert_eq!(count(&[&unnamed], &[&named]), 1);
        assert_eq!(count(&[&unnamed], &[&unnamed]), 1);
        assert_eq!(count(&[" 2650"], &[&named]), 1);
    }
}

#[test]
fn an_entry_that_fits_two_leaves_the_right_one_for_the_other() {
    let equipment = [" 2650", "ATSF 2650-0042"];
    let dcc = ["SP 2650", " 2650-0042"];

    assert_eq!(count(&equipment, &dcc), 2);
}

#[test]
fn entries_that_do_not_fit_count_one_each() {
    let cases = [
        ("ATSF 2650-0042", "ATSF 2650-0043"),
        (" 2650-0042", "ATSF 2650-0043"),
        ("ATSF 2650", "SP 2650"),
        ("ATSF 2650", "ATSF 2651"),
        (" 2650", " 2651"),
        ("ATSF ", "ATSF "),
        ("ATSF -0042", "ATSF -0042"),
    ];

    for (equipment, dcc) in cases {
        assert_eq!(count(&[equipment], &[dcc]), 2);
    }
}

#[test]
fn two_names_of_one_railroad_count_once() {
    let marks = ["ATSF 2650", "ATSF 2650-0042"];

    for (single, repeats) in [
        ("Santa Fe 2650", ["ATSF 2650", "ATSF 2650"]),
        ("Santa Fe 2650", marks),
        ("Santa Fe 2650-0042", ["ATSF 2650", "ATSF 2650"]),
    ] {
        assert_eq!(links(&[single], &repeats), []);
        assert_eq!(count(&[single], &repeats), 2);
    }
}

#[test]
fn two_marks_of_one_railroad_count_as_two_locomotives() {
    let marks = ["CP 10", "CPAA 10"];

    assert_eq!(count(&["CP 10"], &["CPAA 10"]), 2);
    assert_eq!(count(&marks, &["Canadian Pacific 10"]), 2);
    assert_eq!(count(&["Southern Railway 10"], &["SOU 10"]), 2);
}
