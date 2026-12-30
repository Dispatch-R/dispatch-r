//! A browser or another program sends a request as JSON to an address of the
//! server, and gets an answer as JSON.
//!
//! [`request_address`] returns a router. The caller must merge it into the
//! router that it gives to [`serve`](crate::web_server::serve). `serve` refuses
//! any device outside the local network, and any request from the page of
//! another site.

use std::sync::Arc;

use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use http::StatusCode;
use serde_json::Value;

/// Sets up an address, such as `/api/v0/requests`. For each request, the server
/// calls `answer` on a thread that may wait for a disk. If a request is not
/// JSON, the server refuses it and does not call `answer`.
///
/// # Panics
///
/// Panics if `address` does not start with `/`.
pub fn request_address(
    address: &str,
    answer: impl Fn(&Value) -> (StatusCode, Value) + Send + Sync + 'static,
) -> Router {
    let answer = Arc::new(answer);
    let respond = async move |Json(request): Json<Value>| -> Response {
        let answered = tokio::task::spawn_blocking(move || answer(&request));

        match answered.await {
            Ok((status, body)) => (status, Json(body)).into_response(),
            // If `answer` panics, the change may be on disk by then. The sender
            // can safely send the same request again.
            Err(error) => {
                tracing::error!("cannot answer a request: {error}");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    };
    Router::new().route(address, post(respond))
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use headers::{ContentType, HeaderMapExt};
    use http::Request;
    use serde_json::json;
    use tower::ServiceExt;

    use super::*;

    async fn send(body: &str, content_type: ContentType) -> (StatusCode, String) {
        let router = request_address("/requests", |request| {
            let sum = request.as_i64().unwrap() + 1;
            (StatusCode::CONFLICT, json!(sum))
        });
        let mut request = Request::post("/requests").body(body.to_owned()).unwrap();
        request.headers_mut().typed_insert(content_type);
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1000).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn the_sender_gets_the_status_and_the_json_of_the_answer() {
        let answer = send("41", ContentType::json()).await;
        assert_eq!(answer, (StatusCode::CONFLICT, "42".to_owned()));
        let (status, _) = send("{", ContentType::json()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = send("41", ContentType::text()).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        // The function in `send` panics, because the text is not a number.
        let answer = send("\"41\"", ContentType::json()).await;
        assert_eq!(answer, (StatusCode::INTERNAL_SERVER_ERROR, String::new()));
    }
}
