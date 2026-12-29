//! Writes the changes of a request as JSON. The format is in section 2 of
//! `docs/architecture/0012-the-public-interface.md`.

use serde_json::{Value, json};

pub fn add(record: &str, now: &Value) -> Value {
    json!({ "type": "equipment/add_car", "record": record, "now": now })
}

pub fn change(record: &str, was: &Value, now: &Value) -> Value {
    json!({ "type": "equipment/change_item", "record": record, "was": was, "now": now })
}
