//! Sends a change of a car to the server. See section 3 of
//! `docs/architecture/0012-the-public-interface.md` for the rules.

use std::collections::BTreeMap;

use dioxus::core::anyhow;
use dioxus::prelude::*;
use dispatchrr_equipment::{CarChange, ChangeProblem};
use dispatchrr_web_shell::browser::warn;
use dispatchrr_web_shell::requests::within;
use serde::Deserialize;
use serde_json::json;

use crate::layout_items::LayoutItems;

const ADDRESS: &str = "/api/v0/requests";

/// A request that the page sent to the server.
#[derive(Debug, Clone)]
pub(crate) struct SentRequest {
    change: CarChange,
    json: String,
}

// The server's answer to a request.
#[derive(Debug, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
enum Reply {
    Saved,
    // The layout already had the new values.
    Done,
    Conflict(Problems),
    Refused(Problems),
    // The server could not write the change to its disk.
    NotSaved,
}

// The server gives either the problems or one reason for the whole request.
#[derive(Debug, Deserialize)]
struct Problems {
    // The key is the number of the change in the request.
    #[serde(default)]
    problems: BTreeMap<String, ChangeProblem>,
    reason: Option<String>,
}

impl LayoutItems {
    /// Saves a change on the server. Then gets the newest list, which has the
    /// change.
    pub(crate) async fn send_change(
        mut self,
        change: CarChange,
    ) -> Result<(), Option<ChangeProblem>> {
        let reply = self.send(change).await.map_err(|problem| {
            warn(&problem);
            None
        })?;

        match reply {
            Reply::Saved | Reply::Done => {
                self.saves += 1;
                self.ask().await;
                Ok(())
            }
            // TODO: Tell the person why the server refused the whole request.
            Reply::Conflict(mut refusal) | Reply::Refused(mut refusal) => {
                if let Some(reason) = refusal.reason {
                    warn(&anyhow!("the server refused the change: {reason}").into());
                }

                Err(refusal.problems.pop_first().map(|(_, problem)| problem))
            }
            Reply::NotSaved => Err(None),
        }
    }

    async fn send(mut self, change: CarChange) -> Result<Reply> {
        // If the server got a request but its answer was lost, the change is
        // saved. The server knows the request by its ID, so the page sends the
        // same request again.
        let unanswered = self.unanswered.peek().clone();
        let request = match unanswered.filter(|request| request.change == change) {
            Some(request) => request,
            None => self.write_request(change)?,
        };
        self.unanswered.set(Some(request.clone()));

        let answer = async {
            let answer = (self.saving.upload)(ADDRESS, request.json).await?;
            Ok((answer.status, answer.text.await?))
        };
        let (status, text) = within(self.times.longest_answer, answer).await?;
        let reply = serde_json::from_str(&text)
            .map_err(|problem| anyhow!("the server answered with status {status}: {problem}"))?;
        self.unanswered.set(None);
        Ok(reply)
    }

    fn write_request(self, change: CarChange) -> Result<SentRequest> {
        let layout = self.layout_id();
        let layout = layout.ok_or_else(|| anyhow!("the layout has no permanent ID"))?;
        let request = json!({
            "id": (self.saving.new_id)()?,
            "layout": layout,
            "changes": [change],
        });
        let json = request.to_string();
        Ok(SentRequest { change, json })
    }
}
