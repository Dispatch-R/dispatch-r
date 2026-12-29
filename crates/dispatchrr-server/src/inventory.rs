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
    CarChange, CarLimits, CopyForm, LabelCodes, LayoutSettings, RecordType,
};
use dispatchrr_equipment_server::{
    ChangesResult, InventoryRecords, ItemDifferences, ItemIds, ItemKey, add_keys, apply_changes,
    compare_items, item_key,
};
use dispatchrr_inventory::{ItemList, UnreadablePart};
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, RequestState, WaitingChange};
use dispatchrr_server_shell::database_copier::{Problem, new_id};
use dispatchrr_server_shell::prepared_answer::AnswerSource;
use dispatchrr_server_shell::shared_database::{OpenDatabase, SharedDatabase};
use serde_json::{Value, json};
use time::UtcDateTime;

use crate::car_requests::{
    Answer, CarRequest, Refusal, answer_to_problems, has_new_code, saved_changes,
};

// The home program gives each car, locomotive, and DCC record a key. The
// database saves this key as a fact about the item. This list has the name of
// the fact for each type of record. If you change a name, Dispatch-R no longer
// finds the IDs in the databases that people already have.
const KEY_NAMES: [(RecordType, &str); 3] = [
    (RecordType::Car, "equipment/car_key"),
    (RecordType::Locomotive, "equipment/locomotive_key"),
    (RecordType::Dcc, "equipment/dcc_key"),
];

// The value is `true` for an item that is gone from the layout's files.
//
// TODO: Put the item in the trash, with its last values from the files. A
// person can then restore the item.
const GONE: &str = "equipment/is_gone";

/// Keeps the list of the cars and locomotives on the open layout, and changes
/// the cars for a person.
#[derive(Debug)]
pub struct Inventory {
    settings: Option<LayoutSettings>,
    limits: Box<dyn CarLimits>,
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

// Holds the records that the server read from the layout's files the last time.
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
    ids: ItemIds,
    gone: BTreeSet<PermanentId>,
    changes: Vec<CarChange>,
}

impl Inventory {
    /// Makes an empty inventory. If nobody has confirmed the layout's settings
    /// yet, pass `None`. The browser gets the list from `list`.
    pub fn new(
        settings: Option<LayoutSettings>,
        limits: Box<dyn CarLimits>,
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
                "cannot read the saved cars or give IDs to new ones: {error}"
            ));
        }

        problems.extend(self.show(&state));
        problems
    }

    /// Carries out a request to add cars or to change cars. `request` is the
    /// JSON as the sender sent it. The list has the new values at once.
    //
    // TODO: Before any address calls this function, check the sender's
    // permission for each change. The function does not check it. A request
    // from the computer that runs the server needs the check too.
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
        let Some(records) = state.files.records.clone() else {
            return Ok(Answer::Refused(Refusal::LayoutNotOpen));
        };

        state.saved = database.read(Saved::read)?;
        let ids = state.ids_for_every_item(&records, settings)?;
        let limits = self.limits.as_ref();
        let has_dcc_records = records.dcc.is_some();
        let changes = &state.saved.changes;
        let before = records.with_saved_changes(changes, &ids, settings, limits);

        let after = match apply_changes(&before.items, settings, limits, &request.changes) {
            ChangesResult::Changed(after) => after,
            ChangesResult::Unchanged => return Ok(Answer::Done),
            ChangesResult::Problems(problems) => {
                let saved: BTreeSet<_> = state.saved.ids.values().collect();
                let temporary = ids.into_iter().filter(|(_, id)| !saved.contains(id));
                return Ok(answer_to_problems(problems, temporary));
            }
        };

        // Some label codes are only in the DCC records.
        if !has_dcc_records && has_new_code(&before.items, &after) {
            return Ok(Answer::Refused(Refusal::CodesNotRead));
        }

        let changes = saved_changes(&before.items, &after, &request.changes)?;

        // One change can take back another change in the same request.
        if changes.is_empty() {
            return Ok(Answer::Done);
        }

        database.save_changes(request.stamp, sender, changes)?;

        // The changes are on disk, even if the database cannot be read now.
        match database.read(Saved::read) {
            Ok(saved) => state.saved = saved,
            Err(error) => tracing::error!("cannot read the saved cars: {error}"),
        }

        let after = after.into_iter().map(|(id, item)| (id, item.values));
        Ok(Answer::Saved(after.collect()))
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

    // Replaces the list that the browser gets. Returns a message for each
    // problem.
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
            format!("a saved change of the car {id} is not shown. The layout's files may no longer have the car.")
        }).collect();
        let list = ItemList {
            items: records.map(|records: InventoryRecords| records.items(self.settings())),
            unreadable: state.files.unreadable.clone(),
        };

        if let Err(error) = self.list.replace(&list) {
            problems.push(format!(
                "cannot make the list of cars and locomotives: {error}"
            ));
        }

        problems
    }
}

impl State {
    // Reads the database, and gives an ID to each new item.
    fn update(
        &mut self,
        records: &InventoryRecords,
        settings: &LayoutSettings,
        database: &OpenDatabase,
    ) -> Result<(), Problem> {
        self.saved = database.read(Saved::read)?;

        // A locomotive or a car can have a DCC record that could not be read.
        // Its ID is not gone, and the locomotive or the car is not new.
        if records.dcc.is_none() {
            return Ok(());
        }

        let found = self.saved.compare(records, settings);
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

    // No two items may have the same label code. The check for this rule finds
    // each item by its ID. An item without a saved ID gets a temporary ID here.
    // The check then finds the item too.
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
    fn compare(&self, records: &InventoryRecords, settings: &LayoutSettings) -> ItemDifferences {
        let items = records.clone().items(Some(settings));
        // The roster can have two entries with the same name. The server cannot
        // tell them apart. Only the first entry counts here. If both counted,
        // each read would give the second entry a new ID.
        let mut found = BTreeSet::new();
        let keys = items.iter().map(|item| &item.keys);
        let keys = keys.filter(|keys| found.insert(item_key(keys)));
        compare_items(keys, &self.ids, &self.gone, records.dcc.is_some())
    }

    fn read(database: &LayoutDatabase) -> Result<Self, Problem> {
        let mut ids = ItemIds::new();

        for (record_type, name) in KEY_NAMES {
            for (id, key) in database.facts_named(name)? {
                let key = serde_json::from_value(key)?;
                // TODO: Each install can give the same item another ID. Keep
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
            ids,
            gone,
            changes: changes.map(car_change).collect::<Result<_, _>>()?,
        })
    }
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
