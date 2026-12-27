//! Some railroad programs have two lists of locomotives. One list has the
//! equipment records, and the other has the DCC records. The same locomotive
//! can be in both lists. This module finds its two entries and links them. The
//! full rules are in `docs/architecture/0005-inventory.md`, section 5.
//!
//! A car can also have a DCC record. We link a car only by its DCC key and
//! never by its road number.

use std::collections::{HashMap, HashSet};

use railroad_names::is_same_railroad;

use crate::dcc_key_link::link_by_dcc_key;
use crate::{RecordLinks, RoadNumber};

/// Holds the road name and number of an equipment record or a DCC record. If a
/// DCC record has neither, take both from its key, such as `Santa Fe 2650`.
#[derive(Debug, Clone, Copy)]
pub struct LinkEntry<'a> {
    /// The road name, such as `ATSF`.
    pub road: &'a str,
    /// The full road number, such as `2650-0042`.
    pub number: &'a str,
    /// The parts of `number`, from [`RoadNumber::read`].
    pub parts: &'a RoadNumber,
    /// The key of the DCC record. An equipment entry has `None` if its record
    /// does not name a DCC record.
    pub dcc_key: Option<&'a str>,
    /// True for the equipment record of a car.
    pub is_car: bool,
}

/// An equipment entry and a DCC entry for the same car or locomotive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordLink {
    /// The index in the list of equipment entries.
    pub equipment: usize,
    /// The index in the list of DCC entries.
    pub dcc: usize,
}

// An entry with its index in the caller's list.
type Indexed<'a> = (usize, LinkEntry<'a>);

// Holds an equipment entry and a DCC entry. They may be the same locomotive.
#[derive(Clone, Copy)]
struct Pair<'a> {
    equipment: Indexed<'a>,
    dcc: Indexed<'a>,
}

// Holds the locomotives that we can still link by road name and number.
struct Unlinked<'a> {
    equipment: Vec<Indexed<'a>>,
    dcc: Vec<Indexed<'a>>,
}

/// Links entries by DCC key. Then links the other locomotives by road name and
/// number. Set `dcc_was_read` to `false` if the DCC records could not be read
/// this time. `dcc` can then hold the records from an earlier read.
pub fn link_records(
    equipment: &[LinkEntry<'_>],
    dcc: &[LinkEntry<'_>],
    dcc_was_read: bool,
) -> RecordLinks {
    let mut links = link_by_dcc_key(equipment, dcc, dcc_was_read);
    // We check the DCC keys first. The road number check then skips every entry
    // that is already linked. It also skips an entry if its DCC record could
    // not be read, or if several equipment entries name the same DCC record.
    let mut skipped_equipment = links.settled_equipment();
    skipped_equipment.extend(&links.disputed_equipment);
    let mut skipped_dcc = links.settled_dcc();
    skipped_dcc.extend(&links.disputed_dcc);
    let unlinked = Unlinked {
        equipment: entries_that_can_link(equipment, &skipped_equipment),
        dcc: entries_that_can_link(dcc, &skipped_dcc),
    };
    let by_number = link_by_number(&unlinked).into_iter();
    links.pairs.extend(by_number.map(|pair| RecordLink {
        equipment: pair.equipment.0,
        dcc: pair.dcc.0,
    }));
    links
}

// Returns the entries that have a road name, a road number, and a base number.
// Skips cars and the entries in `settled`.
fn entries_that_can_link<'a>(
    entries: &[LinkEntry<'a>],
    settled: &HashSet<usize>,
) -> Vec<Indexed<'a>> {
    entries
        .iter()
        .copied()
        .enumerate()
        .filter(|(index, _)| !settled.contains(index))
        .filter(|(_, entry)| !entry.is_car)
        .filter(|(_, entry)| !entry.road.is_empty() && !entry.parts.base.is_empty())
        .collect()
}

// TODO: Also use the railroad names that a person added, such as "Warbonnet"
// for ATSF. The layout's settings need a place for those names first.
fn link_by_number<'a>(unlinked: &Unlinked<'a>) -> Vec<Pair<'a>> {
    let repeated_equipment = repeated_entries(&unlinked.equipment);
    let repeated_dcc = repeated_entries(&unlinked.dcc);
    let has_repeated_entry = |pair: &Pair<'_>| {
        repeated_equipment.contains(&pair.equipment.0) || repeated_dcc.contains(&pair.dcc.0)
    };

    let same_number = unlinked.pairs_that_fit(|entry| entry.number, have_same_full_number);
    let (mut links, mut without_code_or_copy): (Vec<_>, Vec<_>) = only_single_fits(&same_number)
        .into_iter()
        .filter(|pair| !has_repeated_entry(pair))
        .partition(|pair| {
            has_code_or_copy_number(&pair.equipment.1) || has_code_or_copy_number(&pair.dcc.1)
        });

    // Both lists can have a `2650`. If a `2650-0042` is left over, it may be
    // the same locomotive as one of these. A person then has to pair them.
    let after_codes = unlinked.without(&links);
    let entries = after_codes.equipment.iter().chain(&after_codes.dcc);
    let groups = group_by(entries, |entry| &entry.parts.base);
    without_code_or_copy.retain(|pair| !has_another_with_base_number(&groups, pair));
    links.extend(without_code_or_copy);

    // If an entry has the same full number as an entry in the other list, we do
    // not compare its base number.
    let others = unlinked.without(&same_number);
    let same_base_number = others.pairs_that_fit(|entry| &entry.parts.base, may_share_base_number);
    let mut by_base_number = only_single_fits(&same_base_number);
    by_base_number.retain(|pair| !has_repeated_entry(pair));
    links.extend(by_base_number);
    links
}

// Returns the indexes of the entries whose road name and full road number are
// in the same list twice. A person has to pair these entries.
fn repeated_entries(entries: &[Indexed<'_>]) -> HashSet<usize> {
    let by_number = group_by(entries, |entry| entry.number);
    let is_repeated = |(index, entry): &Indexed<'_>| {
        let mut same_number = by_number.get(entry.number).into_iter().flatten();
        same_number.any(|(other, twin)| index != other && have_same_full_number(entry, twin))
    };
    let repeated = entries.iter().filter(|entry| is_repeated(entry));
    repeated.map(|(index, _)| *index).collect()
}

impl<'a> Unlinked<'a> {
    // Looks for pairs only among the entries with the same `number`. If we
    // compared every entry with every other entry, a large layout would take
    // too long.
    fn pairs_that_fit(
        &self,
        number: fn(&LinkEntry<'a>) -> &'a str,
        fit: fn(&LinkEntry<'_>, &LinkEntry<'_>) -> bool,
    ) -> Vec<Pair<'a>> {
        let dcc_by_number = group_by(&self.dcc, number);
        let pairs = self.equipment.iter().flat_map(|&equipment| {
            let same_number = dcc_by_number
                .get(number(&equipment.1))
                .into_iter()
                .flatten();
            let dcc = same_number.filter(move |dcc| fit(&equipment.1, &dcc.1));
            dcc.map(move |&dcc| Pair { equipment, dcc })
        });
        pairs.collect()
    }

    fn without(&self, pairs: &[Pair<'_>]) -> Self {
        let equipment: HashSet<_> = pairs.iter().map(|pair| pair.equipment.0).collect();
        let dcc: HashSet<_> = pairs.iter().map(|pair| pair.dcc.0).collect();
        let mut others = Self {
            equipment: self.equipment.clone(),
            dcc: self.dcc.clone(),
        };
        others
            .equipment
            .retain(|(index, _)| !equipment.contains(index));
        others.dcc.retain(|(index, _)| !dcc.contains(index));
        others
    }
}

// Groups the entries that have the same `number`.
fn group_by<'a: 'b, 'b>(
    entries: impl IntoIterator<Item = &'b Indexed<'a>>,
    number: fn(&LinkEntry<'a>) -> &'a str,
) -> HashMap<&'a str, Vec<Indexed<'a>>> {
    let mut groups = HashMap::<_, Vec<_>>::new();

    for entry in entries {
        groups.entry(number(&entry.1)).or_default().push(*entry);
    }

    groups
}

// Returns true if an entry outside the pair has the same road name and base
// number as either entry of the pair.
fn has_another_with_base_number(
    by_base_number: &HashMap<&str, Vec<Indexed<'_>>>,
    pair: &Pair<'_>,
) -> bool {
    let fits_pair = |entry: &LinkEntry<'_>| {
        have_same_base_number(entry, &pair.equipment.1) || have_same_base_number(entry, &pair.dcc.1)
    };
    let numbers = HashSet::from([&pair.equipment.1.parts.base, &pair.dcc.1.parts.base]);
    let entries = numbers
        .iter()
        .filter_map(|number| by_base_number.get(number.as_str()))
        .flatten();
    // The count includes both entries of the pair.
    entries.filter(|(_, entry)| fits_pair(entry)).count() > 2
}

// Returns the pairs in which neither entry fits any other entry.
fn only_single_fits<'a>(pairs: &[Pair<'a>]) -> Vec<Pair<'a>> {
    let mut equipment_fits = HashMap::new();
    let mut dcc_fits = HashMap::new();

    for pair in pairs {
        *equipment_fits.entry(pair.equipment.0).or_insert(0) += 1;
        *dcc_fits.entry(pair.dcc.0).or_insert(0) += 1;
    }

    let pairs = pairs.iter().copied();
    pairs
        .filter(|pair| equipment_fits.get(&pair.equipment.0) == Some(&1))
        .filter(|pair| dcc_fits.get(&pair.dcc.0) == Some(&1))
        .collect()
}

fn have_same_full_number(one: &LinkEntry<'_>, other: &LinkEntry<'_>) -> bool {
    one.number == other.number && is_same_railroad(one.road, other.road)
}

fn have_same_base_number(one: &LinkEntry<'_>, other: &LinkEntry<'_>) -> bool {
    one.parts.base == other.parts.base && is_same_railroad(one.road, other.road)
}

fn may_share_base_number(one: &LinkEntry<'_>, other: &LinkEntry<'_>) -> bool {
    base_numbers_fit(one, other) && is_same_railroad(one.road, other.road)
}

// The entry `2650` can be the same locomotive as `2650-0042`. The entries
// `2650-0042` and `2650-0043` are different locomotives.
pub(crate) fn base_numbers_fit(one: &LinkEntry<'_>, other: &LinkEntry<'_>) -> bool {
    one.parts.base == other.parts.base
        && !(has_code_or_copy_number(one) && has_code_or_copy_number(other))
}

fn has_code_or_copy_number(entry: &LinkEntry<'_>) -> bool {
    entry.parts.code.is_some() || entry.parts.copy_number.is_some()
}
