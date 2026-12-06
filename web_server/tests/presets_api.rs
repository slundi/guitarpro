//! Presets endpoints through the router, with the gear they use.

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

#[tokio::test]
async fn presets_use_the_gear_and_protect_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = UserLibrary::open(&dir.path().join("library.db")).expect("library");
    let state = AppState::new(dir.path().to_path_buf()).with_userdata(Some(library));

    let (_, guitar) = post(&state, "/api/gear/add", json!({
        "kind": "electric_guitar", "name": "PRS",
        "spec": { "controls": [{ "type": "selector", "name": "Pickup", "options": ["Neck", "Bridge"] }] }
    }))
    .await;
    let (_, pedal) = post(&state, "/api/gear/add", json!({
        "kind": "effect", "name": "DS-1",
        "spec": { "controls": [{ "type": "dial", "name": "Drive", "min": 0, "max": 10, "step": 1 }] }
    }))
    .await;
    let pickup = guitar["spec"]["controls"][0]["id"]
        .as_u64()
        .expect("control id");
    let drive = pedal["spec"]["controls"][0]["id"]
        .as_u64()
        .expect("control id");
    assert!(pickup > 0 && drive > 0);

    let (status, preset) = post(&state, "/api/presets/add", json!({
        "name": "Crunch",
        "spec": {
            "instrument": { "gear_id": guitar["id"], "values": { pickup.to_string(): "Bridge" } },
            "chain": [{ "gear_id": pedal["id"], "values": { drive.to_string(): 7 } }]
        }
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{preset}");
    assert_eq!(preset["spec"]["chain"][0]["values"][drive.to_string()], 7.0);
    assert_eq!(preset["spec"]["chain"][0]["enabled"], true);

    let (status, body) = post(
        &state,
        "/api/presets/add",
        json!({
            "name": "Bad", "spec": { "chain": [{ "gear_id": guitar["id"] }] }
        }),
    )
    .await;
    assert_eq!(
        (status, body["error"].clone()),
        (StatusCode::BAD_REQUEST, json!("Invalid preset"))
    );
    let (status, _) = post(&state, "/api/presets/add", json!({ "name": "crunch" })).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // The pedal can't go while Crunch uses it.
    let (status, body) = post(&state, "/api/gear/remove", json!({ "id": pedal["id"] })).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["detail"]
            .as_str()
            .is_some_and(|detail| detail.contains("Crunch")),
        "{body}"
    );

    let (_, copy) = post(
        &state,
        "/api/presets/duplicate",
        json!({ "id": preset["id"], "name": "Crunch 2nd" }),
    )
    .await;
    assert_eq!(copy["name"], "Crunch 2nd");
    // Values keyed by control id go through an update too (they didn't
    // through a flattened request).
    let (status, updated) = post(
        &state,
        "/api/presets/update",
        json!({
            "id": copy["id"], "name": "Clean",
            "spec": { "instrument": { "gear_id": guitar["id"], "values": { pickup.to_string(): "Neck" } } }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["spec"]["chain"], json!([]));
    assert_eq!(
        updated["spec"]["instrument"]["values"][pickup.to_string()],
        "Neck"
    );

    let (_, list) = call(&state, Method::GET, "/api/presets", None).await;
    let names: Vec<&str> = list
        .as_array()
        .expect("list")
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert_eq!(names, ["Clean", "Crunch"]);

    let (_, removed) = post(&state, "/api/presets/remove", json!({ "id": preset["id"] })).await;
    assert_eq!(removed, json!({ "removed": true }));
    let (status, _) = post(&state, "/api/gear/remove", json!({ "id": pedal["id"] })).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn without_a_user_library_presets_are_unavailable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = AppState::new(dir.path().to_path_buf());
    assert_eq!(
        call(&state, Method::GET, "/api/presets", None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}
