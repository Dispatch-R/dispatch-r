//! Keeps the list of cars and locomotives that the browser gets. The list has
//! the values from the layout's files, and the saved changes on top of them.
//! See section 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for
//! the rules.
//!
//! [`Inventory::carry_out`] adds a car or changes a car for a person.
//!
//! The server starts to show the list before it opens the layout's database. At
//! that time, the list has only the values from the files.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dispatchrr_core::{PermanentId, PermanentIdMaker};
use dispatchrr_equipment::{
    CarChange, CarLimits, CopyForm, InventoryItem, LabelCodes, LayoutSettings, PlaceLookup,
    RecordType, SavedCodes,
};
use dispatchrr_equipment_server::{
    ChangesResult, InventoryRecords, ItemDifferences, ItemIds, ItemKey, LayoutPlaces, add_keys,
    all_keys, apply_changes, compare_items, item_key,
};
use dispatchrr_inventory::{ItemList, ListedPlace, UnreadablePart};
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, RequestState, WaitingChange};
use dispatchrr_server_shell::database_copier::{Problem, new_id};
use dispatchrr_server_shell::open_layout::DatabaseFolders;
use dispatchrr_server_shell::prepared_answer::AnswerSource;
use dispatchrr_server_shell::shared_database::{OpenDatabase, SharedDatabase};
use serde_json::{Map, Value, json};
use time::UtcDateTime;

use crate::car_requests::{
    Answer, CarRequest, Refusal, answer_to_problems, changes_with_new_codes, saved_changes,
};

// The home program gives each place, car, locomotive, and DCC record a key. The
// database saves this key as a fact about the item. This list has the name of
// the fact for each type of record. If you change a name, Dispatch-R no longer
// finds the IDs in the databases that people already have.
const KEY_NAMES: [(RecordType, &str); 4] = [
    (RecordType::Place, "equipment/place_key"),
    (RecordType::Car, "equipment/car_key"),
    (RecordType::Locomotive, "equipment/locomotive_key"),
    (RecordType::Dcc, "equipment/dcc_key"),
];

// The value is `true` for a place or an item that is gone from the layout's
// files.
//
// TODO: Put the place or the item in the trash, with its last values from the
// files. A person can then restore it.
const GONE: &str = "equipment/is_gone";

/// Keeps the list of the cars, locomotives, and places on the open layout, and
/// changes the cars for a person.
#[derive(Debug)]
pub struct Inventory {
    settings: Option<LayoutSettings>,
    limits: Box<dyn CarLimits>,
    folders: DatabaseFolders,
    database: SharedDatabase,
    list: AnswerSource,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    id_maker: PermanentIdMaker,
    files: Files,
    saved: Saved,
}

#[derive(Debug, Default)]
struct Files {
    records: Option<InventoryRecords>,
    unreadable: Vec<UnreadablePart>,
}

// Dispatch-R last read these values from the database. If the database is
// closed because a drive is not connected, the list still shows them.
//
// TODO: Show the age of these values while the database is closed. See section
// 7 of `docs/architecture/0007-saving-changes-to-a-layout.md`.
#[derive(Debug, Default)]
struct Saved {
    layout: Option<PermanentId>,
    ids: ItemIds,
    gone: BTreeSet<PermanentId>,
    changes: Vec<CarChange>,
}

impl Inventory {
    /// Makes an empty inventory. `settings` is `None` until a person confirms
    /// the layout's settings.
    pub fn new(
        settings: Option<LayoutSettings>,
        limits: Box<dyn CarLimits>,
        folders: DatabaseFolders,
        database: SharedDatabase,
        list: AnswerSource,
        id_maker: PermanentIdMaker,
    ) -> Self {
        let state = State {
            id_maker,
            files: Files::default(),
            saved: Saved::default(),
        };
        Self {
            settings,
            limits,
            folders,
            database,
            list,
            state: Mutex::new(state),
        }
    }

    /// Returns the settings of the layout. Returns `None` if nobody has
    /// confirmed them yet.
    pub fn settings(&self) -> Option<&LayoutSettings> {
        self.settings.as_ref()
    }

    /// Replaces the list after each read of the layout's files. `records` is
    /// `None` until the places, cars, and locomotives are read. Returns a
    /// message for each problem.
    pub fn replace(
        &self,
        records: Option<InventoryRecords>,
        unreadable: Vec<UnreadablePart>,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        let mut state = self.lock();
        state.files = Files {
            records,
            unreadable,
        };

        if let Some(Err(error)) = self.update(&mut state) {
            problems.push(format!(
                "cannot read the saved cars or give IDs to new cars and places: {error}"
            ));
        }

        problems.extend(self.show(&state));
        problems
    }

    /// Carries out a request to add cars or to change cars. `request` is the
    /// JSON as the sender sent it. The list has the new values at once.
    //
    // TODO: Once people can sign in, check the sender's permission for each
    // change. A request from the computer that runs the server needs the check
    // too.
    pub fn carry_out(&self, request: &Value, sender: RequestSender) -> Answer {
        let request = match CarRequest::read(request) {
            Ok(request) => request,
            Err(answer) => return answer,
        };

        // Another request or a read of the files waits here until this request
        // is saved. Otherwise, a label code could end up on two cars.
        let mut state = self.lock();
        let answer = self
            .database
            .with(|database| self.answer(&mut state, database, &request, sender));

        let answer = match answer {
            None => Answer::Refused(Refusal::LayoutNotOpen),
            Some(Ok(answer)) => answer,
            Some(Err(error)) => {
                tracing::error!("cannot save a change: {error}");
                Answer::NotSaved
            }
        };

        if matches!(answer, Answer::Saved(_)) {
            for problem in self.show(&state) {
                tracing::warn!("{problem}");
            }
        }

        answer
    }

    fn answer(
        &self,
        state: &mut State,
        database: &OpenDatabase,
        request: &CarRequest,
        sender: RequestSender,
    ) -> Result<Answer, Problem> {
        if request.layout != database.layout_id() {
            return Ok(Answer::Refused(Refusal::OtherLayout));
        }

        match database.read(|database| database.state_of(&request.stamp, sender))? {
            RequestState::New => {}
            RequestState::Repeat => return Ok(Answer::Done),
            RequestState::IdTaken => return Ok(Answer::Refused(Refusal::RequestIdInUse)),
        }

        let Some(settings) = self.settings() else {
            return Ok(Answer::Refused(Refusal::NoSettings));
        };
        // TODO: Let people change the cars that the database has, even if the
        // layout's drive is missing after a restart. See section 7 of
        // `docs/architecture/0007-saving-changes-to-a-layout.md`.
        let Some(records) = state.files.records.clone() else {
            return Ok(Answer::Refused(Refusal::LayoutNotOpen));
        };

        state.saved = Saved::of(database)?;
        let ids = state.ids_for_every_item(&records, settings)?;
        let limits = self.limits.as_ref();
        let has_dcc_records = records.dcc.is_some();
        let changes = &state.saved.changes;
        let before = records.with_saved_changes(changes, &ids, settings, limits);

        let places = LayoutPlaces::new(&before.records.places, &ids, settings);
        let applied = apply_changes(&before.items, &places, limits, &request.changes);

        let after = match applied {
            ChangesResult::Changed(after) => after,
            ChangesResult::Unchanged => return Ok(Answer::Done),
            ChangesResult::Problems(problems) => {
                let saved: BTreeSet<_> = state.saved.ids.values().collect();
                let temporary = ids.into_iter().filter(|(_, id)| !saved.contains(id));
                return Ok(answer_to_problems(problems, temporary));
            }
        };

        // Some label codes are only in the DCC records.
        let new_codes = changes_with_new_codes(&before.items, &after, &request.changes);

        if !has_dcc_records && !new_codes.is_empty() {
            return Ok(Answer::Refused(Refusal::CodesNotRead(new_codes)));
        }

        let changes = saved_changes(&before.items, &after, &request.changes)?;

        // One change can take back another change in the same request.
        if changes.is_empty() {
            return Ok(Answer::Done);
        }

        let saved_cars: BTreeSet<_> = changes.iter().map(|change| change.record).collect();
        database.save_changes(request.stamp, sender, changes)?;

        // The changes are on disk, even if the database cannot be read now.
        match Saved::of(database) {
            Ok(saved) => state.saved = saved,
            Err(error) => {
                tracing::error!("cannot read the saved cars: {error}");
                // The list must not offer the label code that was just saved.
                state.saved.layout = None;
            }
        }

        let after = after.into_iter().filter(|(id, _)| saved_cars.contains(id));
        let after = after.map(|(id, item)| (id, item.values));
        Ok(Answer::Saved(after.collect()))
    }

    fn items_with_ids(&self, records: InventoryRecords, saved: &Saved) -> Vec<InventoryItem> {
        let mut items = records.items(self.settings());
        let added = saved.added_cars();
        let mut used = BTreeSet::new();

        for item in &mut items {
            let key = item_key(&item.keys);
            let id = saved.ids.get(&key).copied();
            // If a car is only in the database, the key of the car is its ID.
            let id = id.or_else(|| key.1.parse().ok().filter(|id| added.contains(id)));
            // A repeated roster entry never gets the ID of the original entry.
            item.id = id.filter(|id| used.insert(*id));
        }

        items
    }

    fn listed_places(&self, records: &InventoryRecords, saved: &Saved) -> Vec<ListedPlace> {
        let lookup = PlaceLookup::new(&records.places);
        let settings = self.settings();
        let mut used = BTreeSet::new();
        let places = records.places.iter().map(|place| {
            let id = saved.ids.get(&(RecordType::Place, place.key.clone()));
            ListedPlace {
                // If two places have the same key, the second place gets no ID.
                id: id.copied().filter(|id| used.insert(*id)),
                key: place.key.clone(),
                name: place.name.clone(),
                inside: place.inside.clone(),
                role: settings.and_then(|settings| settings.role_of(&place.key, &lookup)),
            }
        });
        places.collect()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settings_or_defaults(&self) -> LayoutSettings {
        self.settings.clone().unwrap_or_else(|| LayoutSettings {
            label_codes: LabelCodes::Unused,
            copy_form: CopyForm::Plain,
            places: BTreeMap::new(),
        })
    }

    // Returns `None` if the database is closed or no file has been read.
    fn update(&self, state: &mut State) -> Option<Result<(), Problem>> {
        let records = state.files.records.clone()?;
        let settings = self.settings_or_defaults();
        self.database
            .with(|database| state.update(&records, &settings, database))
    }

    // Returns a message for each problem.
    fn show(&self, state: &State) -> Vec<String> {
        let saved = &state.saved;
        let settings = self.settings_or_defaults();
        let limits = self.limits.as_ref();
        let shown = state.files.records.clone().map(|records| {
            records.with_saved_changes(&saved.changes, &saved.ids, &settings, limits)
        });
        let (records, not_shown) = shown.map(|shown| (shown.records, shown.not_shown)).unzip();
        let not_shown = not_shown.into_iter().flatten();
        let mut problems: Vec<_> = not_shown.map(|id| {
            format!("a saved change of the car {id} is not shown. The layout's files may no longer have the car or its new place.")
        }).collect();
        let next_code = records
            .as_ref()
            .filter(|records| records.dcc.is_some() && self.has_every_change(saved))
            .and_then(|records| {
                let mut codes = saved.label_codes();
                // A saved code can hide a different code in the files.
                let in_files = state.files.records.clone()?.items(Some(&settings));
                let in_files = in_files.into_iter().filter_map(|item| item.label_code);
                codes.earlier.extend(in_files);
                records.next_label_code(&settings, &codes)
            });
        let places = records.as_ref().map(|it| self.listed_places(it, saved));
        let places = places.unwrap_or_default();
        let list = ItemList {
            items: records.map(|records| self.items_with_ids(records, saved)),
            unreadable: state.files.unreadable.clone(),
            layout: saved.layout,
            next_code,
            places,
        };

        if let Err(error) = self.list.replace(&list) {
            problems.push(format!(
                "cannot make the list of cars and locomotives: {error}"
            ));
        }

        problems
    }

    // Returns false if a saved change can have a label code that `saved` does
    // not have. While the database is closed, another install may use the
    // layout. A layout without a database has no saved changes.
    fn has_every_change(&self, saved: &Saved) -> bool {
        let is_open = self.database.with(|_| ()).is_some();
        (is_open && saved.layout.is_some()) || !self.folders.may_have_database()
    }
}

impl State {
    fn update(
        &mut self,
        records: &InventoryRecords,
        settings: &LayoutSettings,
        database: &OpenDatabase,
    ) -> Result<(), Problem> {
        self.saved = Saved::of(database)?;

        // A locomotive or a car can have a DCC record that could not be read.
        // Its ID is not gone, and the locomotive or the car is not new. A place
        // never has a DCC record. New places still get their IDs.
        let found = if records.dcc.is_some() {
            self.saved.compare(records, settings)
        } else {
            self.saved.compare_places(records)
        };

        let mut ids = found.ids;
        self.make_ids(&mut ids, found.new)?;
        let mut facts = changed_keys(&self.saved.ids, &ids);

        let gone = found.gone.into_iter().map(|id| (id, json!(true)));
        let back = found.back.into_iter().map(|id| (id, Value::Null));

        for (id, value) in gone.chain(back) {
            facts.entry(id).or_default().insert(GONE.to_owned(), value);
        }

        if !facts.is_empty() {
            database.save_facts(RequestSender::NewItems, facts)?;
        }

        self.saved.ids = ids;
        Ok(())
    }

    // To check that no two items have the same label code, every item needs an
    // ID. An item without a saved ID gets a temporary one here.
    fn ids_for_every_item(
        &mut self,
        records: &InventoryRecords,
        settings: &LayoutSettings,
    ) -> Result<ItemIds, Problem> {
        let found = self.saved.compare(records, settings);
        let mut ids = found.ids;
        self.make_ids(&mut ids, found.new)?;
        Ok(ids)
    }

    fn make_ids(&mut self, ids: &mut ItemIds, items: Vec<Vec<ItemKey>>) -> Result<(), Problem> {
        for keys in items {
            let id = new_id(&mut self.id_maker, UtcDateTime::now())?;
            add_keys(ids, keys, id);
        }

        Ok(())
    }
}

impl Saved {
    fn added_cars(&self) -> BTreeSet<PermanentId> {
        let added = self.changes.iter();
        added
            .filter(|change| matches!(change, CarChange::Add { .. }))
            .map(CarChange::record)
            .collect()
    }

    fn label_codes(&self) -> SavedCodes {
        let mut newest = BTreeMap::new();
        let mut earlier = BTreeSet::new();

        for change in &self.changes {
            let (was, now) = match change {
                CarChange::Add { now, .. } => (None, Some(now.label_code.clone())),
                CarChange::Change { was, now, .. } => (code_in(was), code_in(now)),
            };

            earlier.extend(was);

            if let Some(now) = now {
                earlier.extend(newest.insert(change.record(), now));
            }
        }

        SavedCodes {
            in_use: newest.into_values().collect(),
            earlier,
        }
    }

    fn of(database: &OpenDatabase) -> Result<Self, Problem> {
        Ok(Self {
            layout: Some(database.layout_id()),
            ..database.read(Self::read)?
        })
    }

    fn compare(&self, records: &InventoryRecords, settings: &LayoutSettings) -> ItemDifferences {
        let items = records.clone().items(Some(settings));
        let items = items.iter().map(|item| all_keys(&item.keys));
        let keys = without_repeats(place_keys(records).chain(items));
        compare_items(keys, &self.ids, &self.gone, records.dcc.is_some())
    }

    // Leaves the IDs of the cars, locomotives, and DCC records as they are.
    fn compare_places(&self, records: &InventoryRecords) -> ItemDifferences {
        let ids = self.ids.clone().into_iter();
        let (places, others): (ItemIds, ItemIds) =
            ids.partition(|(key, _)| key.0 == RecordType::Place);
        let keys = without_repeats(place_keys(records));
        let mut found = compare_items(keys, &places, &self.gone, true);
        found.ids.extend(others);
        found
    }

    fn read(database: &LayoutDatabase) -> Result<Self, Problem> {
        let mut ids = ItemIds::new();

        for (record_type, name) in KEY_NAMES {
            for (id, key) in database.facts_named(name)? {
                let key = serde_json::from_value(key)?;
                // TODO: Another install can give the same item another ID. Keep
                // the ID that reached the layout's folder first. See section 5
                // of record 0001. The database does not save which ID was
                // first. For now, the older ID stays.
                ids.entry((record_type, key)).or_insert(id);
            }
        }

        let gone = database.facts_named(GONE)?.into_keys().collect();
        let changes = database.waiting_changes()?;
        let changes = changes
            .into_iter()
            .filter(|waiting| waiting.change.type_name.starts_with("equipment/"));
        Ok(Self {
            layout: None,
            ids,
            gone,
            changes: changes.map(car_change).collect::<Result<_, _>>()?,
        })
    }
}

fn place_keys(records: &InventoryRecords) -> impl Iterator<Item = Vec<ItemKey>> {
    let places = records.places.iter();
    places.map(|place| vec![(RecordType::Place, place.key.clone())])
}

// The roster can have two entries with the same name. The server cannot tell
// them apart. Only the first entry counts here. If both counted, each read
// would give the second entry a new ID. In a damaged file, a key can also
// belong to two places.
fn without_repeats(
    items: impl Iterator<Item = Vec<ItemKey>>,
) -> impl Iterator<Item = Vec<ItemKey>> {
    let mut found = BTreeSet::new();
    items.filter(move |keys| keys.first().is_some_and(|key| found.insert(key.clone())))
}

fn code_in(fields: &Map<String, Value>) -> Option<String> {
    fields.get("label_code")?.as_str().map(str::to_owned)
}

fn car_change(waiting: WaitingChange) -> serde_json::Result<CarChange> {
    let change = waiting.change;
    let fields = [
        ("type", Some(json!(change.type_name))),
        ("record", Some(json!(change.record))),
        ("was", change.was),
        ("now", change.now),
    ];
    let fields = fields
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?)));
    serde_json::from_value(Value::Object(fields.collect()))
}

type Facts = BTreeMap<PermanentId, BTreeMap<String, Value>>;

// Returns the facts to save, so that the database has the keys in `new`.
fn changed_keys(old: &ItemIds, new: &ItemIds) -> Facts {
    let mut facts = Facts::new();
    let removed = old.iter().filter(|(key, id)| new.get(*key) != Some(id));
    let removed = removed.map(|((record_type, _), id)| (record_type, id, Value::Null));
    let added = new.iter().filter(|(key, id)| old.get(*key) != Some(id));
    let added = added.map(|((record_type, key), id)| (record_type, id, json!(key)));

    // An item can have a new key of the same type. The new key then replaces
    // the old key.
    for (record_type, id, value) in removed.chain(added) {
        if let Some((_, name)) = KEY_NAMES.iter().find(|(known, _)| known == record_type) {
            facts
                .entry(*id)
                .or_default()
                .insert((*name).to_owned(), value);
        }
    }

    facts
}
