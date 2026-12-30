//! Carries out a request that a browser or another program sent, and turns the
//! answer into JSON. Section 3 of
//! `docs/architecture/0012-the-public-interface.md` lists the answers.

use std::collections::{BTreeMap, BTreeSet};

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{ChangeProblem, RecordType};
use dispatchrr_equipment_server::ItemKey;
use dispatchrr_layout_data::RequestSender;
use http::StatusCode;
use serde_json::{Value, json};

use crate::car_requests::{Answer, Refusal};
use crate::inventory::Inventory;

/// Carries out a request that came from the home network. Returns the HTTP
/// status and the JSON of the answer.
//
// TODO: Once Dispatch-R has a sign-in, follow the rules in
// `docs/architecture/0011-sign-in.md` as they are written. This function then
// calls `dispatchrr_core::permission::check_permission` first.
pub fn answer_to(inventory: &Inventory, request: &Value) -> (StatusCode, Value) {
    status_and_body(inventory.carry_out(request, RequestSender::HomeNetwork))
}

fn status_and_body(answer: Answer) -> (StatusCode, Value) {
    match answer {
        // TODO: Add the field `waiting` to each record. It shows the values
        // that are not in the layout's files yet.
        Answer::Saved(records) => (
            StatusCode::OK,
            json!({ "answer": "saved", "records": records }),
        ),
        Answer::Done => (StatusCode::OK, json!({ "answer": "done" })),
        Answer::Conflict(problems) => (
            StatusCode::CONFLICT,
            json!({ "answer": "conflict", "problems": problems }),
        ),
        Answer::Refused(refusal) => (StatusCode::UNPROCESSABLE_ENTITY, refused(refusal)),
        Answer::NotSaved => (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "answer": "not_saved" }),
        ),
        Answer::Unreadable => (StatusCode::BAD_REQUEST, Value::Null),
    }
}

fn refused(refusal: Refusal) -> Value {
    let reason = match refusal {
        Refusal::LayoutNotOpen => "layout_not_open",
        Refusal::OtherLayout => "other_layout",
        Refusal::NoSettings => "no_settings",
        Refusal::RequestIdInUse => "request_id_in_use",
        Refusal::BadRequest { message } => {
            return json!({ "answer": "refused", "reason": "bad_request", "message": message });
        }
        Refusal::CodesNotRead(changes) => return codes_not_read(changes),
        Refusal::Changes { problems, keys } => return refused_changes(&problems, keys),
    };

    json!({ "answer": "refused", "reason": reason })
}

fn codes_not_read(changes: BTreeSet<usize>) -> Value {
    let problem = json!({ "reason": "codes_not_read" });
    let problems = changes.into_iter().map(|number| (number, problem.clone()));
    json!({ "answer": "refused", "problems": problems.collect::<BTreeMap<_, _>>() })
}

fn refused_changes(
    problems: &BTreeMap<usize, ChangeProblem>,
    keys: BTreeMap<PermanentId, ItemKey>,
) -> Value {
    let keys = keys.into_iter().map(|(id, (record_type, key))| {
        let name = match record_type {
            RecordType::Place => "place",
            RecordType::Car => "car",
            RecordType::Locomotive => "locomotive",
            RecordType::Dcc => "dcc",
        };

        (id, json!({ name: key }))
    });

    let keys: BTreeMap<_, _> = keys.collect();
    json!({ "answer": "refused", "problems": problems, "keys": keys })
}

#[cfg(test)]
mod tests {
    use dispatchrr_equipment::CarValues;

    use super::*;

    fn with_reason(reason: &str) -> Value {
        json!({ "answer": "refused", "reason": reason })
    }

    #[test]
    fn each_answer_has_the_status_from_record_0012() {
        let id: PermanentId = "3m2vhd6pcfs2e".parse().unwrap();
        let in_use = ChangeProblem::CodeInUse { item: id };
        let changes = Refusal::Changes {
            problems: BTreeMap::from([(1, in_use)]),
            keys: BTreeMap::from([(id, (RecordType::Dcc, "Old 10".to_owned()))]),
        };
        let bad_request = Refusal::BadRequest {
            message: "no changes".to_owned(),
        };
        let not_a_car = BTreeMap::from([(0, ChangeProblem::NotACar)]);
        let refusals = [
            (Refusal::LayoutNotOpen, with_reason("layout_not_open")),
            (Refusal::OtherLayout, with_reason("other_layout")),
            (Refusal::NoSettings, with_reason("no_settings")),
            (Refusal::RequestIdInUse, with_reason("request_id_in_use")),
            (
                bad_request,
                json!({ "answer": "refused", "reason": "bad_request", "message": "no changes" }),
            ),
            (
                Refusal::CodesNotRead(BTreeSet::from([2])),
                json!({ "answer": "refused", "problems": { "2": { "reason": "codes_not_read" } } }),
            ),
            (
                changes,
                json!({
                    "answer": "refused",
                    "problems": { "1": { "reason": "code_in_use", "item": id } },
                    "keys": { "3m2vhd6pcfs2e": { "dcc": "Old 10" } },
                }),
            ),
        ];
        let refusals = refusals.map(|(refusal, body)| (Answer::Refused(refusal), 422, body));
        let red = CarValues {
            color: "Red".to_owned(),
            ..CarValues::default()
        };
        let records = json!({ "3m2vhd6pcfs2e": &red });
        let others = [
            (
                Answer::Saved(BTreeMap::from([(id, red)])),
                200,
                json!({ "answer": "saved", "records": records }),
            ),
            (Answer::Done, 200, json!({ "answer": "done" })),
            (
                Answer::Conflict(not_a_car),
                409,
                json!({ "answer": "conflict", "problems": { "0": { "reason": "not_a_car" } } }),
            ),
            (Answer::NotSaved, 500, json!({ "answer": "not_saved" })),
            (Answer::Unreadable, 400, Value::Null),
        ];

        for (answer, status, body) in refusals.into_iter().chain(others) {
            let status = StatusCode::from_u16(status).unwrap();
            assert_eq!(status_and_body(answer), (status, body));
        }
    }
}
