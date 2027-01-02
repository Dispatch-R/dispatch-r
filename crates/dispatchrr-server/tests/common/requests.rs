//! Sends requests that change the layout. See section 2 of
//! `docs/architecture/0012-the-public-interface.md`.

use dispatchrr_inventory::ItemList;
use serde_json::{Value, json};

use crate::browser::{send, split_answer};
use crate::server::TestResult;

pub const REQUESTS: &str = "POST /api/v0/requests";

/// Returns the text of a request to change a layout. `list` is an earlier
/// answer about the same layout.
pub fn request(id: &str, list: &ItemList, changes: &[Value]) -> Value {
    json!({ "id": id, "layout": list.layout, "changes": changes })
}

/// Sends a request, and returns the status and the body of the answer.
pub async fn answer_to(port: u16, request: &Value) -> TestResult<(u16, Value)> {
    let answer = send(port, REQUESTS, "trains.example", &request.to_string()).await?;
    let (status, _, body) = split_answer(&answer)?;
    let body = serde_json::from_str(body).map_err(|problem| format!("{problem}: {answer}"))?;
    Ok((status, body))
}

/// Sends one change, and expects the server to save it. Returns the request.
pub async fn save(port: u16, id: &str, list: &ItemList, change: &Value) -> TestResult<Value> {
    let request = request(id, list, std::slice::from_ref(change));
    let (status, answer) = answer_to(port, &request).await?;
    assert_eq!(
        (status, answer.get("answer")),
        (200, Some(&json!("saved"))),
        "{answer}"
    );
    Ok(request)
}
