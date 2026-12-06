//! Track setup endpoints through the router, with the presets they use.

use std::path::{Path, PathBuf};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
use web_server::store::userdata::UserLibrary;

async fn call(
    state: &AppState,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .expect("request");
    let response = api_routes()
        .with_state(state.clone())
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

async fn post(state: &AppState, uri: &str, body: Value) -> (StatusCode, Value) {
    call(state, Method::POST, uri, Some(body)).await
}

fn query(path: &Path) -> String {
    serde_urlencoded::to_string([("path", path.to_string_lossy())]).expect("query")
}

#[tokio::test]
async fn setups_of_a_score_with_find_move_and_forget() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root: PathBuf = dir.path().canonicalize().expect("canonical").join("root");
    std::fs::create_dir_all(&root).expect("root");
    let score = root.join("demo.gp5");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5"),
        &score,
    )
    .expect("copy");
    let library = UserLibrary::open(&dir.path().join("library.db")).expect("library");
    let state = AppState::new(root.clone()).with_userdata(Some(library));

    let (_, pedal) = post(&state, "/api/gear/add", json!({
        "kind": "effect", "name": "DS-1",
        "spec": { "controls": [{ "type": "dial", "name": "Drive", "min": 0, "max": 10, "step": 1 }] }
    }))
    .await;
    let (_, crunch) = post(
        &state,
        "/api/presets/add",
        json!({
            "name": "Crunch", "spec": { "chain": [{ "gear_id": pedal["id"] }] }
        }),
    )
    .await;

    let (status, live) = post(&state, "/api/setups/add", json!({
        "path": score.to_string_lossy(), "track": 0, "name": "Live",
        "parts": [
            { "bar": 0, "preset_id": crunch["id"] },
            { "bar": 2, "preset_id": crunch["id"], "overrides": [{ "gear_id": pedal["id"], "values": { "1": 8 } }] }
        ]
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{live}");
    assert_eq!(live["is_default"], true);
    assert_eq!(live["parts"][1]["overrides"][0]["values"]["1"], 8.0);

    let (status, body) = post(&state, "/api/setups/add", json!({
        "path": score.to_string_lossy(), "track": 0, "name": "Bad", "parts": [{ "bar": 3, "preset_id": crunch["id"] }]
    }))
    .await;
    assert_eq!(
        (status, body["error"].clone()),
        (StatusCode::BAD_REQUEST, json!("Invalid setup"))
    );

    let (status, list) = call(
        &state,
        Method::GET,
        &format!("/api/setups?{}", query(&score)),
        None,
    )
    .await;
    assert_eq!(
        (status, list.as_array().map(Vec::len)),
        (StatusCode::OK, Some(1))
    );
    let (status, _) = call(
        &state,
        Method::GET,
        "/api/setups?path=%2Fetc%2Fpasswd",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, updated) = post(
        &state,
        "/api/setups/update",
        json!({
            "id": live["id"], "name": "Live set",
            "parts": [
                { "bar": 0, "preset_id": crunch["id"] },
                { "bar": 1, "preset_id": crunch["id"], "overrides": [{ "gear_id": pedal["id"], "values": { "1": 9 } }] }
            ]
        }),
    )
    .await;
    assert_eq!(
        (status, updated["name"].clone()),
        (StatusCode::OK, json!("Live set")),
        "{updated}"
    );
    // Overrides keyed by control id go through an update (they didn't
    // through a flattened request).
    assert_eq!(updated["parts"][1]["overrides"][0]["values"]["1"], 9.0);
    let (status, made) = post(&state, "/api/setups/default", json!({ "id": live["id"] })).await;
    assert_eq!(
        (status, made["is_default"].clone()),
        (StatusCode::OK, json!(true))
    );

    // The preset is in use: 409 naming the setup.
    let (status, body) = post(&state, "/api/presets/remove", json!({ "id": crunch["id"] })).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["detail"]
            .as_str()
            .is_some_and(|detail| detail.contains("Live set")),
        "{body}"
    );

    // The score moves: listed as missing, followed, then forgotten.
    let moved = root.join("moved.gp5");
    std::fs::rename(&score, &moved).expect("rename");
    let (_, files) = call(&state, Method::GET, "/api/setups/files", None).await;
    assert_eq!(files[0]["exists"], false);
    assert_eq!(files[0]["setups"][0]["presets"], json!([crunch["id"]]));
    let (status, _) = call(
        &state,
        Method::GET,
        &format!("/api/setups/find?{}", query(&score)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (status, count) = post(
        &state,
        "/api/setups/move",
        json!({
            "from": score.to_string_lossy(), "to": moved.to_string_lossy()
        }),
    )
    .await;
    assert_eq!((status, count), (StatusCode::OK, json!({ "count": 1 })));
    let (_, count) = post(
        &state,
        "/api/setups/forget",
        json!({ "path": moved.to_string_lossy() }),
    )
    .await;
    assert_eq!(count, json!({ "count": 1 }));
    let (status, _) = post(&state, "/api/presets/remove", json!({ "id": crunch["id"] })).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn export_import_and_copy_a_setup() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root: PathBuf = dir.path().canonicalize().expect("canonical").join("root");
    std::fs::create_dir_all(&root).expect("root");
    let score = root.join("demo.gp5");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5"),
        &score,
    )
    .expect("copy");
    let library = UserLibrary::open(&dir.path().join("library.db")).expect("library");
    let state = AppState::new(root.clone()).with_userdata(Some(library));
    let (_, pedal) = post(
        &state,
        "/api/gear/add",
        json!({ "kind": "effect", "name": "DS-1" }),
    )
    .await;
    let (_, crunch) = post(
        &state,
        "/api/presets/add",
        json!({
            "name": "Crunch", "spec": { "chain": [{ "gear_id": pedal["id"] }] }
        }),
    )
    .await;
    let (_, live) = post(
        &state,
        "/api/setups/add",
        json!({
            "path": score.to_string_lossy(), "track": 0, "name": "Live",
            "parts": [{ "bar": 0, "preset_id": crunch["id"] }]
        }),
    )
    .await;

    let (status, document) = call(
        &state,
        Method::GET,
        &format!("/api/setups/export?id={}", live["id"]),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{document}");
    assert_eq!(document["format"], "guitar-io-setups");
    assert_eq!(document["setups"][0]["name"], "Live");

    // Back into another track: everything reused, the setup added.
    let (status, report) = post(&state, "/api/setups/import", json!({
        "document": document, "path": score.to_string_lossy(), "track": 1, "stamp": "2026-12-06 17:00:00"
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(
        (
            report["gear_reused"].clone(),
            report["presets_reused"].clone()
        ),
        (json!(1), json!(1))
    );
    assert_eq!(report["setups"][0]["track"], 1);

    // A copy onto the first track: its name is taken there, stamped.
    let (status, report) = post(&state, "/api/setups/copy", json!({
        "id": live["id"], "path": score.to_string_lossy(), "track": 0, "stamp": "2026-12-06 17:00:01"
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(
        report["setups"][0]["name"],
        "Live (imported 2026-12-06 17:00:01)"
    );

    let (status, _) = post(&state, "/api/setups/import", json!({
        "document": { "format": "something-else", "version": 1 }, "path": score.to_string_lossy(), "track": 0, "stamp": "now"
    }))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn without_a_user_library_setups_are_unavailable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = AppState::new(dir.path().to_path_buf());
    let (status, _) = call(&state, Method::GET, "/api/setups/files", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}
