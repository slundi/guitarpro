//! The user's gear endpoints through the router.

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

fn with_library() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = UserLibrary::open(&dir.path().join("library.db")).expect("library");
    let state = AppState::new(dir.path().to_path_buf()).with_userdata(Some(library));
    (dir, state)
}

#[tokio::test]
async fn add_edit_duplicate_and_remove_gear() {
    let (_dir, state) = with_library();
    let (status, list) = call(&state, Method::GET, "/api/gear", None).await;
    assert_eq!((status, list), (StatusCode::OK, json!([])));

    let guitar = json!({
        "kind": "electric_guitar",
        "name": "PRS Custom 24",
        "spec": {
            "strings": 6,
            "frets": 24,
            "lowest": 40,
            "controls": [
                { "type": "selector", "name": "Pickup", "options": ["1 Neck", "3 Both", "5 Bridge"] },
                { "type": "dial", "name": "Volume", "min": 0, "max": 10, "step": 1, "default": 10 },
                { "type": "switch", "name": "Coil split" }
            ]
        }
    });
    let (status, added) = post(&state, "/api/gear/add", guitar).await;
    assert_eq!(status, StatusCode::OK, "{added}");
    let id = added["id"].as_i64().expect("id");
    assert_eq!(added["kind"], "electric_guitar");
    // A guitar has no key range: dropped. Defaults are filled in.
    assert_eq!(added["spec"].get("lowest"), None);
    assert_eq!(added["spec"]["controls"][0]["default"], "1 Neck");
    assert_eq!(added["spec"]["controls"][1]["default"], 10.0);
    assert_eq!(added["spec"]["controls"][2]["default"], false);

    // The same name (other case) of the same kind: 409.
    let (status, _) = post(
        &state,
        "/api/gear/add",
        json!({ "kind": "electric_guitar", "name": "prs custom 24" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    // A bad control: 400 with a title.
    let (status, body) = post(&state, "/api/gear/add", json!({
        "kind": "effect", "name": "Fuzz",
        "spec": { "controls": [{ "type": "dial", "name": "Fuzz", "min": 5, "max": 1, "step": 1 }] }
    })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "Invalid gear");
    // An unknown kind doesn't parse.
    let (status, _) = post(
        &state,
        "/api/gear/add",
        json!({ "kind": "theremin", "name": "T" }),
    )
    .await;
    assert!(status.is_client_error());

    let (status, updated) = post(
        &state,
        "/api/gear/update",
        json!({
            "id": id, "kind": "electric_guitar", "name": "PRS", "spec": { "strings": 7 }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(
        (updated["name"].clone(), updated["spec"]["strings"].clone()),
        (json!("PRS"), json!(7))
    );
    let (status, _) = post(
        &state,
        "/api/gear/update",
        json!({ "id": 999, "kind": "amp", "name": "A" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, copy) = post(
        &state,
        "/api/gear/duplicate",
        json!({ "id": id, "name": "PRS (second)" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(copy["name"], "PRS (second)");
    let (_, again) = post(
        &state,
        "/api/gear/duplicate",
        json!({ "id": id, "name": "PRS (second)" }),
    )
    .await;
    assert_eq!(again["name"], "PRS (second) 2");

    let (_, list) = call(&state, Method::GET, "/api/gear", None).await;
    assert_eq!(list.as_array().map(Vec::len), Some(3));
    let (_, removed) = post(&state, "/api/gear/remove", json!({ "id": id })).await;
    assert_eq!(removed, json!({ "removed": true }));
    let (_, removed) = post(&state, "/api/gear/remove", json!({ "id": id })).await;
    assert_eq!(removed, json!({ "removed": false }));
}

#[tokio::test]
async fn without_a_user_library_gear_is_unavailable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = AppState::new(dir.path().to_path_buf());
    assert_eq!(
        call(&state, Method::GET, "/api/gear", None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    let (status, _) = post(
        &state,
        "/api/gear/add",
        json!({ "kind": "amp", "name": "A" }),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}
