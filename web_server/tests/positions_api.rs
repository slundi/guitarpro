//! `POST /api/passage/positions` through the router (Roadmap-web 20.3).

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;

async fn post(body: Value) -> (StatusCode, Value) {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = AppState::new(dir.path().to_path_buf());
    let request = Request::builder()
        .method("POST")
        .uri("/api/passage/positions")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = api_routes()
        .with_state(state)
        .oneshot(request)
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// A pentatonic run at fret 7 with a hammer-on, after an open E.
fn run() -> Value {
    json!({
        "tuning": [40, 45, 50, 55, 59, 64],
        "capo": 0,
        "events": [
            { "notes": [{ "string": 4, "fret": 7 }], "seconds": 0.0 },
            { "notes": [{ "string": 4, "fret": 10 }], "seconds": 0.25 },
            { "notes": [{ "string": 3, "fret": 7 }], "seconds": 0.5 },
            { "notes": [{ "string": 3, "fret": 9 }], "seconds": 0.75 }
        ],
        "links": [{ "from": { "event": 2, "note": 0 }, "to": { "event": 3, "note": 0 } }],
        "before": { "notes": [{ "string": 1, "fret": 0 }], "seconds": 0.5 },
        "after": null
    })
}

#[tokio::test]
async fn a_passage_gets_its_positions_best_first() {
    let (status, body) = post(run()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let options = body["options"].as_array().expect("options");
    assert!(options.len() >= 3, "{body}");
    assert_eq!(options[0]["kind"], "best");
    assert_eq!(
        options
            .iter()
            .filter(|option| option["cheapest"] == true)
            .count(),
        1
    );
    assert_eq!(
        options
            .iter()
            .filter(|option| option["written"] == true)
            .count(),
        1
    );
    for option in options {
        let events = option["events"].as_array().expect("events");
        assert_eq!(events.len(), 4);
        // The hammer-on stays on one string.
        assert_eq!(events[2][0]["string"], events[3][0]["string"], "{option}");
        assert!(events[0][0]["finger"].is_u64());
        assert!(option["effort"].is_number() && option["shifts"].is_u64());
    }
}

#[tokio::test]
async fn a_bad_passage_is_a_400() {
    let mut body = run();
    body["events"] = json!([]);
    let (status, answer) = post(body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(answer.to_string().contains("Invalid passage"), "{answer}");
}
