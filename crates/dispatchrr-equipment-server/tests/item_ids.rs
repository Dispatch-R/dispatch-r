//! These tests look for the items of a made-up layout that have no ID yet. The
//! rules are in section 5 of `docs/architecture/0001-architecture-outline.md`
//! and in section 8 of `docs/architecture/0005-inventory.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;

use dispatchrr_core::{PermanentId, PermanentIdMaker};
use dispatchrr_equipment::{ItemKeys, RecordKeys, RecordType};
use dispatchrr_equipment_server::{
    ItemDifferences, ItemIds, ItemKey, add_keys, all_keys, compare_items as compare_keys,
};

type TestResult = Result<(), Box<dyn Error>>;

const IDS: [&str; 2] = ["3m2vhd6pcfs2a", "3m2vhd6pcfs2b"];

fn car(key: &str) -> ItemKeys {
    ItemKeys::Car(RecordKeys::Equipment(key.to_owned()))
}

fn dcc(key: &str) -> ItemKeys {
    ItemKeys::Locomotive(RecordKeys::Dcc(key.to_owned()))
}

fn linked(equipment: &str, dcc: &str) -> ItemKeys {
    let (equipment, dcc) = (equipment.to_owned(), dcc.to_owned());
    ItemKeys::Locomotive(RecordKeys::EquipmentAndDcc { equipment, dcc })
}

fn key(record_type: RecordType, key: &str) -> ItemKey {
    (record_type, key.to_owned())
}

fn compare_items<'a>(
    items: impl Iterator<Item = &'a ItemKeys>,
    ids: &ItemIds,
    gone: &BTreeSet<PermanentId>,
    dcc_was_read: bool,
) -> ItemDifferences {
    compare_keys(items.map(all_keys), ids, gone, dcc_was_read)
}

fn known(keys: &[ItemKey]) -> Result<ItemIds, Box<dyn Error>> {
    let keys = keys.iter().zip(IDS);
    let keys = keys.map(|(key, id)| Ok((key.clone(), id.parse()?)));
    keys.collect()
}

fn first_two() -> Result<[PermanentId; 2], Box<dyn Error>> {
    Ok([IDS[0].parse()?, IDS[1].parse()?])
}

#[test]
fn every_item_is_new_the_first_time() {
    let items = [car("PHW1"), linked("PHW10", "Old 10"), dcc("Old 13")];
    let expected = ItemDifferences {
        new: vec![
            vec![key(RecordType::Car, "PHW1")],
            vec![
                key(RecordType::Locomotive, "PHW10"),
                key(RecordType::Dcc, "Old 10"),
            ],
            vec![key(RecordType::Dcc, "Old 13")],
        ],
        ..ItemDifferences::default()
    };
    assert_eq!(
        compare_items(items.iter(), &ItemIds::new(), &BTreeSet::new(), true),
        expected
    );
}

#[test]
fn an_item_with_an_id_is_not_new() -> TestResult {
    let ids = known(&[key(RecordType::Car, "PHW1")])?;
    let found = compare_items(
        [car("PHW1"), car("PHW2")].iter(),
        &ids,
        &BTreeSet::new(),
        true,
    );
    let expected = ItemDifferences {
        ids,
        new: vec![vec![key(RecordType::Car, "PHW2")]],
        ..ItemDifferences::default()
    };
    assert_eq!(found, expected);
    Ok(())
}

// A place, a car, and a DCC record can all have the key `10`.
#[test]
fn a_place_never_shares_its_id_with_a_car() -> TestResult {
    let [place, car] = first_two()?;
    let place_key = key(RecordType::Place, "10");
    let car_key = key(RecordType::Car, "10");
    let ids = known(&[place_key.clone(), car_key.clone()])?;
    let compare = |keys: &[&ItemKey]| {
        let keys = keys.iter().map(|key| vec![(*key).clone()]);
        compare_keys(keys, &ids, &BTreeSet::new(), true)
    };

    let same = ItemDifferences {
        ids: ids.clone(),
        ..ItemDifferences::default()
    };
    assert_eq!(compare(&[&place_key, &car_key]), same);
    assert_eq!(compare(&[&car_key]).gone, [place]);
    assert_eq!(compare(&[&place_key]).gone, [car]);
    Ok(())
}

// The car PHW 1 is gone, and 20 new cars appear. One of them may be PHW 1 under
// a new number. The test checks that no new car has to wait for a person.
#[test]
fn every_new_car_is_new_when_another_car_goes_away() -> TestResult {
    let ids = known(&[key(RecordType::Car, "PHW1")])?;
    let [gone, _] = first_two()?;
    let numbers = 2..22;
    let items: Vec<_> = numbers.clone().map(|n| car(&format!("PHW{n}"))).collect();
    let found = compare_items(items.iter(), &ids, &BTreeSet::new(), true);
    let keys = numbers.map(|n| vec![key(RecordType::Car, &format!("PHW{n}"))]);
    let expected = ItemDifferences {
        ids,
        new: keys.collect(),
        gone: vec![gone],
        ..ItemDifferences::default()
    };
    assert_eq!(found, expected);
    Ok(())
}

// A locomotive with two records is one item. It keeps its ID while one of the
// records is on the layout.
#[test]
fn a_locomotive_keeps_its_id_while_it_has_one_record() -> TestResult {
    let [id, _] = first_two()?;
    let equipment = key(RecordType::Locomotive, "PHW10");
    let dcc_record = key(RecordType::Dcc, "Old 10");
    let both = ItemIds::from([(equipment.clone(), id), (dcc_record.clone(), id)]);
    let only_dcc = ItemIds::from([(dcc_record, id)]);

    for (before, item, after) in [
        // The locomotive gets an equipment record.
        (only_dcc.clone(), linked("PHW10", "Old 10"), both.clone()),
        // The locomotive gets a DCC record.
        (
            ItemIds::from([(equipment, id)]),
            linked("PHW10", "Old 10"),
            both.clone(),
        ),
        // The locomotive loses its equipment record.
        (both, dcc("Old 10"), only_dcc),
    ] {
        let found = compare_items([item].iter(), &before, &BTreeSet::new(), true);
        let expected = ItemDifferences {
            ids: after,
            ..ItemDifferences::default()
        };
        assert_eq!(found, expected);
    }

    Ok(())
}

// PHW 10 has two records. A person changes the number in one of the records to
// 11. No link connects the two records anymore. PHW 10 still has the other
// record and keeps its ID. PHW 11 is new.
#[test]
fn a_locomotive_that_loses_a_record_keeps_its_id_beside_a_new_one() -> TestResult {
    let [id, _] = first_two()?;
    let equipment = key(RecordType::Locomotive, "PHW10");
    let dcc_record = key(RecordType::Dcc, "Old 10");
    let ids = ItemIds::from([(equipment.clone(), id), (dcc_record.clone(), id)]);
    let only_equipment = ItemIds::from([(equipment, id)]);
    let only_dcc = ItemIds::from([(dcc_record, id)]);
    let engine = |key: &str| ItemKeys::Locomotive(RecordKeys::Equipment(key.to_owned()));
    let new_equipment = vec![vec![key(RecordType::Locomotive, "PHW11")]];
    let new_dcc = vec![vec![key(RecordType::Dcc, "Old 11")]];

    for (items, dcc_was_read, left, new) in [
        (
            vec![engine("PHW11"), dcc("Old 10")],
            true,
            &only_dcc,
            &new_equipment,
        ),
        (vec![engine("PHW11")], false, &only_dcc, &new_equipment),
        (
            vec![engine("PHW10"), dcc("Old 11")],
            true,
            &only_equipment,
            &new_dcc,
        ),
    ] {
        let found = compare_items(items.iter(), &ids, &BTreeSet::new(), dcc_was_read);
        let expected = ItemDifferences {
            ids: left.clone(),
            new: new.clone(),
            ..ItemDifferences::default()
        };
        assert_eq!(found, expected);
    }

    Ok(())
}

#[test]
fn no_two_items_have_the_same_id() -> TestResult {
    let [id, other_id] = first_two()?;
    let equipment = key(RecordType::Locomotive, "PHW10");
    let dcc_record = key(RecordType::Dcc, "Old 10");
    let both = ItemIds::from([(equipment.clone(), id), (dcc_record.clone(), id)]);

    // The DCC record now belongs to PHW 11. PHW 10 has another DCC record or
    // none. If PHW 10 is sold later, its ID is gone.
    let engine = ItemKeys::Locomotive(RecordKeys::Equipment("PHW10".to_owned()));
    let new = vec![key(RecordType::Locomotive, "PHW11"), dcc_record.clone()];

    for phw_10 in [linked("PHW10", "Old 11"), engine] {
        let phw_11 = linked("PHW11", "Old 10");
        let items = [phw_11.clone(), phw_10];
        let mut found = compare_items(items.iter(), &both, &BTreeSet::new(), true);
        assert_eq!(found.new, vec![new.clone()]);
        assert_eq!(found.ids.get(&equipment), Some(&id));
        add_keys(&mut found.ids, new.clone(), other_id);
        assert!(new.iter().all(|key| found.ids.get(key) == Some(&other_id)));
        let sold = compare_items([phw_11].iter(), &found.ids, &BTreeSet::new(), true);
        assert_eq!(sold.gone, [id]);
    }

    // The locomotive and its DCC record are no longer linked.
    let items = [linked("PHW10", "Old 11"), dcc("Old 10")];
    let found = compare_items(items.iter(), &both, &BTreeSet::new(), true);
    assert_eq!(found.new, [vec![dcc_record.clone()]]);
    let left = ItemIds::from([
        (equipment.clone(), id),
        (key(RecordType::Dcc, "Old 11"), id),
    ]);
    assert_eq!(found.ids, left);

    // If both records already have an ID, both of them keep it.
    let two = ItemIds::from([(equipment, id), (dcc_record, other_id)]);
    let found = compare_items(
        [linked("PHW10", "Old 10")].iter(),
        &two,
        &BTreeSet::new(),
        true,
    );
    let expected = ItemDifferences {
        ids: two,
        ..ItemDifferences::default()
    };
    assert_eq!(found, expected);
    Ok(())
}

// The locomotive gets the number 11. Later, another locomotive gets the number
// 10.
#[test]
fn an_old_key_does_not_keep_the_id() -> TestResult {
    let [id, _] = first_two()?;
    let new = linked("PHW11", "Old 10");
    let ids = ItemIds::from([
        (key(RecordType::Locomotive, "PHW10"), id),
        (key(RecordType::Dcc, "Old 10"), id),
    ]);
    let renumbered = compare_items([new.clone()].iter(), &ids, &BTreeSet::new(), true);
    let other = ItemKeys::Locomotive(RecordKeys::Equipment("PHW10".to_owned()));
    let found = compare_items([other, new].iter(), &renumbered.ids, &BTreeSet::new(), true);
    let expected = ItemDifferences {
        ids: renumbered.ids,
        new: vec![vec![key(RecordType::Locomotive, "PHW10")]],
        ..ItemDifferences::default()
    };
    assert_eq!(found, expected);
    Ok(())
}

// The server started, and the file with the DCC records cannot be read yet.
#[test]
fn an_item_is_not_gone_if_its_record_was_not_read() -> TestResult {
    let ids = known(&[key(RecordType::Dcc, "Old 13"), key(RecordType::Car, "PHW1")])?;
    let [_, car_id] = first_two()?;
    let found = compare_items([car("PHW2")].iter(), &ids, &BTreeSet::from([car_id]), false);
    let expected = ItemDifferences {
        ids: ids.clone(),
        new: vec![vec![key(RecordType::Car, "PHW2")]],
        ..ItemDifferences::default()
    };
    assert_eq!(found, expected);

    // The missing car is still found.
    let found = compare_items([].iter(), &ids, &BTreeSet::new(), false);
    assert_eq!(found.gone, [car_id]);
    Ok(())
}

// PHW 1 was sold. A person buys PHW 2 later.
#[test]
fn a_car_that_appears_later_is_not_the_car_that_is_gone() -> TestResult {
    let ids = known(&[key(RecordType::Car, "PHW1"), key(RecordType::Car, "PHW3")])?;
    let sold = compare_items([car("PHW3")].iter(), &ids, &BTreeSet::new(), true);
    let [first, _] = first_two()?;
    assert_eq!(sold.gone, [first]);

    let gone = BTreeSet::from([first]);
    let bought = compare_items([car("PHW3"), car("PHW2")].iter(), &ids, &gone, true);
    let expected = ItemDifferences {
        ids: ids.clone(),
        new: vec![vec![key(RecordType::Car, "PHW2")]],
        ..ItemDifferences::default()
    };
    assert_eq!(bought, expected);

    let back = compare_items([car("PHW3"), car("PHW1")].iter(), &ids, &gone, true);
    assert_eq!(back.back, [first]);
    assert_eq!(back.new, Vec::<Vec<_>>::new());
    Ok(())
}

// Lists every layout that has at most two equipment records and at most two DCC
// records.
fn small_layouts() -> Vec<Vec<ItemKeys>> {
    let engines = |name: &str| {
        let equipment = ItemKeys::Locomotive(RecordKeys::Equipment(name.to_owned()));
        let linked = [linked(name, "Old 10"), linked(name, "Old 11")];
        [vec![], vec![equipment]]
            .into_iter()
            .chain(linked.map(|item| vec![item]))
    };
    let mut layouts = vec![vec![]];

    for choices in [
        engines("PHW10").collect(),
        engines("PHW11").collect(),
        vec![vec![], vec![dcc("Old 10")]],
        vec![vec![], vec![dcc("Old 11")]],
    ] {
        let longer = |layout: &Vec<_>| -> Vec<_> {
            let add = |choice: &Vec<_>| [layout.clone(), choice.clone()].concat();
            choices.iter().map(add).collect()
        };
        layouts = layouts.iter().flat_map(longer).collect();
    }

    // A DCC record belongs to only one item.
    layouts.retain(|layout| {
        let keys: Vec<_> = layout.iter().flat_map(keys_of).collect();
        keys.iter().collect::<BTreeSet<_>>().len() == keys.len()
    });
    layouts
}

fn keys_of(item: &ItemKeys) -> Vec<ItemKey> {
    let (ItemKeys::Car(keys) | ItemKeys::Locomotive(keys)) = item;
    let equipment = |name: &str| key(RecordType::Locomotive, name);

    match keys {
        RecordKeys::Equipment(name) => vec![equipment(name)],
        RecordKeys::Dcc(name) => vec![key(RecordType::Dcc, name)],
        RecordKeys::EquipmentAndDcc {
            equipment: name,
            dcc,
        } => vec![equipment(name), key(RecordType::Dcc, dcc)],
    }
}

// The saved IDs, and the IDs of the items that are gone.
type Saved = (ItemIds, BTreeSet<PermanentId>);

// Compares a layout with the saved IDs, gives IDs to the new items, and checks
// these rules:
//
// - No key of an item leads to the ID of another item.
// - An equipment record that stays on the layout keeps its ID.
// - Every ID without a record on the layout is gone.
// - The order of the items makes no difference.
fn read_and_check(
    layout: &[ItemKeys],
    (before, gone): &Saved,
    maker: &mut PermanentIdMaker,
) -> Result<Saved, Box<dyn Error>> {
    let found = compare_items(layout.iter(), before, gone, true);
    let reversed = compare_items(layout.iter().rev(), before, gone, true);
    assert_eq!(reversed.ids, found.ids, "{layout:?} {before:?}");
    let mut ids = found.ids;

    for keys in found.new {
        add_keys(&mut ids, keys, maker.make(1)?);
    }

    let mut gone = gone.clone();
    gone.extend(found.gone);
    gone.retain(|id| !found.back.contains(id));
    let mut item_of = BTreeMap::new();

    for (item, key) in layout
        .iter()
        .flat_map(|item| keys_of(item).into_iter().map(move |key| (item, key)))
    {
        let Some(id) = ids.get(&key) else {
            continue;
        };
        let other = item_of.insert(*id, item);
        assert!(
            other.is_none_or(|other| other == item),
            "{layout:?} {before:?}"
        );

        if key.0 == RecordType::Locomotive {
            assert!(
                before.get(&key).is_none_or(|old| old == id),
                "{layout:?} {before:?}"
            );
        }
    }

    let mut absent = ids.values().filter(|id| !item_of.contains_key(*id));
    assert!(absent.all(|id| gone.contains(id)), "{layout:?} {before:?}");
    Ok((ids, gone))
}

// The test reads three small layouts after each other, in every possible order.
#[test]
fn every_series_of_reads_keeps_the_ids_apart() -> TestResult {
    let layouts = small_layouts();
    let mut maker = PermanentIdMaker::new(1);
    let mut series = vec![Saved::default()];

    for _ in 0..3 {
        let pairs = series
            .iter()
            .flat_map(|saved| layouts.iter().map(move |layout| (saved, layout)));
        series = pairs
            .map(|(saved, layout)| read_and_check(layout, saved, &mut maker))
            .collect::<Result<_, _>>()?;
    }

    assert_eq!(series.len(), layouts.len().pow(3));
    Ok(())
}
