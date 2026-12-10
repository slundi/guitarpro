//! `POST /api/chords/alternatives` through the router (Roadmap-web 19.2).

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
        .uri("/api/chords/alternatives")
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

/// Open C (x 3 2 0 1 0) between two G chords.
fn open_c() -> Value {
    json!({
        "tuning": [40, 45, 50, 55, 59, 64],
        "capo": 0,
        "notes": [
            { "string": 2, "fret": 3 }, { "string": 3, "fret": 2 }, { "string": 4, "fret": 0 },
            { "string": 5, "fret": 1 }, { "string": 6, "fret": 0 }
        ],
        "chord": { "root": 0, "tones": [0, 4, 7], "bass": null, "block": true },
        "before": { "notes": [{ "string": 1, "fret": 3 }, { "string": 2, "fret": 2 }, { "string": 6, "fret": 3 }], "seconds": 1.0 },
        "after": { "notes": [{ "string": 1, "fret": 3 }, { "string": 2, "fret": 2 }, { "string": 6, "fret": 3 }], "seconds": 1.0 }
    })
}

#[tokio::test]
async fn a_chord_gets_both_lists_with_the_written_one_marked() {
    let (status, body) = post(open_c()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let same = body["same_notes"].as_array().expect("same_notes");
    let written: Vec<&Value> = same.iter().filter(|item| item["written"] == true).collect();
    assert_eq!(written.len(), 1);
    // In the order asked, each with its finger.
    let notes = written[0]["notes"].as_array().expect("notes");
    assert_eq!(notes.len(), 5);
    assert_eq!(notes[0], json!({ "string": 2, "fret": 3, "finger": 3 }));
    assert!(written[0]["moves"].as_f64().expect("moves") > 0.0);
    assert!(written[0]["position"].is_number());
    let voicings = body["voicings"].as_array().expect("voicings");
    assert!(!voicings.is_empty());
    assert!(voicings.iter().all(|item| item["written"] == false));
}

#[tokio::test]
async fn an_arpeggio_gets_no_other_voicing() {
    let mut body = open_c();
    body["chord"]["block"] = json!(false);
    body["before"] = Value::Null;
    let (status, body) = post(body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["voicings"], json!([]));
}

#[tokio::test]
async fn a_bad_chord_is_a_400_with_a_title() {
    let mut body = open_c();
    body["notes"] = json!([{ "string": 9, "fret": 0 }]);
    let (status, body) = post(body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "Invalid chord");
    assert_eq!(body["detail"], "string 9 fret 0 isn't on this instrument");
}
